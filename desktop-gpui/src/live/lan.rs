//! One authorized desktop session, one mutually authenticated QUIC stream.
//! The account socket exchanges fresh public certificates and private-subnet
//! candidates. The LAN connection never carries account credentials.
use base64::{Engine, engine::general_purpose::STANDARD};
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
    time::timeout,
};

const DNS: &str = "desktop.lumapier.invalid";
const ALPN: &[u8] = b"lumapier-desktop/1";
const LIMIT: usize = 1024 * 1024 + 36;
const MAX_ADDRS: usize = 4;
const WAIT: Duration = Duration::from_secs(1);
const UNAVAILABLE: &str = "局域网直连不可用";
const CLOSED: &str = "局域网连接已断开";
type Result<T> = std::result::Result<T, &'static str>;

pub(super) enum Notice {
    Candidates {
        cert: String,
        addrs: Vec<String>,
    },
    Connected,
    // Local queue progress, never sent over the wire.
    InputQueued,
    Data(Vec<u8>),
    Stats {
        rtt_ms: u32,
        lost_packets: u64,
        sent_packets: u64,
    },
}

struct Interface {
    ip: Ipv4Addr,
    mask: u32,
}

impl Interface {
    fn on_link(&self, ip: Ipv4Addr) -> bool {
        if !self.ip.is_private()
            || !ip.is_private()
            || ip == self.ip
            || self.mask.leading_ones() < 8
            || self.mask.trailing_zeros() != 32 - self.mask.leading_ones()
        {
            return false;
        }
        let network = self.mask & self.ip.to_bits();
        let remote = ip.to_bits();
        remote & self.mask == network && remote != network && remote != (network | !self.mask)
    }
}

struct Candidate {
    endpoint: Endpoint,
    iface: Interface,
    addr: SocketAddrV4,
}

fn candidates() -> Result<Vec<Candidate>> {
    let mut out = Vec::new();
    for interface in if_addrs::get_if_addrs().map_err(|_| UNAVAILABLE)? {
        let if_addrs::IfAddr::V4(entry) = interface.addr else {
            continue;
        };
        let ip = entry.ip;
        if !ip.is_private()
            || entry.prefixlen < 8
            || entry.prefixlen > 30
            || out.iter().any(|c: &Candidate| c.iface.ip == ip)
        {
            continue;
        }
        let addr = SocketAddrV4::new(ip, 0);
        let Ok(endpoint) = Endpoint::client(addr.into()) else {
            continue;
        };
        let Ok(std::net::SocketAddr::V4(addr)) = endpoint.local_addr() else {
            continue;
        };
        if addr.port() <= 1023 {
            continue;
        }
        out.push(Candidate {
            endpoint,
            iface: Interface {
                ip,
                // On Windows a host route can precede the subnet in the
                // adapter prefix list. Use the address's on-link prefix.
                mask: u32::MAX << (32 - entry.prefixlen),
            },
            addr,
        });
        if out.len() == MAX_ADDRS {
            break;
        }
    }
    if out.is_empty() {
        return Err(UNAVAILABLE);
    }
    Ok(out)
}

// Match only exact peer-advertised endpoints. Neither side probes a subnet,
// resolves a name or connects to an arbitrary server-selected destination.
fn matched(local: Vec<Candidate>, addrs: &[String]) -> Result<(Endpoint, SocketAddrV4)> {
    if !(1..=MAX_ADDRS).contains(&addrs.len()) {
        return Err(UNAVAILABLE);
    }
    let mut matches = Vec::new();
    for raw in addrs {
        let addr = raw.parse::<SocketAddrV4>().map_err(|_| UNAVAILABLE)?;
        if !addr.ip().is_private() || addr.port() <= 1023 {
            return Err(UNAVAILABLE);
        }
        if local.iter().any(|c| c.iface.ip == *addr.ip()) {
            continue;
        }
        for c in &local {
            if c.iface.on_link(*addr.ip()) {
                // Symmetric tie-breaker when two machines share multiple LANs.
                let key = (c.addr.min(addr), c.addr.max(addr));
                matches.push((key, c.endpoint.clone(), addr));
            }
        }
    }
    matches
        .into_iter()
        .min_by_key(|v| v.0)
        .map(|(_, e, a)| (e, a))
        .ok_or(UNAVAILABLE)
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

async fn connect(
    viewer: bool,
    endpoint: Endpoint,
    addr: SocketAddrV4,
    id: Identity,
    peer: &str,
) -> Result<Channel> {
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
    let conn = if viewer {
        let mut tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|_| UNAVAILABLE)?
            .with_root_certificates(store)
            .with_client_auth_cert(vec![id.cert], id.key.into())
            .map_err(|_| UNAVAILABLE)?;
        tls.alpn_protocols = vec![ALPN.to_vec()];
        let crypto = QuicClientConfig::try_from(tls).map_err(|_| UNAVAILABLE)?;
        let mut config = quinn::ClientConfig::new(Arc::new(crypto));
        config.transport_config(Arc::new(transport));
        endpoint
            .connect_with(config, addr.into(), DNS)
            .map_err(|_| UNAVAILABLE)?
            .await
            .map_err(|_| UNAVAILABLE)?
    } else {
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
        let mut config = quinn::ServerConfig::with_crypto(Arc::new(crypto));
        config
            .transport_config(Arc::new(transport))
            .migration(false)
            .max_incoming(2);
        endpoint.set_server_config(Some(config));
        let incoming = loop {
            let incoming = endpoint.accept().await.ok_or(UNAVAILABLE)?;
            if incoming.remote_address() == addr.into() {
                break incoming;
            }
            incoming.ignore();
        };
        let connection = incoming.await.map_err(|_| UNAVAILABLE)?;
        endpoint.set_server_config(None);
        connection
    };
    // Require the exact session leaf in addition to standard TLS validation.
    let chain = conn
        .peer_identity()
        .ok_or(UNAVAILABLE)?
        .downcast::<Vec<CertificateDer<'static>>>()
        .map_err(|_| UNAVAILABLE)?;
    if chain.as_slice() != [cert] || conn.remote_address() != addr.into() {
        return Err(UNAVAILABLE);
    }
    // Confirm the peer has also completed its certificate check. Opening a
    // bidirectional stream alone does not put a packet on the wire.
    let (mut tx, mut rx) = if viewer {
        conn.open_bi().await
    } else {
        conn.accept_bi().await
    }
    .map_err(|_| UNAVAILABLE)?;
    tx.write_all(ALPN).await.map_err(|_| UNAVAILABLE)?;
    let mut hello = [0; ALPN.len()];
    rx.read_exact(&mut hello).await.map_err(|_| UNAVAILABLE)?;
    if hello != ALPN {
        return Err(UNAVAILABLE);
    }
    Ok(Channel { conn, tx, rx })
}

async fn start(
    viewer: bool,
    local: &mpsc::Sender<Notice>,
    remote: oneshot::Receiver<(String, Vec<String>)>,
) -> Result<Channel> {
    let candidates = candidates()?;
    let identity = Identity::create()?;
    let cert = identity.public();
    let addrs = candidates.iter().map(|c| c.addr.to_string()).collect();
    let proposal = Notice::Candidates { cert, addrs };
    // Wait for the viewer's offer before advertising the host. Otherwise a
    // fast viewer can send a QUIC Initial before the host knows its peer.
    let (endpoint, addr, peer) = if viewer {
        local.send(proposal).await.map_err(|_| CLOSED)?;
        let (peer, addrs) = remote.await.map_err(|_| UNAVAILABLE)?;
        let (endpoint, addr) = matched(candidates, &addrs)?;
        (endpoint, addr, peer)
    } else {
        let (peer, addrs) = remote.await.map_err(|_| UNAVAILABLE)?;
        let (endpoint, addr) = matched(candidates, &addrs)?;
        local.send(proposal).await.map_err(|_| CLOSED)?;
        (endpoint, addr, peer)
    };
    connect(viewer, endpoint, addr, identity, &peer).await
}

async fn write(tx: &mut SendStream, outbound: async_channel::Receiver<Vec<u8>>) -> Result<()> {
    while let Ok(packet) = outbound.recv().await {
        if !(1..=LIMIT).contains(&packet.len()) {
            return Err(CLOSED);
        }
        timeout(WAIT, async {
            tx.write_all(&(packet.len() as u32).to_be_bytes()).await?;
            tx.write_all(&packet).await
        })
        .await
        .map_err(|_| CLOSED)?
        .map_err(|_| CLOSED)?;
    }
    Ok(())
}

async fn read(rx: &mut RecvStream, local: &mpsc::Sender<Notice>) -> Result<()> {
    loop {
        let mut head = [0; 4];
        rx.read_exact(&mut head).await.map_err(|_| CLOSED)?;
        let size = u32::from_be_bytes(head) as usize;
        if !(1..=LIMIT).contains(&size) {
            return Err(CLOSED);
        }
        let mut packet = vec![0; size];
        timeout(WAIT, rx.read_exact(&mut packet))
            .await
            .map_err(|_| CLOSED)?
            .map_err(|_| CLOSED)?;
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
    timeout(WAIT, local.send(Notice::Connected))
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
    local: mpsc::Sender<Notice>,
    remote: oneshot::Receiver<(String, Vec<String>)>,
    outbound: async_channel::Receiver<Vec<u8>>,
) -> std::result::Result<(), String> {
    let channel = tokio::select! {
        _=local.closed()=>return Ok(()),
        attempt=timeout(Duration::from_secs(4),start(viewer,&local,remote))=>attempt.map_err(|_|UNAVAILABLE)??,
    };
    Ok(pump(channel, &local, outbound).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bound() -> (Endpoint, SocketAddrV4) {
        let ep = Endpoint::client(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0).into()).unwrap();
        let std::net::SocketAddr::V4(address) = ep.local_addr().unwrap() else {
            panic!("expected IPv4")
        };
        (ep, address)
    }

    #[tokio::test]
    async fn only_private_nonlocal_unicast_candidates_on_the_same_network() {
        let candidate = || Candidate {
            endpoint: bound().0,
            iface: Interface {
                ip: Ipv4Addr::new(192, 168, 41, 7),
                mask: 0xffffff00,
            },
            addr: "192.168.41.7:21100".parse().unwrap(),
        };
        for addr in [
            "localhost:30000",
            "127.0.0.1:30000",
            "192.168.41.0:21300",
            "192.168.41.255:31300",
            "192.168.42.1:40577",
            "192.168.41.7:35001",
            "192.168.41.5:22",
            "203.0.113.1:21133",
            "[::1]:43000",
        ] {
            assert!(matched(vec![candidate()], &[addr.into()]).is_err());
        }
        assert!(matched(vec![candidate()], &vec!["192.168.41.3:50125".into(); 5]).is_err());
        assert!(matched(vec![candidate()], &["192.168.41.3:50125".into()]).is_ok());
    }

    // Loopback enters below address validation; the production matcher never
    // grants a loopback exception, including in test builds.
    async fn peers(mismatch: bool) -> (Result<Channel>, Result<Channel>) {
        let (host, host_addr) = bound();
        let (viewer, viewer_addr) = bound();
        let a = Identity::create().unwrap();
        let b = Identity::create().unwrap();
        let host_cert = a.public();
        let viewer_cert = if mismatch {
            Identity::create().unwrap().public()
        } else {
            b.public()
        };
        timeout(Duration::from_secs(4), async {
            tokio::join!(
                connect(false, host, viewer_addr, a, &viewer_cert),
                connect(true, viewer, host_addr, b, &host_cert)
            )
        })
        .await
        .unwrap()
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

    async fn data(events: &mut mpsc::Receiver<Notice>) -> Vec<u8> {
        loop {
            match events.recv().await.unwrap() {
                Notice::Data(packet) => return packet,
                Notice::Stats { .. } => continue,
                _ => panic!("unexpected event"),
            }
        }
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
            assert!(matches!(recv.recv().await, Some(Notice::Connected)));
            assert!(matches!(recv2.recv().await, Some(Notice::Connected)));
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
