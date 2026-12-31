//! One question sent to every door on the network, and the answers that come back.

use super::network::{self, Network};
use seamone_core::nearby::{Datagram, Desktop, display_name};
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

const ROUNDS: u32 = 2;
const ROUND: Duration = Duration::from_millis(750);
const MAX_DESKTOPS: usize = 32;
pub(super) const MAX_DATAGRAM_BYTES: usize = 512;

pub(super) struct Found {
    pub(super) desktop: Desktop,
    pub(super) address: SocketAddr,
}

/// Asks every door twice, because Wi-Fi may drop a datagram, and lists each desktop once.
/// A time to live of one keeps the question from crossing a router, and an answer from outside
/// these networks is ignored.
pub(super) fn find(doors: &[SocketAddr], networks: &[Network]) -> Result<Vec<Found>, String> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|error| error.to_string())?;
    socket.set_ttl(1).map_err(|error| error.to_string())?;
    let question = uuid::Uuid::new_v4().to_string();
    let find = serde_json::to_vec(&Datagram::Find {
        question: question.clone(),
    })
    .map_err(|error| error.to_string())?;
    let mut found = Vec::new();
    let mut delivered = 0_usize;
    for _ in 0..ROUNDS {
        delivered += doors
            .iter()
            .filter(|door| socket.send_to(&find, door).is_ok())
            .count();
        listen(&socket, &question, networks, &mut found)?;
    }
    if delivered == 0 {
        return Err(
            "같은 네트워크에 신호를 보내지 못했습니다. 네트워크 연결과 로컬 네트워크 권한을 확인하세요."
                .into(),
        );
    }
    Ok(found)
}

fn listen(
    socket: &UdpSocket,
    question: &str,
    networks: &[Network],
    found: &mut Vec<Found>,
) -> Result<(), String> {
    let deadline = Instant::now() + ROUND;
    let mut buffer = [0; MAX_DATAGRAM_BYTES];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        socket
            .set_read_timeout(Some(left))
            .map_err(|error| error.to_string())?;
        let Ok((size, from)) = socket.recv_from(&mut buffer) else {
            continue;
        };
        let Ok(Datagram::Here {
            question: answered,
            name,
            port,
        }) = serde_json::from_slice(&buffer[..size])
        else {
            continue;
        };
        let address = SocketAddr::new(from.ip(), port);
        if answered == question
            && network::contain(networks, from.ip())
            && found.len() < MAX_DESKTOPS
            && found.iter().all(|known| known.address != address)
        {
            found.push(Found {
                desktop: Desktop {
                    id: address.to_string(),
                    name: display_name(&name),
                },
                address,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    const HERE: Network = Network::new(Ipv4Addr::LOCALHOST, 8);

    #[test]
    fn a_search_lists_each_desktop_once_and_ignores_answers_to_another_question() {
        let desktop = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let door = desktop.local_addr().unwrap();
        thread::scope(|scope| {
            scope.spawn(move || {
                for _ in 0..ROUNDS {
                    let mut buffer = [0; MAX_DATAGRAM_BYTES];
                    let (size, from) = desktop.recv_from(&mut buffer).unwrap();
                    let Ok(Datagram::Find { question }) = serde_json::from_slice(&buffer[..size])
                    else {
                        panic!("not a question");
                    };
                    let answers = [("other", "가짜"), (question.as_str(), "서재\n맥.local")].map(
                        |(question, name)| {
                            serde_json::to_vec(&Datagram::Here {
                                question: question.into(),
                                name: name.into(),
                                port: 47_823,
                            })
                            .unwrap()
                        },
                    );
                    desktop.send_to(b"not json", from).unwrap();
                    for answer in answers {
                        desktop.send_to(&answer, from).unwrap();
                    }
                }
            });
            let found = find(&[door], &[HERE]).unwrap();
            let desktops: Vec<_> = found.into_iter().map(|found| found.desktop).collect();
            assert_eq!(
                desktops,
                [Desktop {
                    id: "127.0.0.1:47823".into(),
                    name: "서재맥".into(),
                }]
            );
        });
    }

    #[test]
    fn a_search_without_any_reachable_door_explains_what_to_check() {
        let error = find(&[], &[HERE]).err().unwrap();
        assert!(error.contains("로컬 네트워크 권한"), "{error}");
    }
}
