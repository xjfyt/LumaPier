//! Keep the Dart framing and Rust framing interoperable without a phone, a
//! site or a physical interface. The test process pipes stand in for WSS.
use super::*;
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
};

struct Phone(Child);

impl Drop for Phone {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
#[ignore = "requires Dart 3.5+ on PATH or DART pointing to the SDK binary"]
async fn dart_mobile_loopback() {
    for viewer in [false, true] {
        timeout(Duration::from_secs(25), exchange(viewer))
            .await
            .unwrap();
    }
}

async fn exchange(viewer: bool) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tls, cert) = identity().unwrap();
    let mut nonce = [0; 32];
    aws_lc_rs::default_provider()
        .secure_random
        .fill(&mut nonce)
        .unwrap();
    let sid = uuid::Uuid::new_v4().to_string();
    let input = json!({"type":"input","sid":sid,"event":{"kind":"release"}});
    let mut frame = sid.as_bytes().to_vec();
    let pattern = image::RgbImage::from_fn(640, 360, |x, y| {
        image::Rgb([(x * 63) as u8, (y * 91) as u8, (x * y) as u8])
    });
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut frame, 90)
        .encode_image(&pattern)
        .unwrap();
    assert!((65536..FRAME).contains(&frame.len()));
    let request = json!({
        "offer":{"type":"mobile_lan","sid":sid,"cert":cert,"nonce":STANDARD.encode(nonce),
                 "addrs":[format!("192.168.1.11:{port}")]},
        "phoneHost":viewer,"frame":STANDARD.encode(&frame)
    });
    let dart = std::env::var_os("DART").unwrap_or_else(|| "dart".into());
    let mut phone = Phone(
        Command::new(dart)
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mobile_loopback.dart"))
            .env("DART_SUPPRESS_ANALYTICS", "true")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut stdin = phone.0.stdin.take().unwrap();
    let stdout = phone.0.stdout.take().unwrap();
    let (confirm, confirmed) = oneshot::channel();
    let pipe = tokio::task::spawn_blocking(move || {
        stdin.write_all(request.to_string().as_bytes()).unwrap();
        drop(stdin);
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line).unwrap();
        assert_eq!(line.trim(), sid);
        confirm.send(()).unwrap();
    });
    let (socket, _) = listener.accept().await.unwrap();
    let stream = authenticate(socket, tls, nonce, confirmed).await.unwrap();
    pipe.await.unwrap();
    let (notices, mut events) = mpsc::channel(4);
    let (send, outbound) = Direct::queue(viewer, false);
    let task = tokio::spawn(async move { transfer(stream, viewer, &notices, outbound).await });
    assert!(matches!(
        events.recv().await,
        Some(Notice::Connected(MediaPath::Lan))
    ));
    send.send(if viewer {
        input.to_string().into_bytes()
    } else {
        frame.clone()
    })
    .await
    .unwrap();
    let Some(Notice::Data(data)) = events.recv().await else {
        panic!("no response")
    };
    if viewer {
        assert!(data == frame);
    } else {
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&data).unwrap(),
            input
        );
    }
    drop(send);
    assert_eq!(task.await.unwrap(), Err(lan::CLOSED));
    loop {
        if let Some(status) = phone.0.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
