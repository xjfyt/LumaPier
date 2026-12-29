use super::*;
use futures_util::{StreamExt, future::Either, stream::FuturesUnordered};

fn handshake_error(error: quinn::ConnectionError) -> &'static str {
    match error {
        quinn::ConnectionError::TimedOut => TIMEOUT,
        _ => UNAVAILABLE,
    }
}

// Each side validates the exact session leaf after standard mutual TLS. There
// is no 0-RTT, and no desktop data is sent until the host selects one stream.
async fn authenticate(
    conn: Connection,
    addr: SocketAddrV4,
    cert: &CertificateDer<'static>,
    viewer: bool,
) -> Result<Channel> {
    let chain = conn
        .peer_identity()
        .ok_or(UNAVAILABLE)?
        .downcast::<Vec<CertificateDer<'static>>>()
        .map_err(|_| UNAVAILABLE)?;
    if chain.as_slice() != std::slice::from_ref(cert) || conn.remote_address() != addr.into() {
        return Err(UNAVAILABLE);
    }
    let (mut tx, mut rx) = if viewer {
        conn.open_bi().await
    } else {
        conn.accept_bi().await
    }
    .map_err(handshake_error)?;
    if viewer {
        tx.write_all(ALPN).await.map_err(|_| UNAVAILABLE)?;
    }
    let mut hello = [0; ALPN.len()];
    rx.read_exact(&mut hello).await.map_err(|_| UNAVAILABLE)?;
    if hello != ALPN {
        return Err(UNAVAILABLE);
    }
    Ok(Channel { conn, tx, rx })
}

const STAGGER: Duration = Duration::from_millis(12);
const LAN_HEAD_START: Duration = Duration::from_millis(60);

// Round-robin adapters within each group. A routed peer on the first
// adapter must not get a head start over a neighbor on another adapter.
pub(super) fn schedule(paths: &[Path]) -> Vec<(&Path, SocketAddrV4, Duration)> {
    #[derive(PartialEq)]
    enum Group {
        OnLink,
        Routed,
        Tailnet,
    }
    let mut plan = Vec::new();
    let mut delay = Duration::ZERO;
    for group in [Group::OnLink, Group::Routed, Group::Tailnet] {
        if group == Group::Tailnet && !plan.is_empty() {
            // The previous insertion already added one stagger. Keep the
            // full private-network head start even with faster local races.
            delay += LAN_HEAD_START - STAGGER;
        }
        for index in 0..MAX_ADDRS {
            for path in paths {
                let (on_link, routed) = path.peers.split_at(path.on_link_count);
                let peers = if group == Group::Routed {
                    routed
                } else {
                    on_link
                };
                if let Some(&addr) = peers.get(index)
                    && candidates::is_tailnet(*addr.ip()) == (group == Group::Tailnet)
                {
                    plan.push((path, addr, delay));
                    delay += STAGGER;
                }
            }
        }
    }
    plan
}

// A reverse handshake can unblock an asymmetric LAN. Give overlay peers
// more time for their signalling round trip and listener installation.
fn start_after(viewer: bool, tailnet: bool, delay: Duration) -> Duration {
    match (viewer, tailnet) {
        (true, _) => delay,
        (false, false) => delay + Duration::from_millis(100),
        (false, true) => delay + Duration::from_millis(200),
    }
}

pub(super) async fn connect(
    paths: &[Path],
    config: quinn::ClientConfig,
    cert: &CertificateDer<'static>,
    viewer: bool,
) -> Result<Channel> {
    let attempts = FuturesUnordered::new();
    for path in paths {
        attempts.push(Either::Left(accept_path(path, cert, viewer)));
    }
    for (path, addr, delay) in schedule(paths) {
        let mut config = config.clone();
        let tailnet = candidates::is_tailnet(*addr.ip());
        if tailnet {
            config.transport_config(settings(viewer, true));
        }
        let delay = start_after(viewer, tailnet, delay);
        attempts.push(Either::Right(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            let conn = path
                .endpoint
                .connect_with(config, addr.into(), DNS)
                .map_err(|_| UNAVAILABLE)?
                .await
                .map_err(handshake_error)?;
            authenticate(conn, addr, cert, viewer).await
        }));
    }
    // Only the host chooses, across all adapters and both directions.
    // The viewer waits for this acknowledgement inside authenticate().
    let mut selected = first_verified(attempts).await?;
    for path in paths {
        path.endpoint.set_server_config(None);
    }
    if !viewer {
        selected.tx.write_all(ALPN).await.map_err(|_| UNAVAILABLE)?;
    }
    Ok(selected)
}

async fn first_verified<F: Future<Output = Result<Channel>>>(
    mut attempts: FuturesUnordered<F>,
) -> Result<Channel> {
    let mut failure = UNAVAILABLE;
    while let Some(result) = attempts.next().await {
        match result {
            Ok(channel) => return Ok(channel),
            Err(reason) => failure = reason,
        }
    }
    Err(failure)
}

async fn accept_path(path: &Path, cert: &CertificateDer<'static>, viewer: bool) -> Result<Channel> {
    let mut allowed = path.peers.clone();
    let mut pending = FuturesUnordered::new();
    let mut failure = UNAVAILABLE;
    while !allowed.is_empty() || !pending.is_empty() {
        tokio::select! {
            incoming = path.endpoint.accept(), if !allowed.is_empty() => {
                let incoming = incoming.ok_or(UNAVAILABLE)?;
                let Some(index) = allowed.iter().position(|addr| incoming.remote_address() == (*addr).into()) else {
                    incoming.ignore();
                    continue;
                };
                let addr = allowed.swap_remove(index);
                pending.push(async move {
                    let conn = incoming.await.map_err(handshake_error)?;
                    authenticate(conn, addr, cert, viewer).await
                });
            }
            Some(result) = pending.next(), if !pending.is_empty() => {
                match result {
                    Ok(channel) => return Ok(channel),
                    Err(reason) => failure = reason,
                }
            }
        }
    }
    Err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_lan_starts_earlier_but_tailnet_keeps_its_listener_grace() {
        let delay = Duration::from_millis(24);
        assert_eq!(start_after(true, false, delay), delay);
        assert_eq!(start_after(true, true, delay), delay);
        assert_eq!(start_after(false, false, delay).as_millis(), 124);
        assert_eq!(start_after(false, true, delay).as_millis(), 224);
    }
}
