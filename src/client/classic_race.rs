use hbb_common::{
    anyhow::anyhow,
    futures::future::{select_ok, BoxFuture},
    tokio::time::{sleep, timeout_at, Instant},
    ResultType,
};
use std::{future::Future, io, net::SocketAddr, time::Duration};

const DIRECT_GRACE: Duration = Duration::from_millis(150);
const LISTENER_RETRY: Duration = Duration::from_millis(50);

/// Give an already running classic direct attempt a short head start over a
/// ready relay. Keep that relay alive and never restart the deadline.
pub(super) async fn prefer_direct<'a, T: 'a>(
    attempts: Vec<BoxFuture<'a, ResultType<T>>>,
    direct: impl Fn(&T) -> bool,
) -> ResultType<T> {
    if attempts.is_empty() {
        return Err(anyhow!("No transport available"));
    }
    let (first, mut pending) = select_ok(attempts).await?;
    if direct(&first) {
        return Ok(first);
    }
    let deadline = Instant::now() + DIRECT_GRACE;
    while !pending.is_empty() {
        match timeout_at(deadline, select_ok(pending)).await {
            Ok(Ok((candidate, remaining))) => {
                if direct(&candidate) {
                    return Ok(candidate);
                }
                pending = remaining;
            }
            _ => break,
        }
    }
    Ok(first)
}

/// Only a negotiated intranet listener accepts an arbitrary source port.
/// Internet hole punching needs the original rendezvous bind address.
pub(super) async fn dial_tcp<T, F: Future<Output = ResultType<T>>>(
    intranet: bool,
    local: SocketAddr,
    budget_ms: u64,
    mut dial: impl FnMut(Option<SocketAddr>, u64) -> F,
) -> ResultType<T> {
    if !intranet {
        return dial(Some(local), budget_ms).await;
    }
    // The default route to the rendezvous server can use a VPN or a
    // different NIC. Let the OS pick the source for this specific LAN peer.
    let deadline = Instant::now() + Duration::from_millis(budget_ms);
    let result = dial(None, budget_ms).await;
    // The peer announces LocalAddr just before binding its one-shot listener.
    // Retry a refusal once, without extending the original relay deadline.
    if let Err(error) = &result {
        if error.downcast_ref::<io::Error>().map(io::Error::kind)
            == Some(io::ErrorKind::ConnectionRefused)
            && deadline.saturating_duration_since(Instant::now()) > LISTENER_RETRY
        {
            sleep(LISTENER_RETRY).await;
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u64;
            if remaining > 0 {
                return dial(None, remaining).await;
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use hbb_common::{futures::FutureExt, tokio};

    fn after(ms: u64, outcome: ResultType<bool>) -> BoxFuture<'static, ResultType<bool>> {
        async move {
            sleep(Duration::from_millis(ms)).await;
            outcome
        }
        .boxed()
    }

    #[tokio::test(start_paused = true)]
    async fn direct_can_overtake_relay() {
        let start = Instant::now();
        let attempts = vec![after(5, Ok(false)), after(85, Ok(true))];
        assert!(prefer_direct(attempts, |d| *d).await.unwrap());
        assert_eq!(start.elapsed(), Duration::from_millis(85));
    }

    #[tokio::test(start_paused = true)]
    async fn extra_relay_does_not_extend_grace() {
        let start = Instant::now();
        let attempts = vec![
            after(5, Ok(false)),
            after(100, Ok(false)),
            after(500, Ok(true)),
        ];
        assert!(!prefer_direct(attempts, |d| *d).await.unwrap());
        assert_eq!(start.elapsed(), Duration::from_millis(5) + DIRECT_GRACE);
    }

    #[tokio::test(start_paused = true)]
    async fn do_not_wait_for_absent_or_failed_candidates() {
        let start = Instant::now();
        assert!(!prefer_direct(vec![after(5, Ok(false))], |d| *d)
            .await
            .unwrap());
        let attempts = vec![after(5, Ok(false)), after(10, Err(anyhow!("offline")))];
        assert!(!prefer_direct(attempts, |d| *d).await.unwrap());
        assert_eq!(start.elapsed(), Duration::from_millis(15));
        let attempts = vec![after(5, Err(anyhow!("Remote desktop is offline")))];
        let error = prefer_direct(attempts, |d| *d).await.unwrap_err();
        assert_eq!(error.to_string(), "Remote desktop is offline");
    }

    fn local() -> SocketAddr {
        ([192, 0, 2, 1], 21116).into()
    }

    #[tokio::test(start_paused = true)]
    async fn lan_retry_keeps_original_budget() {
        let mut calls = Vec::new();
        let result = dial_tcp(true, local(), 1000, |bind, budget| {
            calls.push((bind, budget));
            let first = calls.len() == 1;
            async move {
                if first {
                    sleep(Duration::from_millis(10)).await;
                    Err(anyhow!(io::Error::from(io::ErrorKind::ConnectionRefused)).context("dial"))
                } else {
                    Ok(())
                }
            }
        })
        .await;
        assert!(result.is_ok());
        assert_eq!(calls, vec![(None, 1000), (None, 940)]);
    }

    #[tokio::test(start_paused = true)]
    async fn public_punch_reuses_bind_and_lan_avoids_unnecessary_retries() {
        for (lan, budget, kind) in [
            (false, 1000, io::ErrorKind::ConnectionRefused),
            (true, 1000, io::ErrorKind::TimedOut),
            (true, 40, io::ErrorKind::ConnectionRefused),
        ] {
            let mut calls = Vec::new();
            let result = dial_tcp(lan, local(), budget, |bind, ms| {
                calls.push((bind, ms));
                async move { Err::<(), _>(io::Error::from(kind).into()) }
            })
            .await;
            assert!(result.is_err());
            assert_eq!(calls, vec![((!lan).then_some(local()), budget)]);
        }
    }
}
