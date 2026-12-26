//! Conformance test with both actual desktop routes and native codec
//! workers. No display, network registration or interactive session.
use super::*;
use crate::live::avc::Motion;

#[tokio::test]
#[ignore = "requires a low-latency hardware encoder"]
async fn lost_picture_recovers_with_an_idr_without_switching_codecs() {
    let sid = uuid::Uuid::new_v4().to_string();
    let (out, events) = event_channels(16);
    let (sink, images) = event_channels(16);
    let mut host = Route::new("1234567890", &out);
    let mut viewer = Route::new("1234567891", &sink);
    for (route, receiving) in [(&mut host, false), (&mut viewer, true)] {
        route.ready = true;
        route.active = Some(Active::new(
            &sid,
            receiving,
            true,
            false,
            Extensions {
                avc: true,
                avc_recovery: true,
                ..Default::default()
            },
            route.sink,
        ));
    }
    let mut motion = Motion::default();
    let profile = Profile {
        fps: 60,
        ..Default::default()
    };
    let pixels = Arc::new(image::RgbImage::from_fn(1280, 720, |x, y| {
        image::Rgb([x as u8, y as u8, 23])
    }));
    let encode = |motion: &mut Motion| {
        motion.next(
            &sid,
            &pixels,
            Some((1280, 720)),
            profile,
            4_000_000,
            std::time::Instant::now(),
        )
    };
    let start = std::time::Instant::now();
    let (first, submitted) = loop {
        let now = std::time::Instant::now();
        motion.observe(b"LPS1", now);
        if let Some(packet) = encode(&mut motion) {
            break (packet, now);
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert_eq!(first[44], 1);
    let send = |host: &mut Route, viewer: &mut Route, packet| {
        let wire = host.outgoing(Outbound::Frame(packet)).unwrap().unwrap();
        viewer.incoming(wire).unwrap()
    };
    async fn picture(updates: &Updates) {
        timeout(Duration::from_secs(2), async {
            loop {
                match updates.recv().await.unwrap() {
                    Update::Image(_, _, size) => {
                        assert_eq!(size, Some((1280, 720)));
                        break;
                    }
                    Update::Stats(..) => {}
                    _ => panic!("unexpected update during recovery"),
                }
            }
        })
        .await
        .unwrap()
    }
    assert!(send(&mut host, &mut viewer, first).is_none());
    picture(&images).await;
    let first_picture = submitted.elapsed();
    // Only this harness pauses the host until the viewer's cold decoder
    // returns. That can exceed the automatic 500 ms motion idle period.
    // Model fresh capture activity, as we do again after the repair.
    let resume = |motion: &mut Motion| {
        let now = std::time::Instant::now();
        motion.observe(b"LPS1", now);
        motion.observe(b"LPS1", now);
    };
    resume(&mut motion);
    let encoding = std::time::Instant::now();
    let lost = encode(&mut motion).unwrap_or_else(|| {
        panic!(
            "missing P picture to drop after {first_picture:?} first picture and {:?} encoding",
            encoding.elapsed()
        )
    });
    let dependent = encode(&mut motion).expect("encode the dependent P picture");
    assert_eq!((lost[44], dependent[44]), (0, 0));
    let before = Instant::now();
    let mut reply = send(&mut host, &mut viewer, dependent);
    if reply.is_none() {
        reply = timeout(Duration::from_millis(500), viewer.next_media())
            .await
            .unwrap()
            .unwrap();
    }
    host.incoming(reply.unwrap()).unwrap();
    assert!(
        matches!(events.control.try_recv(),Ok(Update::Message(Signal::AvcRefresh{sid:id})) if id==sid)
    );
    motion.request_idr();
    let replacement = encode(&mut motion).expect("encode the requested IDR");
    assert_eq!(replacement[44], 1);
    assert!(send(&mut host, &mut viewer, replacement).is_none());
    picture(&images).await;
    println!("first picture (local): {first_picture:?}");
    println!("gap to decoded key picture (local): {:?}", before.elapsed());
    resume(&mut motion);
    let next = encode(&mut motion).expect("encode the first P picture after repair");
    assert_eq!(next[44], 0);
    assert!(send(&mut host, &mut viewer, next).is_none());
    picture(&images).await;
    assert!(viewer.active.unwrap().avc && host.active.unwrap().avc);
}
