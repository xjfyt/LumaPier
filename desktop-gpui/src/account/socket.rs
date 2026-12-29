//! Only the native session can construct this authenticated, same-origin upgrade.
//! No credential in the URL, browser handoff, redirect, or error string.
use super::*;
use rustls_platform_verifier::BuilderVerifierExt;
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config,
    tungstenite::{Error, client::IntoClientRequest, http::header, protocol::WebSocketConfig},
};

pub(crate) type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

impl Session {
    pub(crate) async fn open_socket(&self) -> Result<Socket, String> {
        let unavailable = "实时连接失败，请检查服务端版本和站点 WebSocket 配置";
        let site = self.api.origin.strip_prefix("https://").ok_or(BAD_SITE)?;
        let mut req = format!("wss://{site}/api/desktop/live")
            .into_client_request()
            .map_err(|_| BAD_SITE)?;
        let mut auth = header::HeaderValue::from_str(&format!("Bearer {}", self.token))
            .map_err(|_| EXPIRED)?;
        auth.set_sensitive(true);
        req.headers_mut().insert(header::AUTHORIZATION, auth);
        req.headers_mut()
            .insert("x-lumapier-desktop", header::HeaderValue::from_static("2"));
        req.headers_mut()
            .insert("x-lumapier-catalog", header::HeaderValue::from_static("1"));
        req.headers_mut()
            .insert("x-lumapier-regions", header::HeaderValue::from_static("1"));
        req.headers_mut()
            .insert("x-lumapier-atlas", header::HeaderValue::from_static("1"));
        req.headers_mut()
            .insert("x-lumapier-tailnet", header::HeaderValue::from_static("1"));
        req.headers_mut()
            .insert("x-lumapier-feedback", header::HeaderValue::from_static("1"));
        #[cfg(windows)]
        for capability in [
            "x-lumapier-mobile-control",
            "x-lumapier-display",
            "x-lumapier-mobile-lan",
        ] {
            req.headers_mut()
                .insert(capability, header::HeaderValue::from_static("1"));
        }
        #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
        if crate::live::avc::available() {
            req.headers_mut()
                .insert("x-lumapier-avc", header::HeaderValue::from_static("1"));
            req.headers_mut().insert(
                "x-lumapier-avc-recovery",
                header::HeaderValue::from_static("1"),
            );
        }
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| unavailable)?
        .with_platform_verifier()
        .map_err(|_| unavailable)?
        .with_no_client_auth();
        let cap = 1024 * 1024 + 36;
        let config = WebSocketConfig::default()
            .max_message_size(Some(cap))
            .max_frame_size(Some(cap));
        let open = connect_async_tls_with_config(
            req,
            Some(config),
            true,
            Some(Connector::Rustls(Arc::new(tls))),
        );
        match tokio::time::timeout(REQUEST_TIMEOUT, open).await {
            Ok(Ok((socket, _))) => Ok(socket),
            Ok(Err(Error::Http(r))) if r.status() == StatusCode::UNAUTHORIZED => {
                Err(EXPIRED.into())
            }
            Ok(Err(Error::Http(r))) if r.status() == StatusCode::CONFLICT => {
                Err("本机已在其他窗口连接，请关闭重复的客户端".into())
            }
            _ => Err(unavailable.into()),
        }
    }
}
