//! Local CPU memory handoff only. No capture, codec, window or network access.
use lumapier_media::{DecodedPixels, Inbox, PixelOrder};
use std::{hint::black_box, time::Instant};

fn measure(width: usize, height: usize, order: PixelOrder, stale: bool) {
    let queue = Inbox::new();
    let mut pixels = vec![127; width * height * 4];
    let old = queue.ticket(0, 0);
    queue.invalidate();
    let mut timings = Vec::with_capacity(100);
    for seq in 0..110 {
        let ticket = if stale { old } else { queue.ticket(0, seq) };
        let before = pixels.as_ptr();
        let started = Instant::now();
        let accepted = queue.submit_decoded(
            ticket,
            DecodedPixels {
                width,
                height,
                alignment: 1,
                order,
                scratch: black_box(&mut pixels),
            },
        );
        let taken = queue.take(0);
        let elapsed = started.elapsed().as_nanos();
        assert_eq!(accepted, !stale);
        assert_eq!(taken.is_some(), accepted);
        if let Some(frame) = taken {
            assert_eq!(frame.ticket, ticket);
            pixels = frame.pixels;
        }
        assert_eq!(before, pixels.as_ptr());
        if seq >= 10 {
            timings.push(elapsed);
        }
    }
    timings.sort_unstable();
    println!(
        "{width}x{height} {order:?} stale={stale} n={} p50={}ns p95={}ns",
        timings.len(),
        timings[49],
        timings[94]
    );
}

fn main() {
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        measure(width, height, PixelOrder::Bgra, false);
        measure(width, height, PixelOrder::Rgba, false);
        measure(width, height, PixelOrder::Rgba, true);
    }
}
