//! Only addresses advertised by the authorized peer can become destinations.
//! Rank before applying the signalling cap; VPNs and aliases can otherwise
//! consume all four slots ahead of the actual LAN.
use super::*;
use std::{collections::HashSet, net::UdpSocket};

const ROUTED_PORT_MIN: u16 = 49_152;
const MAX_PORT_SAMPLES: usize = 8;

// Tailscale device space, excluding network endpoints, internal services
// (including Quad100) and tshello. Keep in sync with the signalling server.
// https://tailscale.com/docs/reference/reserved-ip-addresses
pub(super) fn is_tailnet(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    matches!(octets, [100, 64..=127, _, _])
        && !matches!(
            octets,
            [100, 64, 0, 0]
                | [100, 127, 255, 255]
                | [100, 100, 0 | 100, _]
                | [100, 115, 92 | 93, _]
                | [100, 101, 102, 103]
        )
}

// if-addrs exposes FriendlyName on Windows. An Apple utun name alone
// identifies no particular VPN; require Tailscale's IPv6 prefix on it too.
fn tailscale_adapter(name: &str, has_tailnet_v6: bool) -> bool {
    let name = name.to_ascii_lowercase();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    name == "tailscale"
        || name.strip_prefix("tailscale ").is_some_and(digits)
        || name.strip_prefix("tailscale").is_some_and(digits)
        || (has_tailnet_v6 && name.strip_prefix("utun").is_some_and(digits))
}

#[derive(Clone, Copy)]
struct Interface {
    ip: Ipv4Addr,
    mask: u32,
    rank: u8,
    index: Option<u32>,
}

impl Interface {
    fn tailnet(ip: Ipv4Addr, name: &str, has_tailnet_v6: bool) -> Option<Self> {
        // The OS can report a host route (/32), even when peers are
        // reachable. Group candidates by overlay, then check the OS route.
        (is_tailnet(ip) && tailscale_adapter(name, has_tailnet_v6)).then_some(Self {
            ip,
            mask: u32::MAX << 22,
            rank: 3,
            index: None,
        })
    }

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
        Some(Self {
            ip,
            mask,
            rank,
            index: None,
        })
    }

    fn network(self) -> u32 {
        self.ip.to_bits() & self.mask
    }

    fn on_link(self, ip: Ipv4Addr) -> bool {
        let remote = ip.to_bits();
        (ip.is_private() || is_tailnet(ip))
            && ip != self.ip
            && remote & self.mask == self.network()
            && remote != self.network()
            && remote != (self.network() | !self.mask)
    }

    // An office can route between several access VLANs. Limit this extra
    // attempt to a nearby private unicast and a dynamic peer port. Never
    // reinterpret our own network or broadcast address as a routed peer.
    fn routed(self, peer: &SocketAddrV4) -> bool {
        let ip = *peer.ip();
        let host = ip.to_bits() & !self.mask;
        self.ip.is_private()
            && ip.is_private()
            && self.ip.to_bits() >> 16 == ip.to_bits() >> 16
            && ip.to_bits() & self.mask != self.network()
            && host != 0
            && host != !self.mask
            && !matches!(ip.octets()[3], 0 | 255)
            && peer.port() >= ROUTED_PORT_MIN
    }

    // Some systems allocate ephemeral ports below the routed-peer threshold.
    // Keep the first socket for on-link use while sampling only OS-assigned
    // ports. The viewer has to advertise before it knows the host's addresses.
    fn choose_socket<S>(
        self,
        peers: &[SocketAddrV4],
        sockets: impl Iterator<Item = (S, SocketAddrV4)>,
    ) -> Option<(S, SocketAddrV4)> {
        let mut sockets = sockets
            .take(MAX_PORT_SAMPLES)
            .filter(|(_, addr)| addr.port() > 1023);
        let first = sockets.next()?;
        if first.1.port() < ROUTED_PORT_MIN
            && self.ip.is_private()
            && (peers.is_empty() || peers.iter().any(|peer| self.routed(peer)))
            && let Some(high) = sockets.find(|(_, addr)| addr.port() >= ROUTED_PORT_MIN)
        {
            return Some(high);
        }
        Some(first)
    }

    fn reaches(
        self,
        peer: &SocketAddrV4,
        route: impl FnOnce(&SocketAddrV4) -> Option<Ipv4Addr>,
    ) -> bool {
        if self.on_link(*peer.ip()) {
            return !is_tailnet(self.ip) || route(peer) == Some(self.ip);
        }
        if !self.routed(peer) {
            return false;
        }
        match route(peer) {
            Some(src) if src == self.ip => true,
            // A Windows TUN may use benchmark space as its default route.
            // Check the same local binding as Quinn only in that case.
            // Never substitute a different private or public egress.
            #[cfg(windows)]
            Some(src) if matches!(src.octets(), [198, 18 | 19, ..]) => {
                route_from(self.ip, peer) == Some(self.ip)
            }
            _ => false,
        }
    }
}

pub(super) struct Interfaces {
    own: HashSet<Ipv4Addr>,
    available: Vec<Interface>,
}

impl Interfaces {
    pub(super) fn enumerate(tailnet: bool) -> Result<Self> {
        let adapters = if_addrs::get_if_addrs().map_err(|_| NO_ADAPTER)?;
        Self::from_adapters(tailnet, &adapters)
    }

    fn from_adapters(tailnet: bool, adapters: &[if_addrs::Interface]) -> Result<Self> {
        let mut own = HashSet::new();
        let mut available = Vec::new();
        let mut ambiguous = HashSet::new();
        for interface in adapters {
            if let if_addrs::IfAddr::V4(entry) = &interface.addr {
                // Self checks include unadvertised addresses and /32 routes.
                if !own.insert(entry.ip) && is_tailnet(entry.ip) {
                    // A route's source IP cannot distinguish two adapters.
                    ambiguous.insert(entry.ip);
                }
                if let Some(mut iface) = Interface::new(entry.ip, entry.prefixlen, &interface.name)
                {
                    iface.index = interface.index;
                    available.push(iface);
                } else if tailnet && is_tailnet(entry.ip) {
                    let has_tailnet_v6 = adapters.iter().any(|other| {
                        other.name == interface.name
                            && matches!(&other.addr, if_addrs::IfAddr::V6(v6)
                                if matches!(v6.ip.segments(), [0xfd7a,0x115c,0xa1e0,..])
                                && !matches!(v6.ip.segments(), [_,_,_,0,0,0,0,0 | 0x53]))
                    });
                    if let Some(iface) =
                        Interface::tailnet(entry.ip, &interface.name, has_tailnet_v6)
                    {
                        available.push(iface);
                    }
                }
            }
        }
        available.retain(|iface| !ambiguous.contains(&iface.ip));
        if available.is_empty() {
            return Err(NO_ADAPTER);
        }
        Ok(Self { own, available })
    }

    pub(super) fn parse(&self, addrs: &[String]) -> Result<Vec<SocketAddrV4>> {
        self.parse_with(addrs, route_to)
    }

    fn parse_with(
        &self,
        addrs: &[String],
        route: impl Fn(&SocketAddrV4) -> Option<Ipv4Addr>,
    ) -> Result<Vec<SocketAddrV4>> {
        if !(1..=MAX_ADDRS).contains(&addrs.len()) {
            return Err(UNAVAILABLE);
        }
        let mut peers = Vec::new();
        for raw in addrs {
            let addr = raw.parse::<SocketAddrV4>().map_err(|_| UNAVAILABLE)?;
            if !(addr.ip().is_private() || is_tailnet(*addr.ip()))
                || addr.port() <= 1023
                || addr.to_string() != *raw
            {
                return Err(UNAVAILABLE);
            }
            if !self.own.contains(addr.ip())
                && !peers.contains(&addr)
                && self
                    .available
                    .iter()
                    .any(|iface| iface.reaches(&addr, &route))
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
            .filter(|iface| {
                peers.is_empty()
                    || (peers
                        .iter()
                        .any(|addr| iface.on_link(*addr.ip()) || iface.routed(addr))
                        && (!is_tailnet(iface.ip) || preferred.contains(&iface.ip)))
            })
            .collect();
        interfaces.sort_by_key(|iface| {
            (
                is_tailnet(iface.ip),
                !peers.iter().any(|addr| iface.on_link(*addr.ip())),
                !preferred.contains(&iface.ip),
                iface.rank,
            )
        });
        let mut networks = HashSet::new();
        let mut unique = Vec::new();
        let mut aliases = Vec::new();
        let mut alternate_lans = Vec::new();
        let mut adapters = HashSet::new();
        for iface in interfaces {
            // Before the viewer knows the peer, two independent NICs on
            // the same subnet are useful alternatives. A second address
            // on one NIC should still wait behind distinct networks.
            let distinct_lan = peers.is_empty()
                && iface.rank == 0
                && iface
                    .index
                    .is_some_and(|index| index != 0 && adapters.insert(index));
            if networks.insert((iface.network(), iface.mask)) {
                unique.push(iface);
            } else if distinct_lan {
                alternate_lans.push(iface);
            } else {
                aliases.push(iface);
            }
        }
        if !alternate_lans.is_empty() {
            // Only the initial offer is reordered. For the host, retain
            // the actual source route ranking of the viewer's candidates.
            let before_virtual = unique.partition_point(|iface| iface.rank < 2);
            unique.splice(before_virtual..before_virtual, alternate_lans);
        }
        unique.extend(aliases);
        // Reserve one signalling slot without taking the LAN's head start.
        if let Some(i) = unique.iter().position(|iface| is_tailnet(iface.ip))
            && i >= MAX_ADDRS
        {
            let tailnet = unique.remove(i);
            unique.insert(MAX_ADDRS - 1, tailnet);
        }
        unique
    }

    pub(super) fn bind(&self, peers: &[SocketAddrV4]) -> Result<Vec<Candidate>> {
        let preferred: Vec<_> = peers.iter().filter_map(route_to).collect();
        let runtime = quinn::default_runtime().ok_or(NO_ADAPTER)?;
        let mut local = Vec::new();
        for iface in self.ranked(peers, &preferred) {
            if local.iter().any(|c: &Candidate| c.iface.ip == iface.ip) {
                continue;
            }
            // A routed peer may share a /16 with several virtual adapters.
            // Do not let unusable sources consume the host's four offers.
            if !peers.is_empty() && !peers.iter().any(|addr| iface.reaches(addr, route_to)) {
                continue;
            }
            let sockets = std::iter::from_fn(|| {
                let socket = UdpSocket::bind((iface.ip, 0)).ok()?;
                let std::net::SocketAddr::V4(addr) = socket.local_addr().ok()? else {
                    return None;
                };
                Some((socket, addr))
            });
            let Some((socket, addr)) = iface.choose_socket(peers, sockets) else {
                continue;
            };
            let Ok(endpoint) = Endpoint::new(Default::default(), None, socket, runtime.clone())
            else {
                continue;
            };
            local.push(Candidate {
                endpoint,
                iface,
                addr,
            });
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
// Only the authorized peer's validated candidates reach this lookup.
fn route_to(addr: &SocketAddrV4) -> Option<Ipv4Addr> {
    route_from(Ipv4Addr::UNSPECIFIED, addr)
}

fn route_from(source: Ipv4Addr, addr: &SocketAddrV4) -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((source, 0)).ok()?;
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
    pub(super) on_link_count: usize,
}

pub(super) struct Matched {
    pub(super) paths: Vec<Path>,
    pub(super) routed_only: bool,
}

// A single listener per local endpoint dispatches exact peer addresses. Two
// concurrent accept loops on the same socket could steal each other's Initial.
pub(super) fn matched(local: Vec<Candidate>, peers: &[SocketAddrV4]) -> Result<Matched> {
    let mut paths = Vec::new();
    let mut routed_only = true;
    for candidate in local {
        let mut peers: Vec<_> = peers
            .iter()
            .copied()
            // Recheck at pairing time. A disconnected VPN must never send
            // a QUIC attempt through an unrelated carrier's CGNAT route.
            .filter(|addr| candidate.iface.reaches(addr, route_to))
            .collect();
        if !peers.is_empty() {
            peers.sort_by_key(|peer| !candidate.iface.on_link(*peer.ip()));
            let on_link_count = peers.partition_point(|peer| candidate.iface.on_link(*peer.ip()));
            routed_only &= on_link_count == 0;
            paths.push(Path {
                endpoint: candidate.endpoint,
                peers,
                on_link_count,
            });
        }
    }
    if paths.is_empty() {
        Err(NO_MATCH)
    } else {
        Ok(Matched { paths, routed_only })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(ip: &str, name: &str) -> Interface {
        Interface::new(ip.parse().unwrap(), 24, name).unwrap()
    }

    fn adapter(name: &str, ip: &str) -> if_addrs::Interface {
        let addr = match ip.parse::<std::net::IpAddr>().unwrap() {
            std::net::IpAddr::V4(ip) => if_addrs::IfAddr::V4(if_addrs::Ifv4Addr {
                ip,
                prefixlen: 32,
                netmask: Ipv4Addr::BROADCAST,
                broadcast: None,
            }),
            std::net::IpAddr::V6(ip) => if_addrs::IfAddr::V6(if_addrs::Ifv6Addr {
                ip,
                prefixlen: 128,
                netmask: std::net::Ipv6Addr::from(u128::MAX),
                broadcast: None,
            }),
        };
        if_addrs::Interface {
            name: name.into(),
            addr,
            index: None,
            #[cfg(windows)]
            adapter_name: String::new(),
        }
    }

    #[test]
    fn tailnet_requires_negotiation_and_a_distinguishable_device_interface() {
        let ip = "100.70.1.2";
        for name in ["Tailscale", "Tailscale 2", "tailscale0"] {
            let adapters = [adapter(name, ip)];
            assert!(Interfaces::from_adapters(false, &adapters).is_err());
            assert!(Interfaces::from_adapters(true, &adapters).is_ok());
        }
        for name in ["Ethernet", "WWAN", "tailscale-proxy", "utun3", "wg0"] {
            assert!(Interfaces::from_adapters(true, &[adapter(name, ip)]).is_err());
        }
        assert!(
            Interfaces::from_adapters(true, &[adapter("tailscale0", ip), adapter("wwan0", ip)])
                .is_err()
        );
        let utun = adapter("utun3", ip);
        for other in [
            adapter("utun2", "fd7a:115c:a1e0::abcd"),
            adapter("utun3", "fd7a:115c:a1e0::53"),
            adapter("utun3", "fd7a:115c:a1e1::abcd"),
        ] {
            assert!(Interfaces::from_adapters(true, &[utun.clone(), other]).is_err());
        }
        assert!(
            Interfaces::from_adapters(true, &[utun, adapter("utun3", "fd7a:115c:a1e0::abcd")])
                .is_ok()
        );
    }

    #[test]
    fn host_routes_require_matching_tailnet_source_and_exclude_reserved_addresses() {
        let ip = "100.70.1.2";
        let interfaces = Interfaces::from_adapters(true, &[adapter("Tailscale", ip)]).unwrap();
        for bad in [
            "100.63.255.255",
            "100.64.0.0",
            "100.100.0.88",
            "100.100.100.100",
            "100.101.102.103",
            "100.115.92.0",
            "100.115.93.255",
            "100.127.255.255",
            "100.128.0.1",
            ip,
        ] {
            assert!(
                interfaces
                    .parse_with(&[format!("{bad}:40000")], |_| panic!(
                        "unexpected routing lookup"
                    ))
                    .is_err()
            );
        }
        let local = ip.parse().unwrap();
        for remote in [
            "100.64.0.1",
            "100.100.1.1",
            "100.115.94.0",
            "100.127.255.254",
        ] {
            let addrs = [format!("{remote}:40000")];
            assert_eq!(interfaces.parse_with(&addrs, |_| None), Err(NO_MATCH));
            assert_eq!(
                interfaces.parse_with(&addrs, |_| Some("100.70.1.3".parse().unwrap())),
                Err(NO_MATCH)
            );
            assert_eq!(
                interfaces
                    .parse_with(&addrs, |_| Some(local))
                    .unwrap()
                    .len(),
                1
            );
        }
    }

    #[test]
    fn reserve_a_tailnet_offer_but_keep_the_lan_first_and_usable_without_tailscale() {
        let mut list =
            Interfaces::from_adapters(true, &[adapter("tailscale0", "100.66.0.20")]).unwrap();
        let tailnet = list.available[0];
        let lan = iface("192.168.41.7", "en0");
        list.available.extend([
            lan,
            iface("172.21.0.1", "docker0"),
            iface("172.22.0.1", "docker1"),
            iface("172.23.0.1", "docker2"),
        ]);
        let offers = list.ranked(&[], &[]);
        assert_eq!(offers[0].ip, lan.ip);
        assert_eq!(offers[MAX_ADDRS - 1].ip, tailnet.ip);
        let addrs = ["100.98.0.2:50001".into(), "192.168.41.5:50002".into()];
        let peers = list.parse_with(&addrs, |_| Some(tailnet.ip)).unwrap();
        let ranked = list.ranked(&peers, &[tailnet.ip]);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].ip, lan.ip);
        assert_eq!(list.parse_with(&addrs, |_| None).unwrap(), vec![peers[1]]);
        list.available.remove(0);
        assert_eq!(
            list.parse_with(&addrs, |_| panic!("unexpected routing lookup"))
                .unwrap(),
            vec![peers[1]]
        );
    }

    #[test]
    fn on_link_candidates_exclude_self_reserved_and_non_unicast_addresses() {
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
    fn routed_offers_prefer_high_ports_but_retain_the_first_usable_socket() {
        let lan = iface("172.22.7.18", "en0");
        let local = "172.22.7.22:40001".parse().unwrap();
        let routed = "172.22.32.9:55331".parse().unwrap();
        let low = ((), SocketAddrV4::new(lan.ip, 40000));
        let high = ((), SocketAddrV4::new(lan.ip, 49152));
        let pool = || [low, high].into_iter();
        assert_eq!(lan.choose_socket(&[], pool()), Some(high));
        assert_eq!(lan.choose_socket(&[routed], pool()), Some(high));
        let mut same_subnet = pool();
        assert_eq!(lan.choose_socket(&[local], &mut same_subnet), Some(low));
        assert_eq!(same_subnet.next(), Some(high));

        let mut ports = [((), SocketAddrV4::new(lan.ip, 40002)); MAX_PORT_SAMPLES + 1];
        ports[0] = low;
        ports[MAX_PORT_SAMPLES] = high;
        assert_eq!(lan.choose_socket(&[], ports.into_iter()), Some(low));
    }

    #[test]
    fn routed_office_subnets_need_a_matching_source_and_an_ephemeral_peer_port() {
        let lan = Interface::new("172.22.7.18".parse().unwrap(), 23, "Wi-Fi").unwrap();
        let interfaces = Interfaces {
            available: vec![lan],
            own: HashSet::from([lan.ip]),
        };
        let peer = "172.22.32.9:55331".parse::<SocketAddrV4>().unwrap();
        let addrs = [peer.to_string()];
        let accepted = interfaces.parse_with(&addrs, |_| Some(lan.ip)).unwrap();
        assert_eq!(accepted, [peer]);
        assert_eq!(interfaces.ranked(&accepted, &[lan.ip]).len(), 1);
        assert_eq!(interfaces.parse_with(&addrs, |_| None), Err(NO_MATCH));
        for source in ["10.0.0.2", "100.98.12.2", "203.0.113.21"] {
            assert_eq!(
                interfaces.parse_with(&addrs, |_| source.parse().ok()),
                Err(NO_MATCH)
            );
        }
        for dest in [
            "172.22.32.9:49151",
            "172.22.32.255:55331",
            "172.22.32.0:55331",
            "172.23.32.9:55331",
        ] {
            assert_eq!(
                interfaces.parse_with(&[dest.into()], |_| Some(lan.ip)),
                Err(NO_MATCH)
            );
        }
        let neighbor = iface("172.22.32.7", "vEthernet");
        let mixed = Interfaces {
            available: vec![lan, neighbor],
            own: HashSet::from([lan.ip, neighbor.ip]),
        };
        assert_eq!(mixed.ranked(&accepted, &[lan.ip])[0].ip, neighbor.ip);
    }

    #[test]
    fn independent_wired_and_wifi_sources_precede_virtual_networks_but_not_distinct_lans() {
        let local = |name: &str, ip: &str, index| {
            let mut entry = adapter(name, ip);
            entry.index = Some(index);
            let if_addrs::IfAddr::V4(v4) = &mut entry.addr else {
                unreachable!()
            };
            v4.prefixlen = 24;
            v4.netmask = Ipv4Addr::new(255, 255, 255, 0);
            entry
        };
        let adapters = [
            local("Ethernet", "192.168.1.2", 2),
            local("Ethernet", "192.168.1.3", 2),
            local("Wi-Fi", "192.168.1.4", 8),
            local("Ethernet 2", "192.168.2.7", 9),
            local("vEthernet", "172.22.0.3", 10),
            local("docker0", "172.23.0.2", 11),
            adapter("Tailscale", "100.66.0.20"),
        ];
        let interfaces = Interfaces::from_adapters(true, &adapters).unwrap();
        let offers: Vec<_> = interfaces
            .ranked(&[], &[])
            .iter()
            .take(MAX_ADDRS)
            .map(|iface| iface.ip.to_string())
            .collect();
        assert_eq!(
            offers,
            ["192.168.1.2", "192.168.2.7", "192.168.1.4", "100.66.0.20"]
        );
        let neighbor = "192.168.1.100:51000".parse().unwrap();
        let preferred = "192.168.1.4".parse().unwrap();
        assert_eq!(
            interfaces.ranked(&[neighbor], &[preferred])[0].ip,
            preferred
        );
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
