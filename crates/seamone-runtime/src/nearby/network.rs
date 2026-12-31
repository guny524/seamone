//! The networks this device is attached to. They decide who counts as being on the same network.

use if_addrs::{IfAddr, Interface};
use std::net::{IpAddr, Ipv4Addr};

/// One IPv4 network and this device's own address in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Network {
    address: Ipv4Addr,
    prefix: u8,
}

impl Network {
    #[cfg(any(test, feature = "test-support"))]
    pub(super) const fn new(address: Ipv4Addr, prefix: u8) -> Self {
        Self { address, prefix }
    }

    /// Leaves out this machine's own loopback, tunnels such as a VPN whose far end is somewhere
    /// else, and interfaces without a link. A missing netmask reads as a prefix of zero and would
    /// match every address, so it counts as no network.
    fn of(interface: &Interface) -> Option<Self> {
        let IfAddr::V4(own) = &interface.addr else {
            return None;
        };
        let is_local = interface.is_oper_up()
            && !interface.is_p2p()
            && !own.ip.is_loopback()
            && own.prefixlen > 0;
        is_local.then_some(Self {
            address: own.ip,
            prefix: own.prefixlen,
        })
    }

    fn contains(self, peer: IpAddr) -> bool {
        let IpAddr::V4(peer) = peer else {
            return false;
        };
        let differing = self.address.to_bits() ^ peer.to_bits();
        differing.leading_zeros() >= u32::from(self.prefix)
    }

    /// The addresses that share the first three numbers with this device, as far as the network
    /// reaches.
    pub(super) fn neighbours(self) -> impl Iterator<Item = Ipv4Addr> {
        let [first, second, third, _] = self.address.octets();
        (1..=254)
            .map(move |last| Ipv4Addr::new(first, second, third, last))
            .filter(move |neighbour| self.contains(IpAddr::V4(*neighbour)))
    }
}

pub(super) fn contain(networks: &[Network], peer: IpAddr) -> bool {
    networks.iter().any(|network| network.contains(peer))
}

/// Asked again for every device, because the network can change while a desktop waits. Without an
/// answer from the system nobody counts as being on the same network.
pub(super) fn attached() -> Vec<Network> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .iter()
        .filter_map(Network::of)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use if_addrs::{IfOperStatus, Ifv4Addr, Ifv6Addr};
    use std::net::Ipv6Addr;

    fn interface(address: [u8; 4], prefix: u8) -> Interface {
        Interface {
            name: "en0".into(),
            addr: IfAddr::V4(Ifv4Addr {
                ip: address.into(),
                netmask: Ipv4Addr::UNSPECIFIED,
                prefixlen: prefix,
                broadcast: None,
            }),
            index: None,
            oper_status: IfOperStatus::Up,
            is_p2p: false,
            mac_addr: None,
            #[cfg(windows)]
            adapter_name: String::new(),
        }
    }

    fn network(address: [u8; 4], prefix: u8) -> Network {
        Network::of(&interface(address, prefix)).unwrap()
    }

    #[test]
    fn the_length_of_the_prefix_decides_who_is_on_the_same_network() {
        let home = network([192, 168, 0, 20], 24);
        let office = network([10, 1, 2, 3], 16);
        let half = network([192, 168, 0, 20], 25);
        let alone = network([192, 168, 0, 20], 32);
        for (network, peer, same) in [
            (home, [192, 168, 0, 77], true),
            (home, [192, 168, 1, 77], false),
            (home, [8, 8, 8, 8], false),
            (office, [10, 1, 200, 9], true),
            (office, [10, 2, 2, 3], false),
            (half, [192, 168, 0, 127], true),
            (half, [192, 168, 0, 128], false),
            (alone, [192, 168, 0, 20], true),
            (alone, [192, 168, 0, 21], false),
        ] {
            assert_eq!(network.contains(peer.into()), same, "{network:?} {peer:?}");
        }
        let mapped = Ipv4Addr::new(192, 168, 0, 77).to_ipv6_mapped();
        assert!(!home.contains(mapped.into()));
    }

    #[test]
    fn only_a_linked_interface_with_a_netmask_joins_a_local_network() {
        let usual = interface([192, 168, 0, 20], 24);
        assert!(Network::of(&usual).is_some());
        let tunnel = Interface {
            is_p2p: true,
            ..usual.clone()
        };
        let unplugged = Interface {
            oper_status: IfOperStatus::Down,
            ..usual.clone()
        };
        let newer = Interface {
            addr: IfAddr::V6(Ifv6Addr {
                ip: Ipv6Addr::LOCALHOST,
                netmask: Ipv6Addr::UNSPECIFIED,
                prefixlen: 0,
                broadcast: None,
            }),
            ..usual
        };
        let itself = interface([127, 0, 0, 1], 8);
        let unmasked = interface([192, 168, 0, 20], 0);
        for other in [tunnel, unplugged, newer, itself, unmasked] {
            assert_eq!(Network::of(&other), None, "{other:?}");
        }
    }

    #[test]
    fn neighbours_stay_inside_the_network() {
        let home = network([192, 168, 0, 20], 24);
        assert_eq!(home.neighbours().count(), 254);
        let hotspot = network([172, 20, 10, 2], 28);
        let neighbours: Vec<_> = hotspot.neighbours().collect();
        assert_eq!(neighbours.first(), Some(&Ipv4Addr::new(172, 20, 10, 1)));
        assert_eq!(neighbours.last(), Some(&Ipv4Addr::new(172, 20, 10, 15)));
    }

    #[test]
    fn this_device_reaches_itself_on_its_own_networks_but_not_through_loopback() {
        let networks = attached();
        for network in &networks {
            assert!(network.contains(network.address.into()));
        }
        let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert!(!contain(&networks, loopback));
    }
}
