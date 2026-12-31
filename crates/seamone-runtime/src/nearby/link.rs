//! One TLS 1.3 connection between two devices that have never met.
//!
//! The desktop's key is new for every wait, so there is no name or certificate to check. Both sides
//! derive six digits from the connection's own secret instead. A device in the middle would hold two
//! connections with different secrets and, because the phone commits to its number first, could
//! match the digits only by a one in a million guess.

use super::{Control, Stop, TICK};
use ring::rand::{SecureRandom, SystemRandom};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use ring::signature::Ed25519KeyPair;
use rustls::{
    ClientConfig, ClientConnection, ConnectionCommon, DigitallySignedStruct, SideData,
    SignatureScheme, StreamOwned,
    client::{
        Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, verify_tls13_signature_with_raw_key},
    pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime},
    version::TLS13,
};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use rustls::{
    ServerConfig, ServerConnection, crypto::ring::sign::any_eddsa_type,
    pki_types::PrivatePkcs8KeyDer, server::AlwaysResolvesServerRawPublicKeys, sign::CertifiedKey,
};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use seamone_core::nearby::display_name;
use seamone_core::nearby::{MAX_MESSAGE_BYTES, Message};
use sha2::{Digest, Sha256};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    ops::{Deref, DerefMut},
    sync::Arc,
    time::{Duration, Instant},
};

const CONNECT: Duration = Duration::from_secs(5);
const SIZE_BYTES: usize = size_of::<u32>();
const BINDING_LABEL: &[u8] = b"EXPORTER-seamone-nearby-v1";

pub(super) struct Link<C> {
    tls: StreamOwned<C, TcpStream>,
}

impl<C, S> Link<C>
where
    C: Deref<Target = ConnectionCommon<S>> + DerefMut,
    S: SideData,
{
    fn new(connection: C, socket: TcpStream) -> Result<Self, Stop> {
        socket
            .set_read_timeout(Some(TICK))
            .and_then(|()| socket.set_write_timeout(Some(TICK)))
            .and_then(|()| socket.set_nodelay(true))
            .map_err(|_| Stop::Disconnected)?;
        Ok(Self {
            tls: StreamOwned::new(connection, socket),
        })
    }

    pub(super) fn send(&mut self, message: &Message, control: &Control) -> Result<(), Stop> {
        let body = serde_json::to_vec(message).map_err(|_| Stop::Confused)?;
        let size = u32::try_from(body.len()).map_err(|_| Stop::Confused)?;
        self.write_all(&[size.to_le_bytes().as_slice(), &body].concat(), control)?;
        self.flush(control)
    }

    pub(super) fn write_all(&mut self, mut bytes: &[u8], control: &Control) -> Result<(), Stop> {
        while !bytes.is_empty() {
            let written = patiently(control, || self.tls.write(bytes))?;
            bytes = &bytes[written..];
        }
        Ok(())
    }

    pub(super) fn flush(&mut self, control: &Control) -> Result<(), Stop> {
        patiently(control, || self.tls.flush())
    }

    /// Reads part of the bundle. The end of the connection is an error here because the announced
    /// length has not arrived yet.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(super) fn read(&mut self, output: &mut [u8], control: &Control) -> Result<usize, Stop> {
        match patiently(control, || self.tls.read(output))? {
            0 => Err(Stop::Disconnected),
            count => Ok(count),
        }
    }

    pub(super) fn receive(&mut self, control: &Control, limit: Duration) -> Result<Message, Stop> {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(message) = self.poll(control)? {
                return Ok(message);
            }
            if Instant::now() >= deadline {
                return Err(Stop::Silent);
            }
        }
    }

    /// Waits up to one tick for the next message and notices when the other device leaves. A message
    /// travels in one TLS record and so arrives whole. A tick that ends with only a part of one means
    /// that the other device sent bytes that belong to no message.
    pub(super) fn poll(&mut self, control: &Control) -> Result<Option<Message>, Stop> {
        let mut inbox = Vec::new();
        loop {
            control.check()?;
            let wanted = wanted(&inbox)?;
            if inbox.len() == wanted {
                return serde_json::from_slice(&inbox[SIZE_BYTES..])
                    .map(Some)
                    .map_err(|_| Stop::Confused);
            }
            let mut rest = vec![0; wanted - inbox.len()];
            match self.tls.read(&mut rest) {
                Ok(0) => return Err(Stop::Disconnected),
                Ok(count) => inbox.extend_from_slice(&rest[..count]),
                Err(error) if is_waiting(&error) && inbox.is_empty() => return Ok(None),
                Err(error) if is_waiting(&error) => return Err(Stop::Confused),
                Err(_) => return Err(Stop::Disconnected),
            }
        }
    }

    /// Waits one tick to make sure that the other device is still there with nothing more to say.
    /// One that cancelled after its last byte has hung up by now, and even one byte too many is an
    /// error.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(super) fn stay(&mut self, control: &Control) -> Result<(), Stop> {
        match self.poll(control)? {
            None => Ok(()),
            Some(_) => Err(Stop::Confused),
        }
    }

    /// What only the two ends of this connection can compute.
    fn fingerprint(&self, phone: &[u8; 32], desktop: &[u8; 32]) -> Result<[u8; 32], Stop> {
        let binding = self
            .tls
            .conn
            .export_keying_material([0_u8; 32], BINDING_LABEL, None)
            .map_err(|_| Stop::Confused)?;
        Ok(Sha256::new()
            .chain_update(binding)
            .chain_update(phone)
            .chain_update(desktop)
            .finalize()
            .into())
    }
}

/// The bytes a message takes once it is complete, as far as its beginning tells.
fn wanted(message: &[u8]) -> Result<usize, Stop> {
    let Some(size) = message.first_chunk::<SIZE_BYTES>() else {
        return Ok(SIZE_BYTES);
    };
    match usize::try_from(u32::from_le_bytes(*size)) {
        Ok(size @ 1..=MAX_MESSAGE_BYTES) => Ok(SIZE_BYTES + size),
        _ => Err(Stop::Confused),
    }
}

/// The part of a fingerprint that people compare.
fn digits(fingerprint: [u8; 32]) -> String {
    let mut head = [0; 8];
    head.copy_from_slice(&fingerprint[..8]);
    format!("{:06}", u64::from_be_bytes(head) % 1_000_000)
}

/// Calls a desktop and returns the digits this phone shows.
pub(super) fn call(
    address: SocketAddr,
    sender: String,
    control: &Control,
) -> Result<(Link<ClientConnection>, String), Stop> {
    let socket = TcpStream::connect_timeout(&address, CONNECT).map_err(|_| Stop::Unreachable)?;
    let connection = ClientConnection::new(client_config(), ServerName::from(address.ip()))
        .map_err(|_| Stop::Unprepared)?;
    let mut link = Link::new(connection, socket)?;
    let ours = random()?;
    let commitment = Sha256::digest(ours).into();
    let theirs = link
        .send(&Message::Commit { sender, commitment }, control)
        .and_then(|()| link.receive(control, control.patience))
        .map_err(|stop| match stop {
            Stop::Disconnected => Stop::Refused,
            other => other,
        })?;
    let Message::Challenge { nonce: theirs } = theirs else {
        return Err(Stop::Confused);
    };
    link.send(&Message::Reveal { nonce: ours }, control)?;
    let code = digits(link.fingerprint(&ours, &theirs)?);
    Ok((link, code))
}

/// Answers a phone's call and returns its name and the digits this desktop shows.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(super) fn answer(
    socket: TcpStream,
    config: Arc<ServerConfig>,
    control: &Control,
) -> Result<(Link<ServerConnection>, String, String), Stop> {
    let connection = ServerConnection::new(config).map_err(|_| Stop::Unprepared)?;
    let mut link = Link::new(connection, socket)?;
    let Message::Commit { sender, commitment } = link.receive(control, control.patience)? else {
        return Err(Stop::Confused);
    };
    let ours = random()?;
    link.send(&Message::Challenge { nonce: ours }, control)?;
    let Message::Reveal { nonce: theirs } = link.receive(control, control.patience)? else {
        return Err(Stop::Confused);
    };
    if commitment != <[u8; 32]>::from(Sha256::digest(theirs)) {
        return Err(Stop::Confused);
    }
    let code = digits(link.fingerprint(&theirs, &ours)?);
    Ok((link, display_name(&sender), code))
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
impl Link<ServerConnection> {
    /// Hangs up after the last message. Closing at once could discard it on the phone, so this waits
    /// briefly for the phone to hang up first.
    pub(super) fn hang_up(mut self, control: &Control) {
        const FAREWELL: Duration = Duration::from_secs(2);
        self.tls.conn.send_close_notify();
        if self.flush(control).is_err()
            || self.tls.sock.shutdown(std::net::Shutdown::Write).is_err()
        {
            return;
        }
        let deadline = Instant::now() + FAREWELL;
        let mut ignored = [0; MAX_MESSAGE_BYTES];
        while control.is_open() && Instant::now() < deadline {
            match self.tls.sock.read(&mut ignored) {
                Ok(0) => return,
                Err(error) if !is_waiting(&error) => return,
                _ => {}
            }
        }
    }
}

/// Repeats a socket call that only timed out, until it progresses, the person cancels or the other
/// device has been silent for too long.
fn patiently<T>(control: &Control, mut attempt: impl FnMut() -> io::Result<T>) -> Result<T, Stop> {
    let deadline = Instant::now() + control.patience;
    loop {
        control.check()?;
        match attempt() {
            Ok(value) => return Ok(value),
            Err(error) if !is_waiting(&error) => return Err(Stop::Disconnected),
            Err(_) if Instant::now() >= deadline => return Err(Stop::Silent),
            Err(_) => {}
        }
    }
}

fn is_waiting(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
    )
}

fn random() -> Result<[u8; 32], Stop> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Stop::Unprepared)?;
    Ok(bytes)
}

fn client_config() -> Arc<ClientConfig> {
    let builder = ClientConfig::builder_with_protocol_versions(&[&TLS13]);
    let verifier = ComparedByPeople(Arc::clone(builder.crypto_provider()));
    let mut config = builder
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    config.resumption = Resumption::disabled();
    config.enable_sni = false;
    Arc::new(config)
}

/// A key made for one wait and forgotten afterwards.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(super) fn server_config() -> Result<Arc<ServerConfig>, String> {
    const UNPREPARED: &str = Stop::Unprepared.reason();
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| UNPREPARED)?;
    let key = any_eddsa_type(&PrivatePkcs8KeyDer::from(key.as_ref())).map_err(|_| UNPREPARED)?;
    let public = key.public_key().ok_or(UNPREPARED)?.as_ref().to_vec();
    let identity = CertifiedKey::new(vec![CertificateDer::from(public)], key);
    let resolver = AlwaysResolvesServerRawPublicKeys::new(Arc::new(identity));
    let mut config = ServerConfig::builder_with_protocol_versions(&[&TLS13])
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(resolver));
    config.send_tls13_tickets = 0;
    Ok(Arc::new(config))
}

/// Accepts any key that signed this handshake, because people compare the digits derived from it.
#[derive(Debug)]
struct ComparedByPeople(Arc<CryptoProvider>);

impl ServerCertVerifier for ComparedByPeople {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.3 only".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(cert.as_ref()),
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

#[cfg(all(
    test,
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    fn control() -> Control {
        Control::new(Duration::from_secs(30))
    }

    fn listen() -> (TcpListener, SocketAddr) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        (listener, address)
    }

    #[test]
    fn both_screens_show_the_same_digits_only_without_a_device_in_the_middle() {
        let (desktop, desktop_address) = listen();
        let (middle, middle_address) = listen();
        thread::scope(|scope| {
            let desktop = scope.spawn(move || {
                [0; 2].map(|_| {
                    let (socket, _) = desktop.accept().unwrap();
                    let (link, name, digits) =
                        answer(socket, server_config().unwrap(), &control()).unwrap();
                    (link, name, digits)
                })
            });
            let direct = call(desktop_address, "휴대폰\n".into(), &control()).unwrap();
            let relay = scope.spawn(move || {
                let (socket, _) = middle.accept().unwrap();
                let phone_side = answer(socket, server_config().unwrap(), &control()).unwrap();
                let desktop_side = call(desktop_address, "휴대폰".into(), &control()).unwrap();
                (phone_side, desktop_side)
            });
            let relayed = call(middle_address, "휴대폰".into(), &control()).unwrap();
            let (phone_side, desktop_side) = relay.join().unwrap();
            let [first, second] = desktop.join().unwrap();
            assert_eq!(first.1, "휴대폰");
            assert_eq!(first.2.len(), 6);
            assert_eq!(first.2, direct.1);
            assert_eq!(phone_side.2, relayed.1);
            assert_eq!(desktop_side.1, second.2);

            let numbers = ([1; 32], [2; 32]);
            let seen_by_phone = relayed.0.fingerprint(&numbers.0, &numbers.1).unwrap();
            let seen_by_desktop = second.0.fingerprint(&numbers.0, &numbers.1).unwrap();
            assert_eq!(
                direct.0.fingerprint(&numbers.0, &numbers.1),
                first.0.fingerprint(&numbers.0, &numbers.1)
            );
            assert_ne!(seen_by_phone, seen_by_desktop);
        });
    }

    #[test]
    fn the_digits_change_with_the_fingerprint_and_keep_their_leading_zeros() {
        let mut fingerprint = [0; 32];
        assert_eq!(digits(fingerprint), "000000");
        fingerprint[7] = 42;
        assert_eq!(digits(fingerprint), "000042");
        fingerprint[0] = 1;
        assert_eq!(digits(fingerprint), "927978");
    }

    #[test]
    fn a_phone_that_changes_its_number_after_seeing_ours_gets_no_digits() {
        let (listener, address) = listen();
        thread::scope(|scope| {
            let desktop = scope.spawn(move || {
                let (socket, _) = listener.accept().unwrap();
                answer(socket, server_config().unwrap(), &control())
                    .err()
                    .unwrap()
            });
            let control = control();
            let connection =
                ClientConnection::new(client_config(), ServerName::from(address.ip())).unwrap();
            let mut link = Link::new(connection, TcpStream::connect(address).unwrap()).unwrap();
            let commit = Message::Commit {
                sender: "휴대폰".into(),
                commitment: Sha256::digest([1; 32]).into(),
            };
            link.send(&commit, &control).unwrap();
            link.receive(&control, control.patience).unwrap();
            link.send(&Message::Reveal { nonce: [2; 32] }, &control)
                .unwrap();
            assert_eq!(desktop.join().unwrap(), Stop::Confused);
        });
    }

    #[test]
    fn a_message_longer_than_the_limit_ends_the_connection_before_it_is_read() {
        let (listener, address) = listen();
        thread::scope(|scope| {
            let desktop = scope.spawn(move || {
                let (socket, _) = listener.accept().unwrap();
                let (mut link, _, _) =
                    answer(socket, server_config().unwrap(), &control()).unwrap();
                link.receive(&control(), Duration::from_secs(30))
                    .err()
                    .unwrap()
            });
            let control = control();
            let (mut link, _) = call(address, "휴대폰".into(), &control).unwrap();
            let size = u32::try_from(MAX_MESSAGE_BYTES + 1).unwrap().to_le_bytes();
            link.write_all(&size, &control).unwrap();
            link.flush(&control).unwrap();
            assert_eq!(desktop.join().unwrap(), Stop::Confused);
        });
    }

    #[test]
    fn a_program_that_does_not_speak_tls_is_turned_away() {
        let (listener, address) = listen();
        let mut stranger = TcpStream::connect(address).unwrap();
        stranger.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
        let (socket, _) = listener.accept().unwrap();
        let refused = answer(socket, server_config().unwrap(), &control());
        assert_eq!(refused.err().unwrap(), Stop::Disconnected);
    }
}
