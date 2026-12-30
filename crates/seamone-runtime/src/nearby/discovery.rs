//! One question sent to every door on the network, and the answers that come back.

use seamone_core::nearby::{Datagram, Desktop, GROUP, display_name};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

const ROUNDS: u32 = 2;
const ROUND: Duration = Duration::from_millis(750);
const MAX_DESKTOPS: usize = 32;
pub(super) const MAX_DATAGRAM_BYTES: usize = 512;
const NO_NETWORK: &str = "연결된 네트워크가 없습니다. Wi-Fi나 유선 네트워크를 확인하세요.";

pub(super) struct Found {
    pub(super) desktop: Desktop,
    pub(super) address: SocketAddr,
}

/// The address the system would use to reach the group. Choosing a route sends nothing.
pub(super) fn own_address(port: u16) -> Result<Ipv4Addr, String> {
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|_| NO_NETWORK)?;
    route
        .connect((Ipv4Addr::from(GROUP), port))
        .map_err(|_| NO_NETWORK)?;
    match route.local_addr().map_err(|_| NO_NETWORK)?.ip() {
        IpAddr::V4(address) if !address.is_unspecified() => Ok(address),
        _ => Err(NO_NETWORK.into()),
    }
}

/// Asks every door twice, because Wi-Fi may drop a datagram, and lists each desktop once.
/// A time to live of one keeps the question from crossing a router.
pub(super) fn find(doors: &[SocketAddr]) -> Result<Vec<Found>, String> {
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
        listen(&socket, &question, &mut found)?;
    }
    if delivered == 0 {
        return Err(
            "같은 네트워크에 신호를 보내지 못했습니다. 네트워크 연결과 로컬 네트워크 권한을 확인하세요."
                .into(),
        );
    }
    Ok(found)
}

fn listen(socket: &UdpSocket, question: &str, found: &mut Vec<Found>) -> Result<(), String> {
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
            let found = find(&[door]).unwrap();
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
        let error = find(&[]).err().unwrap();
        assert!(error.contains("로컬 네트워크 권한"), "{error}");
    }
}
