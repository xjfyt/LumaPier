//! Only addresses advertised by the authorized peer can become destinations.
//! Rank before applying the signalling cap; VPNs and aliases can otherwise
//! consume all four slots ahead of the actual LAN.
use super::*;
use std::{collections::HashSet, net::UdpSocket};

#[derive(Clone, Copy)]
struct Interface {
    ip: Ipv4Addr,
    mask: u32,
    rank: u8,
}

impl Interface {
    fn new(ip: Ipv4Addr, prefix: u8, name: &str) -> Option<Self> {
        if !ip.is_private() || !(8..=30).contains(&prefix) {
            return None;
        }
        let name = name.to_ascii_lowercase();
        // Names are scheduling hints, not trust decisions. Keep virtual LANs
        // available, including bridged Hyper-V adapters and private VPNs.
        let rank = if [
            "vethernet",
            "vmware",
            "virtualbox",
            "vbox",
            "vmnet",
            "veth",
            "docker",
            "br-",
            "virbr",
            "utun",
            "tun",
            "tap",
            "wireguard",
            "tailscale",
            "zerotier",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        {
            2
        } else if ["eth", "en", "wl", "wi-fi", "wifi", "以太网", "无线"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            0
        } else {
            1
        };
        // Windows can list a host route before the actual subnet mask.
        // if-addrs exposes OnLinkPrefixLength directly on each address.
        let mask = u32::MAX << (32 - prefix);
        Some(Self { ip, mask, rank })
    }

    fn network(self) -> u32 {
        self.ip.to_bits() & self.mask
    }

    fn on_link(self, ip: Ipv4Addr) -> bool {
        let remote = ip.to_bits();
        ip.is_private()
            && ip != self.ip
            && remote & self.mask == self.network()
            && remote != self.network()
            && remote != (self.network() | !self.mask)
    }
}

pub(super) struct Interfaces {
    own: HashSet<Ipv4Addr>,
    available: Vec<Interface>,
}

impl Interfaces {
    pub(super) fn enumerate() -> Result<Self> {
        let mut own = HashSet::new();
        let mut available = Vec::new();
        for interface in if_addrs::get_if_addrs().map_err(|_| NO_ADAPTER)? {
            if let if_addrs::IfAddr::V4(entry) = interface.addr {
                // Self checks include unadvertised addresses and /32 routes.
                own.insert(entry.ip);
                if let Some(iface) = Interface::new(entry.ip, entry.prefixlen, &interface.name) {
                    available.push(iface);
                }
            }
        }
        if available.is_empty() {
            return Err(NO_ADAPTER);
        }
        Ok(Self { own, available })
    }

    pub(super) fn parse(&self, addrs: &[String]) -> Result<Vec<SocketAddrV4>> {
        if !(1..=MAX_ADDRS).contains(&addrs.len()) {
            return Err(UNAVAILABLE);
        }
        let mut peers = Vec::new();
        for raw in addrs {
            let addr = raw.parse::<SocketAddrV4>().map_err(|_| UNAVAILABLE)?;
            if !addr.ip().is_private() || addr.port() <= 1023 || addr.to_string() != *raw {
                return Err(UNAVAILABLE);
            }
            if !self.own.contains(addr.ip())
                && self.available.iter().any(|iface| iface.on_link(*addr.ip()))
                && !peers.contains(&addr)
            {
                peers.push(addr);
            }
        }
        if peers.is_empty() {
            Err(NO_MATCH)
        } else {
            Ok(peers)
        }
    }

    fn ranked(&self, peers: &[SocketAddrV4], preferred: &[Ipv4Addr]) -> Vec<Interface> {
        let mut interfaces: Vec<_> = self
            .available
            .iter()
            .copied()
            .filter(|iface| peers.is_empty() || peers.iter().any(|addr| iface.on_link(*addr.ip())))
            .collect();
        interfaces.sort_by_key(|iface| (!preferred.contains(&iface.ip), iface.rank));
        let mut networks = HashSet::new();
        let (mut unique, aliases): (Vec<_>, Vec<_>) = interfaces
            .into_iter()
            .partition(|iface| networks.insert((iface.network(), iface.mask)));
        unique.extend(aliases);
        unique
    }

    pub(super) fn bind(&self, peers: &[SocketAddrV4]) -> Result<Vec<Candidate>> {
        let preferred: Vec<_> = peers.iter().filter_map(route_to).collect();
        let mut local = Vec::new();
        for iface in self.ranked(peers, &preferred) {
            if local.iter().any(|c: &Candidate| c.iface.ip == iface.ip) {
                continue;
            }
            let Ok(endpoint) = Endpoint::client(SocketAddrV4::new(iface.ip, 0).into()) else {
                continue;
            };
            let Ok(std::net::SocketAddr::V4(addr)) = endpoint.local_addr() else {
                continue;
            };
            if addr.port() > 1023 {
                local.push(Candidate {
                    endpoint,
                    iface,
                    addr,
                });
            }
            if local.len() == MAX_ADDRS {
                break;
            }
        }
        if local.is_empty() {
            Err(NO_ADAPTER)
        } else {
            Ok(local)
        }
    }
}

// UDP connect performs a local routing lookup without transmitting a packet.
// It is only used on validated, on-link endpoints advertised by the peer.
fn route_to(addr: &SocketAddrV4) -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(addr).ok()?;
    match socket.local_addr().ok()? {
        std::net::SocketAddr::V4(local) => Some(*local.ip()),
        _ => None,
    }
}

pub(super) struct Candidate {
    endpoint: Endpoint,
    iface: Interface,
    pub(super) addr: SocketAddrV4,
}

pub(super) struct Path {
    pub(super) endpoint: Endpoint,
    pub(super) peers: Vec<SocketAddrV4>,
}

// A single listener per local endpoint dispatches exact peer addresses. Two
// concurrent accept loops on the same socket could steal each other's Initial.
pub(super) fn matched(local: Vec<Candidate>, peers: &[SocketAddrV4]) -> Result<Vec<Path>> {
    let mut paths = Vec::new();
    for candidate in local {
        let peers: Vec<_> = peers
            .iter()
            .copied()
            .filter(|addr| candidate.iface.on_link(*addr.ip()))
            .collect();
        if !peers.is_empty() {
            paths.push(Path {
                endpoint: candidate.endpoint,
                peers,
            });
        }
    }
    if paths.is_empty() {
        Err(NO_MATCH)
    } else {
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(ip: &str, name: &str) -> Interface {
        Interface::new(ip.parse().unwrap(), 24, name).unwrap()
    }

    #[test]
    fn only_private_nonlocal_unicast_candidates_on_the_same_network() {
        let lan = iface("192.168.41.7", "en0");
        let interfaces = Interfaces {
            available: vec![lan],
            own: HashSet::from([lan.ip, "192.168.41.8".parse().unwrap()]),
        };
        for addr in [
            "localhost:30000",
            "127.0.0.1:30000",
            "192.168.41.0:21300",
            "192.168.41.255:31300",
            "192.168.42.1:40577",
            "192.168.41.7:35001",
            "192.168.41.8:35001",
            "192.168.41.5:22",
            "203.0.113.1:21133",
            "[::1]:43000",
        ] {
            assert!(interfaces.parse(&[addr.into()]).is_err());
        }
        let peer = "192.168.41.3:50125".to_owned();
        assert!(interfaces.parse(&vec![peer.clone(); 5]).is_err());
        assert_eq!(interfaces.parse(&[peer.clone(), peer]).unwrap().len(), 1);
        assert_eq!(interfaces.parse(&["10.0.4.3:12345".into()]), Err(NO_MATCH));
    }

    #[test]
    fn aliases_and_virtual_adapters_do_not_hide_lan_interfaces() {
        let interfaces = Interfaces {
            own: HashSet::new(),
            available: vec![
                iface("172.20.0.1", "vEthernet (WSL)"),
                iface("172.21.0.1", "VMware Network Adapter VMnet1"),
                iface("172.22.0.1", "docker0"),
                iface("172.23.0.1", "utun2"),
                iface("192.168.1.2", "以太网"),
                iface("192.168.1.3", "以太网"),
                iface("192.168.2.2", "Wi-Fi"),
            ],
        };
        let ranked = interfaces.ranked(&[], &[]);
        assert_eq!(ranked[0].ip.to_string(), "192.168.1.2");
        assert_eq!(ranked[1].ip.to_string(), "192.168.2.2");
        let peer = "172.23.0.9:20000".parse().unwrap();
        let ranked = interfaces.ranked(&[peer], &[]);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].ip.to_string(), "172.23.0.1");
        let preferred = "192.168.1.3".parse().unwrap();
        assert_eq!(interfaces.ranked(&[], &[preferred])[0].ip, preferred);
    }
}
