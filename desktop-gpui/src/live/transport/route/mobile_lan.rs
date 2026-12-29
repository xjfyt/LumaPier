//! The phone dials a short-lived private listener after the account socket
//! delivers its pinned certificate and a fresh, single-use challenge. The
//! listener and stream are both owned by Direct and die with the WSS grant.
use super::{Direct, MediaPath, Notice, Peer, lan};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, stream::FuturesUnordered};
use rustls::{ServerConfig, crypto::aws_lc_rs, pki_types::PrivatePkcs8KeyDer};
use std::{net::Ipv4Addr, sync::Arc, time::Duration};
use subtle::ConstantTimeEq;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
    time::timeout,
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

#[cfg(test)]
mod dart_loopback;

const DNS: &str = "mobile.lumapier.invalid";
const NEGOTIATE: Duration = Duration::from_secs(4);
const IDLE: Duration = Duration::from_secs(5);
const FRAME: usize = 1024 * 1024 + 36;
const INPUT: usize = 1024;
type Result<T> = std::result::Result<T, &'static str>;

pub(super) fn start(viewer: bool) -> Direct {
    let (notices, events) = mpsc::channel(16);
    let (connected, confirmed) = oneshot::channel();
    let (send, outbound) = Direct::queue(viewer, false);
    let mut secret = [0; 32];
    let generated = aws_lc_rs::default_provider()
        .secure_random
        .fill(&mut secret);
    let peer = generated.is_ok().then(|| Peer::Mobile {
        nonce: Some(STANDARD.encode(secret)),
        connected,
    });
    let task = tokio::spawn(async move {
        let session = async {
            generated.map_err(|_| lan::UNAVAILABLE)?;
            let stream = timeout(NEGOTIATE, negotiate(&notices, secret, confirmed))
                .await
                .map_err(|_| lan::TIMEOUT)??;
            transfer(stream, viewer, &notices, outbound).await
        };
        if let Err(reason) = session.await {
            let _ = notices.send(Notice::Unavailable(reason)).await;
        }
    });
    Direct {
        task,
        peer,
        events,
        send,
        pending_input: None,
        active: false,
        previous: (0, 0),
    }
}

#[derive(Clone, Copy)]
struct Subnet {
    ip: Ipv4Addr,
    mask: u32,
}

impl Subnet {
    fn new(ip: Ipv4Addr, prefix: u8) -> Option<Self> {
        if !ip.is_private() || !(8..=30).contains(&prefix) {
            return None;
        }
        // Dart can obtain the local address but not the adapter mask. Both
        // sides restrict candidates to a /24, or a smaller physical subnet.
        let mask = u32::MAX << (32 - prefix.max(24));
        let host = ip.to_bits() & !mask;
        (host != 0 && host != !mask).then_some(Self { ip, mask })
    }

    fn permits(self, peer: Ipv4Addr) -> bool {
        let host = peer.to_bits() & !self.mask;
        peer.is_private()
            && peer != self.ip
            && (peer.to_bits() ^ self.ip.to_bits()) & self.mask == 0
            && host != 0
            && host != !self.mask
    }
}

fn adapters() -> Result<Vec<Subnet>> {
    let mut entries = if_addrs::get_if_addrs().map_err(|_| lan::NO_ADAPTER)?;
    entries.sort_by_key(|i| {
        let name = i.name.to_ascii_lowercase();
        !["wi-fi", "wifi", "eth", "en", "wl", "以太网", "无线"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
    });
    let mut candidates = Vec::<Subnet>::new();
    for entry in entries {
        if let if_addrs::IfAddr::V4(addr) = entry.addr
            && let Some(net) = Subnet::new(addr.ip, addr.prefixlen)
            && !candidates.iter().any(|other| other.ip == net.ip)
        {
            candidates.push(net);
        }
    }
    Ok(candidates)
}

fn identity() -> Result<(TlsAcceptor, String)> {
    let pair =
        rcgen::generate_simple_self_signed(vec![DNS.into()]).map_err(|_| lan::UNAVAILABLE)?;
    let pin = STANDARD.encode(pair.cert.der());
    let key = PrivatePkcs8KeyDer::from(pair.signing_key.serialize_der());
    let mut config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| lan::UNAVAILABLE)?
        .with_no_client_auth()
        .with_single_cert(vec![pair.cert.into()], key.into())
        .map_err(|_| lan::UNAVAILABLE)?;
    config.send_tls13_tickets = 0;
    Ok((TlsAcceptor::from(Arc::new(config)), pin))
}

async fn negotiate(
    notices: &mpsc::Sender<Notice>,
    secret: [u8; 32],
    confirmed: oneshot::Receiver<()>,
) -> Result<TlsStream<TcpStream>> {
    let interfaces = tokio::task::spawn_blocking(adapters)
        .await
        .map_err(|_| lan::NO_ADAPTER)??;
    let (acceptor, cert) = identity()?;
    let mut listeners = FuturesUnordered::new();
    let mut addrs = Vec::new();
    for net in &interfaces {
        let Ok(listener) = TcpListener::bind((net.ip, 0)).await else {
            continue;
        };
        let Ok(addr) = listener.local_addr() else {
            continue;
        };
        if addr.port() < 1024 {
            continue;
        }
        addrs.push(addr.to_string());
        listeners.push(async move { (net, listener.accept().await) });
        if addrs.len() == 4 {
            break;
        }
    }
    if listeners.is_empty() {
        return Err(lan::NO_ADAPTER);
    }
    notices
        .send(Notice::Candidates { cert, addrs })
        .await
        .map_err(|_| lan::CLOSED)?;
    while let Some((net, result)) = listeners.next().await {
        if let Ok((socket, std::net::SocketAddr::V4(peer))) = result
            && net.permits(*peer.ip())
            && !interfaces.iter().any(|i| i.ip == *peer.ip())
        {
            drop(listeners);
            return authenticate(socket, acceptor, secret, confirmed).await;
        }
    }
    Err(lan::NO_MATCH)
}

async fn authenticate(
    socket: TcpStream,
    acceptor: TlsAcceptor,
    secret: [u8; 32],
    confirmed: oneshot::Receiver<()>,
) -> Result<TlsStream<TcpStream>> {
    socket.set_nodelay(true).map_err(|_| lan::CLOSED)?;
    let mut tls = acceptor
        .accept(socket)
        .await
        .map_err(|_| lan::UNAVAILABLE)?;
    let mut proof = [0; 32];
    tls.read_exact(&mut proof)
        .await
        .map_err(|_| lan::UNAVAILABLE)?;
    if !bool::from(proof.ct_eq(&secret)) {
        return Err(lan::UNAVAILABLE);
    }
    tls.write_u8(1).await.map_err(|_| lan::CLOSED)?;
    tls.flush().await.map_err(|_| lan::CLOSED)?;
    // The WSS acknowledgement fences earlier relayed frames and input.
    confirmed.await.map_err(|_| lan::CLOSED)?;
    Ok(tls)
}

async fn transfer(
    stream: TlsStream<TcpStream>,
    viewer: bool,
    notices: &mpsc::Sender<Notice>,
    outbound: async_channel::Receiver<Vec<u8>>,
) -> Result<()> {
    let (mut rx, mut tx) = tokio::io::split(stream);
    notices
        .send(Notice::Connected(MediaPath::Lan))
        .await
        .map_err(|_| lan::CLOSED)?;
    let read = async {
        loop {
            let packet = timeout(IDLE, async {
                let size = rx.read_u32().await.map_err(|_| lan::CLOSED)? as usize;
                if size > if viewer { FRAME } else { INPUT } {
                    return Err(lan::CLOSED);
                }
                let mut packet = vec![0; size];
                rx.read_exact(&mut packet).await.map_err(|_| lan::CLOSED)?;
                Ok(packet)
            })
            .await
            .map_err(|_| lan::CLOSED)??;
            if !packet.is_empty() {
                notices
                    .send(Notice::Data(packet))
                    .await
                    .map_err(|_| lan::CLOSED)?;
            }
        }
    };
    let write = async {
        loop {
            let packet = match timeout(Duration::from_secs(1), outbound.recv()).await {
                Ok(Ok(data)) if data.len() <= if viewer { INPUT } else { FRAME } => data,
                Err(_) => Vec::new(), // Zero length is an idle heartbeat in either direction.
                _ => return Err(lan::CLOSED),
            };
            timeout(IDLE, async {
                tx.write_u32(packet.len() as u32).await?;
                tx.write_all(&packet).await?;
                tx.flush().await
            })
            .await
            .map_err(|_| lan::CLOSED)?
            .map_err(|_| lan::CLOSED)?;
        }
    };
    tokio::select! {
        result = read => result,
        result = write => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{ClientConfig, RootCertStore, pki_types::CertificateDer};
    use tokio_rustls::TlsConnector;

    #[test]
    fn mobile_candidates_are_limited_to_private_on_link_unicast() {
        let ip = |bytes: [u8; 4]| Ipv4Addr::from(bytes);
        for addr in [
            [127, 0, 0, 1],
            [203, 0, 113, 10],
            [100, 64, 1, 2],
            [192, 168, 1, 255],
        ] {
            assert!(Subnet::new(ip(addr), 24).is_none());
        }
        let net = Subnet::new(ip([10, 1, 2, 10]), 16).unwrap();
        assert!(net.permits(ip([10, 1, 2, 11])));
        for addr in [
            [10, 1, 2, 10],
            [10, 1, 2, 255],
            [10, 1, 3, 11],
            [203, 0, 113, 1],
        ] {
            assert!(!net.permits(ip(addr)));
        }
        let net = Subnet::new(ip([172, 16, 1, 17]), 28).unwrap();
        assert!(!net.permits(ip([172, 16, 1, 32])));
    }

    #[tokio::test]
    async fn mobile_tls_loopback_needs_both_proof_and_wss_then_transfers_in_both_roles() {
        timeout(Duration::from_secs(10), async {
            for (viewer, valid) in [(false, false), (false, true), (true, true)] {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
                let address = listener.local_addr().unwrap();
                let (tls, cert) = identity().unwrap();
                let mut roots = RootCertStore::empty();
                let pin = CertificateDer::from(STANDARD.decode(cert).unwrap());
                roots.add(pin.clone()).unwrap();
                let client =
                    ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
                        .with_protocol_versions(&[&rustls::version::TLS13])
                        .unwrap()
                        .with_root_certificates(roots)
                        .with_no_client_auth();
                let (confirm, confirmed) = oneshot::channel();
                let (notices, mut events) = mpsc::channel(4);
                let (send, outbound) = Direct::queue(viewer, false);
                let mut nonce = [0; 32];
                aws_lc_rs::default_provider()
                    .secure_random
                    .fill(&mut nonce)
                    .unwrap();
                let server = tokio::spawn(async move {
                    let (socket, _) = listener.accept().await.unwrap();
                    drop(listener);
                    let stream = authenticate(socket, tls, nonce, confirmed).await?;
                    transfer(stream, viewer, &notices, outbound).await
                });
                let mut phone = TlsConnector::from(Arc::new(client))
                    .connect(
                        DNS.try_into().unwrap(),
                        TcpStream::connect(address).await.unwrap(),
                    )
                    .await
                    .unwrap();
                assert!(phone.get_ref().1.peer_certificates().unwrap()[0] == pin);
                if !valid {
                    nonce[0] ^= 1;
                }
                phone.write_all(&nonce).await.unwrap();
                phone.flush().await.unwrap();
                if !valid {
                    assert_eq!(server.await.unwrap(), Err(lan::UNAVAILABLE));
                    assert!(events.recv().await.is_none());
                    continue;
                }
                assert_eq!(phone.read_u8().await.unwrap(), 1);
                assert!(events.is_empty());
                confirm.send(()).unwrap();
                assert!(matches!(
                    events.recv().await,
                    Some(Notice::Connected(MediaPath::Lan))
                ));
                let sid = uuid::Uuid::new_v4().to_string();
                let input =
                    serde_json::json!({"type":"input","sid":sid,"event":{"kind":"release"}})
                        .to_string()
                        .into_bytes();
                let mut frame = sid.as_bytes().to_vec();
                image::codecs::jpeg::JpegEncoder::new(&mut frame)
                    .encode_image(&image::RgbImage::new(16, 16))
                    .unwrap();
                let (to_phone, to_pc) = if viewer {
                    (input, frame)
                } else {
                    (frame, input)
                };
                send.send(to_phone.clone()).await.unwrap();
                let mut data = vec![0; phone.read_u32().await.unwrap() as usize];
                phone.read_exact(&mut data).await.unwrap();
                assert_eq!(data, to_phone);
                phone.write_u32(0).await.unwrap();
                phone.write_u32(to_pc.len() as u32).await.unwrap();
                phone.write_all(&to_pc).await.unwrap();
                phone.flush().await.unwrap();
                assert!(matches!(events.recv().await, Some(Notice::Data(data)) if data == to_pc));
                phone.write_u32(u32::MAX).await.unwrap();
                phone.flush().await.unwrap();
                assert_eq!(server.await.unwrap(), Err(lan::CLOSED));
            }
        })
        .await
        .unwrap();
    }
}
