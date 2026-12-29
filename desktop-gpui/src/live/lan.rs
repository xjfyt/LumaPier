//! One authorized desktop session, one mutually authenticated QUIC stream.
//! The account socket exchanges fresh public certificates and private-subnet
//! candidates. The LAN connection never carries account credentials.
mod candidates;
mod race;
use base64::{Engine, engine::general_purpose::STANDARD};
use candidates::{Interfaces, Matched, Path, matched};
use quinn::{
    Connection, Endpoint, RecvStream, SendStream, VarInt,
    crypto::rustls::{QuicClientConfig, QuicServerConfig},
};
use rustls::{
    RootCertStore,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, timeout, timeout_at},
};

const DNS: &str = "desktop.lumapier.invalid";
const ALPN: &[u8] = b"lumapier-desktop/1";
const LIMIT: usize = 1024 * 1024 + 36;
const MAX_ADDRS: usize = 4;
const WAIT: Duration = Duration::from_secs(1);
const NEGOTIATION_LIMIT: Duration = Duration::from_secs(4);
const PRIVATE_HANDSHAKE: Duration = Duration::from_millis(1800);
const ROUTED_HANDSHAKE: Duration = Duration::from_millis(1350);
pub(super) const UNAVAILABLE: &str = "直连握手或身份验证失败";
pub(super) const NO_ADAPTER: &str = "无可用私网网卡";
pub(super) const NO_MATCH: &str = "没有可用的局域网或 Tailscale 路径";
pub(super) const NO_OFFER: &str = "未收到对端直连地址";
pub(super) const TIMEOUT: &str = "直连握手超时";
pub(super) const CLOSED: &str = "直连已断开";
type Result<T> = std::result::Result<T, &'static str>;

pub(super) enum Notice {
    Candidates {
        cert: String,
        addrs: Vec<String>,
    },
    Connected(super::MediaPath),
    Unavailable(&'static str),
    // Local queue progress, never sent over the wire.
    InputQueued,
    Data(Vec<u8>),
    Stats {
        rtt_ms: u32,
        lost_packets: u64,
        sent_packets: u64,
    },
}

struct Identity {
    cert: CertificateDer<'static>,
    key: PrivatePkcs8KeyDer<'static>,
}

impl Identity {
    fn create() -> Result<Self> {
        let pair =
            rcgen::generate_simple_self_signed(vec![DNS.to_owned()]).map_err(|_| UNAVAILABLE)?;
        Ok(Self {
            cert: pair.cert.into(),
            key: pair.signing_key.serialize_der().into(),
        })
    }

    fn public(&self) -> String {
        STANDARD.encode(self.cert.as_ref())
    }
}

struct Channel {
    conn: Connection,
    tx: SendStream,
    rx: RecvStream,
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.conn.close(0u8.into(), b"");
    }
}

enum Role<'a> {
    Viewer,
    Host(&'a mpsc::Sender<Notice>, Notice),
}

// Keep QUIC discovery on a physical LAN. Inside the 1280-byte Tailscale
// tunnel, keep the 1200-byte QUIC payload and leave room for UDP and IP.
fn settings(viewer: bool, tailnet: bool) -> Arc<quinn::TransportConfig> {
    let mut transport = quinn::TransportConfig::default();
    transport
        .max_concurrent_uni_streams(0u8.into())
        .max_concurrent_bidi_streams(u8::from(!viewer).into())
        .send_window(256 * 1024)
        .receive_window(VarInt::from_u32(512 * 1024))
        .stream_receive_window(VarInt::from_u32(512 * 1024))
        .datagram_receive_buffer_size(None)
        .keep_alive_interval(Some(Duration::from_millis(750)))
        .max_idle_timeout(Some(VarInt::from_u32(3000).into()));

    if tailnet {
        transport.initial_mtu(1200).mtu_discovery_config(None);
    } else {
        // A lost Initial, including a reverse attempt arriving before the
        // WSS offer, should get another chance within the private LAN budget.
        // Only the estimate before the first measured RTT is affected.
        transport.initial_rtt(Duration::from_millis(80));
    }
    Arc::new(transport)
}

async fn connect(role: Role<'_>, paths: Vec<Path>, id: Identity, peer: &str) -> Result<Channel> {
    if peer.len() > 900 {
        return Err(UNAVAILABLE);
    }
    let cert = CertificateDer::from(STANDARD.decode(peer).map_err(|_| UNAVAILABLE)?);
    if cert == id.cert {
        return Err(UNAVAILABLE);
    }
    let mut store = RootCertStore::empty();
    store.add(cert.clone()).map_err(|_| UNAVAILABLE)?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    // The desktop role controls who opens the stream, regardless of which
    // peer initiated QUIC. Both directions use the same WSS-approved identity.
    let viewer = matches!(role, Role::Viewer);
    let mut tls = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| UNAVAILABLE)?
        .with_root_certificates(store.clone())
        .with_client_auth_cert(vec![id.cert.clone()], id.key.clone_key().into())
        .map_err(|_| UNAVAILABLE)?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let crypto = QuicClientConfig::try_from(tls).map_err(|_| UNAVAILABLE)?;
    let mut client = quinn::ClientConfig::new(Arc::new(crypto));
    client.transport_config(settings(viewer, false));

    let verify = rustls::server::WebPkiClientVerifier::builder_with_provider(
        Arc::new(store),
        provider.clone(),
    )
    .build()
    .map_err(|_| UNAVAILABLE)?;
    let mut tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| UNAVAILABLE)?
        .with_client_cert_verifier(verify)
        .with_single_cert(vec![id.cert], id.key.into())
        .map_err(|_| UNAVAILABLE)?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let crypto = QuicServerConfig::try_from(tls).map_err(|_| UNAVAILABLE)?;
    let mut server = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    server
        .transport_config(settings(viewer, false))
        .migration(false)
        .max_incoming(MAX_ADDRS);
    for path in &paths {
        let mut listener = server.clone();
        if path
            .peers
            .first()
            .is_some_and(|a| candidates::is_tailnet(*a.ip()))
        {
            listener.transport_config(settings(viewer, true));
        }
        path.endpoint.set_server_config(Some(listener));
    }
    if let Role::Host(local, proposal) = role {
        local.send(proposal).await.map_err(|_| CLOSED)?;
    }
    race::connect(&paths, client, &cert, viewer).await
}

async fn negotiate<'a>(
    viewer: bool,
    tailnet: bool,
    local: &'a mpsc::Sender<Notice>,
    remote: oneshot::Receiver<(String, Vec<String>)>,
) -> Result<(Role<'a>, Matched, Identity, String)> {
    let interfaces = tokio::task::spawn_blocking(move || Interfaces::enumerate(tailnet))
        .await
        .map_err(|_| NO_ADAPTER)??;
    let identity = Identity::create()?;
    let proposal = |bound: &[candidates::Candidate]| Notice::Candidates {
        cert: identity.public(),
        addrs: bound.iter().map(|c| c.addr.to_string()).collect(),
    };
    if viewer {
        let bound = interfaces.bind(&[])?;
        local.send(proposal(&bound)).await.map_err(|_| CLOSED)?;
        let (peer, addrs) = remote.await.map_err(|_| NO_OFFER)?;
        let paths = matched(bound, &interfaces.parse(&addrs)?)?;
        Ok((Role::Viewer, paths, identity, peer))
    } else {
        let (peer, addrs) = remote.await.map_err(|_| NO_OFFER)?;
        let peers = interfaces.parse(&addrs)?;
        // The host knows the viewer's candidates. Filter before binding so
        // unrelated adapters cannot displace a usable network.
        let bound = interfaces.bind(&peers)?;
        let role = Role::Host(local, proposal(&bound));
        Ok((role, matched(bound, &peers)?, identity, peer))
    }
}

fn handshake_deadline(matched: &Matched, now: Instant, total: Instant) -> Instant {
    if matched.routed_only {
        total.min(now + ROUTED_HANDSHAKE)
    } else if matched.paths.iter().any(|path| {
        path.peers
            .iter()
            .any(|addr| candidates::is_tailnet(*addr.ip()))
    }) {
        // An overlay can have a long RTT even on a private-looking address.
        // Only actual matched peers qualify, not an idle local VPN adapter.
        total
    } else {
        total.min(now + PRIVATE_HANDSHAKE)
    }
}

async fn start(
    viewer: bool,
    tailnet: bool,
    local: &mpsc::Sender<Notice>,
    remote: oneshot::Receiver<(String, Vec<String>)>,
) -> Result<Channel> {
    let deadline = Instant::now() + NEGOTIATION_LIMIT;
    let (role, matched, id, peer) =
        tokio::time::timeout_at(deadline, negotiate(viewer, tailnet, local, remote))
            .await
            .map_err(|_| NO_OFFER)??;
    // Do not delay the first relay frame for the QUIC idle timeout on
    // isolated private networks. Certificate exchange shares the same clock.
    let deadline = handshake_deadline(&matched, Instant::now(), deadline);
    tokio::time::timeout_at(deadline, connect(role, matched.paths, id, &peer))
        .await
        .map_err(|_| TIMEOUT)?
}

// A 600 KiB key can take >1 s even on a congested local Wi-Fi link.
// Keep a hard cap in addition to the idle deadline so a trickle of
// bytes cannot hold the only ordered stream open indefinitely.
fn packet_timeout(bytes: usize) -> Duration {
    if bytes <= 64 * 1024 {
        return WAIT;
    }
    WAIT + Duration::from_secs_f64((bytes as f64 / 250_000.).min(4.))
}

fn progress_deadline(end: Instant) -> Result<Instant> {
    let now = Instant::now();
    if now >= end {
        return Err(CLOSED);
    }
    Ok(end.min(now + WAIT))
}

async fn write(tx: &mut SendStream, outbound: async_channel::Receiver<Vec<u8>>) -> Result<()> {
    while let Ok(packet) = outbound.recv().await {
        if !(1..=LIMIT).contains(&packet.len()) {
            return Err(CLOSED);
        }
        let end = Instant::now() + packet_timeout(packet.len());
        // Quinn takes ownership of the encoded bytes and advances a partially
        // written chunk in place. Never restart a packet after a short write.
        let head = (packet.len() as u32).to_be_bytes();
        let mut chunks = [head.to_vec().into(), packet.into()];
        let mut remaining = &mut chunks[..];
        while !remaining.is_empty() {
            let written = timeout_at(progress_deadline(end)?, tx.write_chunks(remaining))
                .await
                .map_err(|_| CLOSED)?
                .map_err(|_| CLOSED)?;
            remaining = &mut remaining[written.chunks..];
        }
    }
    Ok(())
}

async fn read(rx: &mut RecvStream, local: &mpsc::Sender<Notice>) -> Result<()> {
    loop {
        let mut head = [0; 4];
        // A static desktop may legitimately send no frames. Start the stall
        // timer only once at least one byte of a new header has arrived.
        let n = rx
            .read(&mut head)
            .await
            .map_err(|_| CLOSED)?
            .ok_or(CLOSED)?;
        if n < head.len() {
            timeout(WAIT, rx.read_exact(&mut head[n..]))
                .await
                .map_err(|_| CLOSED)?
                .map_err(|_| CLOSED)?;
        }
        let size = u32::from_be_bytes(head) as usize;
        if !(1..=LIMIT).contains(&size) {
            return Err(CLOSED);
        }
        let mut packet = vec![0; size];
        let end = Instant::now() + packet_timeout(size);
        let mut received = 0;
        while received < size {
            let n = timeout_at(progress_deadline(end)?, rx.read(&mut packet[received..]))
                .await
                .map_err(|_| CLOSED)?
                .map_err(|_| CLOSED)?
                .ok_or(CLOSED)?;
            received += n;
        }
        timeout(WAIT, local.send(Notice::Data(packet)))
            .await
            .map_err(|_| CLOSED)?
            .map_err(|_| CLOSED)?;
    }
}

async fn report(conn: &Connection, local: &mpsc::Sender<Notice>) {
    let mut timer = tokio::time::interval(Duration::from_secs(1));
    loop {
        timer.tick().await;
        let path = conn.stats().path;
        // Measurements may be skipped, ordered desktop messages may not.
        let _ = local.try_send(Notice::Stats {
            rtt_ms: conn.rtt().as_millis().min(u32::MAX as u128) as u32,
            lost_packets: path.lost_packets,
            sent_packets: path.sent_packets,
        });
    }
}

async fn pump(
    mut channel: Channel,
    local: &mpsc::Sender<Notice>,
    outbound: async_channel::Receiver<Vec<u8>>,
) -> Result<()> {
    let path = match channel.conn.remote_address().ip() {
        std::net::IpAddr::V4(ip) if candidates::is_tailnet(ip) => super::MediaPath::Tailnet,
        _ => super::MediaPath::Lan,
    };
    timeout(WAIT, local.send(Notice::Connected(path)))
        .await
        .map_err(|_| CLOSED)?
        .map_err(|_| CLOSED)?;
    // Never cancel a partial read/write to process another packet. Each
    // direction runs independently and exits only when the whole path ends.
    tokio::select! {
        _=channel.conn.closed()=>Err(CLOSED),
        _=local.closed()=>Ok(()),
        _=report(&channel.conn,local)=>Err(CLOSED),
        result=read(&mut channel.rx,local)=>result,
        result=write(&mut channel.tx,outbound)=>result,
    }
}

pub(super) async fn run(
    viewer: bool,
    tailnet: bool,
    local: mpsc::Sender<Notice>,
    remote: oneshot::Receiver<(String, Vec<String>)>,
    outbound: async_channel::Receiver<Vec<u8>>,
) -> std::result::Result<(), String> {
    let result = tokio::select! {
        _=local.closed()=>return Ok(()),
        result=start(viewer,tailnet,&local,remote)=>result,
    };
    let result = match result {
        Ok(channel) => pump(channel, &local, outbound).await,
        Err(reason) => Err(reason),
    };
    if let Err(reason) = result {
        // Never include peer addresses, transport internals or certificates.
        // A closed/saturated receiver still falls back via channel closure.
        let _ = timeout(WAIT, local.send(Notice::Unavailable(reason))).await;
        return Err(reason.to_owned());
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn large_repairs_are_bounded_without_delaying_small_input_packets() {
        assert_eq!(packet_timeout(1024), WAIT);
        assert_eq!(packet_timeout(64 * 1024), WAIT);
        assert_eq!(packet_timeout(250_000), Duration::from_secs(2));
        assert_eq!(packet_timeout(LIMIT), Duration::from_secs(5));
    }

    fn bound() -> (Endpoint, SocketAddrV4) {
        let ep = Endpoint::client(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0).into()).unwrap();
        let std::net::SocketAddr::V4(address) = ep.local_addr().unwrap() else {
            panic!("expected IPv4")
        };
        (ep, address)
    }

    #[tokio::test]
    async fn local_alternatives_start_first_but_a_lone_tailnet_is_not_delayed() {
        let tailnet = "100.66.0.1:51001".parse().unwrap();
        let wired = "192.168.1.1:51002".parse().unwrap();
        let wifi = "192.168.1.2:51003".parse().unwrap();
        let routed = "172.22.32.9:51004".parse().unwrap();
        let paths = [
            Path {
                endpoint: bound().0,
                peers: vec![tailnet],
                on_link_count: 1,
            },
            Path {
                endpoint: bound().0,
                peers: vec![routed],
                on_link_count: 0,
            },
            Path {
                endpoint: bound().0,
                peers: vec![wired, wifi],
                on_link_count: 2,
            },
        ];
        let starts: Vec<_> = race::schedule(&paths)
            .into_iter()
            .map(|(_, peer, delay)| (peer, delay.as_millis()))
            .collect();
        assert_eq!(
            starts,
            [(wired, 0), (wifi, 12), (routed, 24), (tailnet, 84)]
        );
        assert_eq!(race::schedule(&paths[..1])[0].2, Duration::ZERO);
    }

    #[tokio::test]
    async fn full_offer_staggers_all_pairs_and_preserves_the_tailnet_fallback() {
        let private = |count: usize| Path {
            endpoint: bound().0,
            peers: (1..=count)
                .map(|n| SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, n as u8), 51000))
                .collect(),
            on_link_count: count,
        };
        let max: Vec<_> = (0..MAX_ADDRS).map(|_| private(MAX_ADDRS)).collect();
        let plan = race::schedule(&max);
        assert_eq!(plan.len(), 16);
        assert_eq!(plan.last().unwrap().2.as_millis(), 180);
        for (i, (path, addr, delay)) in plan.iter().enumerate() {
            assert!(std::ptr::eq(*path, &max[i % MAX_ADDRS]));
            assert_eq!(usize::from(addr.ip().octets()[3]), 1 + i / MAX_ADDRS);
            assert_eq!(delay.as_millis(), 12 * i as u128);
        }
        let tail = "100.66.0.1:51001".parse().unwrap();
        let mixed = [
            private(3),
            private(3),
            private(3),
            Path {
                endpoint: bound().0,
                peers: vec![tail],
                on_link_count: 1,
            },
        ];
        let plan = race::schedule(&mixed);
        assert_eq!(plan.len(), 10);
        assert_eq!(plan[9].1, tail);
        assert_eq!(plan[9].2.as_millis(), 156);
        assert_eq!((plan[9].2 - plan[8].2).as_millis(), 60);
    }

    #[tokio::test]
    async fn private_only_fallback_is_bounded_and_never_renews_the_offer_deadline() {
        let mut matched = Matched {
            paths: vec![Path {
                endpoint: bound().0,
                peers: vec!["192.168.1.2:51001".parse().unwrap()],
                on_link_count: 1,
            }],
            routed_only: false,
        };
        let now = Instant::now();
        let end = now + NEGOTIATION_LIMIT;
        let elapsed = |m: &Matched| (handshake_deadline(m, now, end) - now).as_millis();
        assert_eq!(elapsed(&matched), 1800);
        assert_eq!(
            handshake_deadline(&matched, now + Duration::from_secs(3), end),
            end
        );
        matched.paths[0].on_link_count = 0;
        matched.routed_only = true;
        assert_eq!(elapsed(&matched), 1350);
        matched.routed_only = false;
        matched.paths.push(Path {
            endpoint: bound().0,
            peers: vec!["100.66.0.1:51001".parse().unwrap()],
            on_link_count: 1,
        });
        assert_eq!(elapsed(&matched), 4000);
        matched.paths.remove(0);
        assert_eq!(elapsed(&matched), 4000);
    }

    // Loopback enters below address validation; the production matcher never
    // grants a loopback exception, including in test builds.
    async fn race_paths(
        host_paths: Vec<Path>,
        viewer_paths: Vec<Path>,
        mismatch: bool,
    ) -> (Result<Channel>, Result<Channel>) {
        let a = Identity::create().unwrap();
        let b = Identity::create().unwrap();
        let host_cert = a.public();
        let viewer_cert = if mismatch {
            Identity::create().unwrap().public()
        } else {
            b.public()
        };
        let (notices, mut rx) = mpsc::channel(1);
        let proposal = Notice::Candidates {
            cert: host_cert.clone(),
            addrs: host_paths
                .iter()
                .map(|p| p.endpoint.local_addr().unwrap().to_string())
                .collect(),
        };
        timeout(Duration::from_secs(2), async {
            tokio::join!(
                connect(Role::Host(&notices, proposal), host_paths, a, &viewer_cert),
                async {
                    assert!(matches!(rx.recv().await, Some(Notice::Candidates { .. })));
                    connect(Role::Viewer, viewer_paths, b, &host_cert).await
                }
            )
        })
        .await
        .unwrap()
    }

    async fn peers(mismatch: bool) -> (Result<Channel>, Result<Channel>) {
        let (host, host_addr) = bound();
        let (viewer, viewer_addr) = bound();
        race_paths(
            vec![Path {
                endpoint: host,
                peers: vec![viewer_addr],
                on_link_count: 1,
            }],
            vec![Path {
                endpoint: viewer,
                peers: vec![host_addr],
                on_link_count: 1,
            }],
            mismatch,
        )
        .await
    }

    #[tokio::test]
    async fn unreachable_first_pair_does_not_block_an_authenticated_alternative() {
        let (host, host_addr) = bound();
        let (viewer, viewer_addr) = bound();
        let (_silent_host, silent_host_addr) = bound();
        let (_silent_viewer, silent_viewer_addr) = bound();
        let (host, viewer) = race_paths(
            vec![Path {
                endpoint: host,
                peers: vec![silent_viewer_addr, viewer_addr],
                on_link_count: 2,
            }],
            vec![Path {
                endpoint: viewer,
                peers: vec![silent_host_addr, host_addr],
                on_link_count: 2,
            }],
            false,
        )
        .await;
        let (host, viewer) = (host.unwrap(), viewer.unwrap());
        assert_eq!(host.conn.remote_address(), viewer_addr.into());
        assert_eq!(viewer.conn.remote_address(), host_addr.into());
    }

    #[tokio::test]
    async fn two_available_lans_select_the_same_stream_on_both_ends() {
        let (a, ha) = bound();
        let (b, hb) = bound();
        let (c, vc) = bound();
        let (d, vd) = bound();
        let (host, viewer) = race_paths(
            vec![
                Path {
                    endpoint: a,
                    peers: vec![vc],
                    on_link_count: 1,
                },
                Path {
                    endpoint: b,
                    peers: vec![vd],
                    on_link_count: 1,
                },
            ],
            vec![
                Path {
                    endpoint: d,
                    peers: vec![hb],
                    on_link_count: 1,
                },
                Path {
                    endpoint: c,
                    peers: vec![ha],
                    on_link_count: 1,
                },
            ],
            false,
        )
        .await;
        let (host, viewer) = (host.unwrap(), viewer.unwrap());
        let selected = (host.conn.remote_address(), viewer.conn.remote_address());
        assert!(selected == (vc.into(), ha.into()) || selected == (vd.into(), hb.into()));
    }

    #[tokio::test]
    async fn host_can_initiate_without_reversing_the_desktop_stream() {
        reverse_only(Duration::ZERO).await;
    }

    #[tokio::test]
    async fn reverse_lan_recovers_when_the_offer_reaches_the_viewer_after_initial_dial() {
        reverse_only(Duration::from_millis(230)).await;
    }

    async fn reverse_only(offer_delay: Duration) {
        let (host, host_addr) = bound();
        let (viewer, viewer_addr) = bound();
        let host_id = Identity::create().unwrap();
        let viewer_id = Identity::create().unwrap();
        let (host_cert, viewer_cert) = (host_id.public(), viewer_id.public());
        let (notices, mut rx) = mpsc::channel(1);
        let proposal = Notice::Candidates {
            cert: host_cert.clone(),
            addrs: vec![host_addr.to_string()],
        };
        let host_paths = vec![Path {
            endpoint: host.clone(),
            peers: vec![viewer_addr],
            on_link_count: 1,
        }];
        let viewer_paths = vec![Path {
            endpoint: viewer,
            peers: vec![host_addr],
            on_link_count: 1,
        }];
        timeout(PRIVATE_HANDSHAKE, async {
            let (a, b) = tokio::join!(
                connect(
                    Role::Host(&notices, proposal),
                    host_paths,
                    host_id,
                    &viewer_cert
                ),
                async {
                    assert!(matches!(rx.recv().await, Some(Notice::Candidates { .. })));
                    // Reject new connections at the host while retaining its advertised socket.
                    host.set_server_config(None);
                    if !offer_delay.is_zero() {
                        // Simulate a delayed WSS offer with the viewer's
                        // advertised UDP port bound but no listener yet.
                        tokio::time::sleep(offer_delay).await;
                    }
                    connect(Role::Viewer, viewer_paths, viewer_id, &host_cert).await
                }
            );
            let (mut host, mut viewer) = (a.unwrap(), b.unwrap());
            assert_eq!(host.conn.side(), quinn::Side::Client);
            assert_eq!(viewer.conn.side(), quinn::Side::Server);
            assert_eq!(host.conn.remote_address(), viewer_addr.into());
            assert_eq!(viewer.conn.remote_address(), host_addr.into());
            let mut byte = [0];
            viewer.tx.write_all(&[1]).await.unwrap();
            host.rx.read_exact(&mut byte).await.unwrap();
            assert_eq!(byte, [1]);
            host.tx.write_all(&[2]).await.unwrap();
            viewer.rx.read_exact(&mut byte).await.unwrap();
            assert_eq!(byte, [2]);
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn different_session_identity_prevents_mutual_handshake() {
        let (host, viewer) = peers(true).await;
        assert!(host.is_err() && viewer.is_err());
    }

    #[tokio::test]
    async fn oversized_packet_is_rejected_before_body_read() {
        let (a, b) = peers(false).await;
        let (mut host, mut viewer) = (a.unwrap(), b.unwrap());
        let (sender, mut events) = mpsc::channel(1);
        host.tx
            .write_all(&(LIMIT as u32 + 1).to_be_bytes())
            .await
            .unwrap();
        let result = timeout(WAIT, read(&mut viewer.rx, &sender)).await.unwrap();
        assert!(result.is_err());
        assert!(events.try_recv().is_err());
    }

    #[tokio::test]
    async fn slow_lan_refresh_survives_one_second_but_a_stalled_packet_does_not() {
        let (a, b) = peers(false).await;
        let (mut host, mut viewer) = (a.unwrap(), b.unwrap());
        let (sender, mut events) = mpsc::channel(2);
        let frame = vec![37; 480_000];
        timeout(Duration::from_secs(5), async {
            let (result, ()) = tokio::join!(read(&mut viewer.rx, &sender), async {
                host.tx
                    .write_all(&(frame.len() as u32).to_be_bytes())
                    .await
                    .unwrap();
                for part in frame.chunks(120_000) {
                    host.tx.write_all(part).await.unwrap();
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
                host.tx.write_all(&[0]).await.unwrap();
            });
            assert_eq!(result, Err(CLOSED));
        })
        .await
        .unwrap();
        assert!(matches!(events.try_recv(), Ok(Notice::Data(bytes)) if bytes == frame));
        assert!(events.try_recv().is_err());
    }

    async fn data(events: &mut mpsc::Receiver<Notice>) -> Vec<u8> {
        loop {
            match events.recv().await.unwrap() {
                Notice::Data(packet) => return packet,
                Notice::Stats { .. } => continue,
                _ => panic!("unexpected event"),
            }
        }
    }

    // Exercise both production QUIC pumps, without OS capture or input.
    // A sentinel drains all prior frames before shutting down the connection.
    #[cfg(all(
        not(debug_assertions),
        any(windows, all(target_os = "macos", feature = "macos-avc"))
    ))]
    pub(in crate::live) fn video_loopback(
        frames: async_channel::Receiver<crate::live::transport::Outbound>,
        decoded: async_channel::Sender<crate::live::transport::Outbound>,
    ) {
        use crate::live::transport::Outbound;
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (a, b) = peers(false).await;
                let (host, viewer) = (a.unwrap(), b.unwrap());
                let stats = host.conn.clone();
                let (h, mut at_host) = mpsc::channel(8);
                let (v, mut at_viewer) = mpsc::channel(8);
                let (forward, frx) = async_channel::bounded(2);
                let (back, brx) = async_channel::bounded(2);
                let mut latencies = Vec::new();
                let start = Instant::now();
                let feed = async {
                    while let Ok(Outbound::Frame(frame)) = frames.recv().await {
                        forward.send(frame).await.unwrap();
                    }
                    forward.send(vec![0]).await.unwrap();
                    std::future::pending::<()>().await;
                };
                let reverse = async {
                    let mut tick = tokio::time::interval(Duration::from_millis(20));
                    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    loop {
                        tick.tick().await;
                        let sent = Instant::now();
                        back.send(vec![1; 32]).await.unwrap();
                        while let Some(message) = at_host.recv().await {
                            if let Notice::Data(bytes) = message {
                                assert_eq!(bytes, [1; 32]);
                                latencies.push(sent.elapsed().as_micros());
                                break;
                            }
                        }
                    }
                };
                let collect = async {
                    while let Some(message) = at_viewer.recv().await {
                        if let Notice::Data(bytes) = message {
                            if bytes == [0] {
                                return;
                            }
                            decoded.send(Outbound::Frame(bytes)).await.unwrap();
                        }
                    }
                    panic!("QUIC loopback ended early");
                };
                tokio::select! {
                    r=pump(host,&h,frx)=>panic!("host ended early {r:?}"),
                    r=pump(viewer,&v,brx)=>panic!("viewer ended early {r:?}"),
                    _=feed=>unreachable!(),
                    _=reverse=>unreachable!(),
                    _=collect=>{},
                    _=tokio::time::sleep(Duration::from_secs(90))=>panic!("loopback timeout"),
                }
                latencies.sort_unstable();
                let n = latencies.len();
                assert!(n > 10);
                println!(
                    "QUIC host UDP {:.3} Mbps, reverse samples={n} p95={}us p99={}us max={}us",
                    stats.stats().udp_tx.bytes as f64 * 8e-6 / start.elapsed().as_secs_f64(),
                    latencies[(n * 95).div_ceil(100) - 1],
                    latencies[(n * 99).div_ceil(100) - 1],
                    latencies[n - 1]
                );
            });
    }

    #[tokio::test]
    async fn private_stream_preserves_order_and_releases_on_cancel() {
        let (a, b) = peers(false).await;
        let (host, viewer) = (a.unwrap(), b.unwrap());
        let (sender, mut recv) = mpsc::channel(5);
        let (sender2, mut recv2) = mpsc::channel(5);
        let (to_viewer, host_rx) = async_channel::bounded(2);
        let (to_host, viewer_rx) = async_channel::bounded(2);
        let first = tokio::spawn(async move { pump(host, &sender, host_rx).await });
        let second = tokio::spawn(async move { pump(viewer, &sender2, viewer_rx).await });
        timeout(Duration::from_secs(5), async {
            assert!(matches!(recv.recv().await, Some(Notice::Connected(crate::live::MediaPath::Lan))));
            assert!(matches!(recv2.recv().await, Some(Notice::Connected(crate::live::MediaPath::Lan))));
            assert!(matches!(recv.recv().await, Some(Notice::Stats { sent_packets, lost_packets, .. }) if sent_packets > 0 && lost_packets <= sent_packets));
            to_viewer.send(vec![14; LIMIT]).await.unwrap();
            to_host.send(vec![1]).await.unwrap();
            to_host.send(vec![2]).await.unwrap();
            assert_eq!(data(&mut recv).await, [1]);
            assert_eq!(data(&mut recv).await, [2]);
            assert_eq!(data(&mut recv2).await, vec![14; LIMIT]);
            drop(to_host);
            second.await.unwrap().unwrap();
            assert!(first.await.unwrap().is_err());
            assert!(to_viewer.is_closed());
        })
        .await
        .unwrap();
    }
}
