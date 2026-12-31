//! A desktop's answers to the questions of phones that look for it.

use super::{Place, TICK, discovery::MAX_DATAGRAM_BYTES};
use seamone_core::nearby::{Datagram, GROUP};
use std::{
    io::{self, ErrorKind},
    net::{Ipv4Addr, UdpSocket},
};

/// Answers questions while a desktop waits for phones.
pub(super) struct Beacon {
    place: Place,
    socket: UdpSocket,
    name: String,
    port: u16,
}

impl Beacon {
    /// Joining the group may fail while no interface is up. Phones that ask this address directly
    /// still get an answer, so only an unusable port is an error.
    pub(super) fn open(place: Place, port: u16, name: String) -> io::Result<Self> {
        let socket = UdpSocket::bind((place.address, port))?;
        if !place.address.is_loopback() {
            let _ = socket.join_multicast_v4(&Ipv4Addr::from(GROUP), &Ipv4Addr::UNSPECIFIED);
        }
        socket.set_read_timeout(Some(TICK))?;
        Ok(Self {
            place,
            socket,
            name,
            port,
        })
    }

    /// Waits up to one tick for a question. Answers go only to the one who asked, and only on the
    /// same network.
    pub(super) fn answer_one(&self) {
        let mut buffer = [0; MAX_DATAGRAM_BYTES];
        let (size, from) = match self.socket.recv_from(&mut buffer) {
            Ok(received) => received,
            Err(error) => {
                if !matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) {
                    std::thread::sleep(TICK);
                }
                return;
            }
        };
        let Ok(Datagram::Find { question }) = serde_json::from_slice(&buffer[..size]) else {
            return;
        };
        if !self.place.reaches(from.ip()) {
            return;
        }
        let here = Datagram::Here {
            question,
            name: self.name.clone(),
            port: self.port,
        };
        if let Ok(here) = serde_json::to_vec(&here) {
            let _ = self.socket.send_to(&here, from);
        }
    }
}
