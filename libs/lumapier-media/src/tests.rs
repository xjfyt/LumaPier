use super::*;
use std::{sync::Arc, thread};

fn pixel(ticket: Ticket) -> Frame {
    Frame {
        ticket,
        width: 1,
        height: 1,
        pixels: vec![0, 0, 0, 255],
    }
}

#[test]
fn a_slow_ui_gets_the_latest_decoded_output_for_each_screen() {
    let queue = Inbox::new();
    assert!(queue.submit(pixel(queue.ticket(1, 0))));
    for seq in 0..1000 {
        assert!(queue.submit(pixel(queue.ticket(0, seq))));
    }
    assert_eq!(queue.state.lock().unwrap().pending_bytes, 8);
    assert_eq!(queue.take(0).unwrap().ticket.sequence, 999);
    assert_eq!(queue.take(1).unwrap().ticket.sequence, 0);
    assert!(queue.take(0).is_none());
    assert_eq!(queue.state.lock().unwrap().pending_bytes, 0);
}

#[test]
fn late_callbacks_cannot_resurrect_already_consumed_frames() {
    let queue = Inbox::new();
    let t = queue.ticket(0, 8);
    assert!(queue.submit(pixel(t)));
    let shown = queue.take(0).unwrap();
    assert!(queue.is_current(shown.ticket));
    assert!(!queue.submit(pixel(queue.ticket(0, 7))));
    assert!(!queue.submit(pixel(t)));
    assert!(queue.submit(pixel(queue.ticket(0, 9))));
    assert!(!queue.is_current(shown.ticket));
}

#[test]
fn stale_callbacks_skip_channel_conversion_and_stride_compaction() {
    let queue = Inbox::new();
    let ticket = queue.ticket(0, 1);
    assert!(queue.submit(pixel(ticket)));
    let original = [1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8, 0, 0, 0, 0];
    for order in [PixelOrder::Rgba, PixelOrder::Bgra] {
        let mut scratch = original.to_vec();
        for _ in 0..2 {
            assert!(!queue.submit_decoded(
                ticket,
                DecodedPixels {
                    width: 1,
                    height: 2,
                    alignment: 8,
                    scratch: &mut scratch,
                    order,
                }
            ));
            assert_eq!(scratch, original);
            queue.invalidate();
        }
    }
}

#[test]
fn generation_changes_discard_all_outputs_and_reject_late_decodes() {
    let queue = Arc::new(Inbox::new());
    let old = queue.ticket(0, 5);
    assert!(queue.submit(pixel(old)));
    assert!(queue.submit(pixel(queue.ticket(1, 10))));
    queue.invalidate();
    assert!(queue.take(0).is_none());
    assert!(queue.take(1).is_none());
    assert!(!queue.is_current(old));
    assert!(queue.submit(pixel(queue.ticket(0, 0))));
    let worker = Arc::clone(&queue);
    assert!(!thread::spawn(move || worker.submit(pixel(old)))
        .join()
        .unwrap());
    assert_eq!(queue.take(0).unwrap().ticket.sequence, 0);
}

#[test]
fn closing_one_session_drops_callbacks_without_disturbing_another() {
    let a = Inbox::new();
    let b = Inbox::new();
    assert!(a.submit(pixel(a.ticket(0, 0))));
    assert!(b.submit(pixel(b.ticket(0, 0))));
    a.close();
    a.invalidate();
    assert!(a.take(0).is_none());
    assert!(!a.submit(pixel(a.ticket(0, 1))));
    assert!(b.take(0).is_some());
}

#[test]
fn malformed_or_unbounded_frames_do_not_evict_a_valid_one() {
    let queue = Inbox::new();
    let good = queue.ticket(0, 4);
    assert!(queue.submit(pixel(good)));
    let next = queue.ticket(0, 5);
    for (width, height) in [(0, 1), (1, 0), (2, 1), (u32::MAX, u32::MAX)] {
        assert!(!queue.submit(Frame {
            width,
            height,
            ..pixel(next)
        }));
    }
    assert!(!queue.submit(pixel(queue.ticket(MAX_DISPLAYS, 0))));
    assert!(!queue.submit(pixel(queue.ticket(usize::MAX, 0))));
    assert_eq!(queue.take(0).unwrap().ticket, good);
}

#[test]
fn ownership_moves_without_pixel_copies_and_superseded_buffers_return() {
    let queue = Inbox::new();
    let first = pixel(queue.ticket(0, 1));
    let first_ptr = first.pixels.as_ptr();
    let second = pixel(queue.ticket(0, 2));
    let second_ptr = second.pixels.as_ptr();
    assert!(queue.submit(first));
    let recycled = queue.exchange(second).ok().flatten().unwrap();
    assert_eq!(recycled.as_ptr(), first_ptr);
    assert_eq!(queue.take(0).unwrap().pixels.as_ptr(), second_ptr);
}

#[test]
fn capacity_budget_is_shared_and_released_on_replacement_and_take() {
    let queue = Inbox::new();
    let first = pixel(queue.ticket(0, 1));
    let mut spare = pixel(queue.ticket(1, 1));
    spare.pixels.reserve_exact(60);
    let limit = spare.pixels.capacity();
    assert!(queue.exchange_with_limit(first, limit).is_ok());
    let spare = queue.exchange_with_limit(spare, limit).unwrap_err();
    assert!(queue
        .exchange_with_limit(pixel(queue.ticket(0, 2)), limit)
        .is_ok());
    assert_eq!(queue.take(0).unwrap().ticket.sequence, 2);
    assert!(queue.exchange_with_limit(spare, limit).is_ok());
    assert_eq!(queue.state.lock().unwrap().pending_bytes, limit);
    queue.invalidate();
    assert_eq!(queue.state.lock().unwrap().pending_bytes, 0);
}

#[test]
fn padded_rgba_rows_become_packed_bgra_in_place_and_preserve_alpha() {
    let queue = Inbox::new();
    let mut raw = vec![1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8, 0, 0, 0, 0];
    let ptr = raw.as_ptr();
    let image = DecodedPixels {
        width: 1,
        height: 2,
        alignment: 8,
        order: PixelOrder::Rgba,
        scratch: &mut raw,
    };
    assert!(queue.submit_decoded(queue.ticket(0, 1), image));
    assert!(raw.is_empty());
    let frame = queue.take(0).unwrap();
    assert_eq!(frame.pixels, [3, 2, 1, 4, 7, 6, 5, 8]);
    assert_eq!(frame.pixels.as_ptr(), ptr);
}

#[test]
fn malformed_scratch_is_rejected_before_any_conversion() {
    let queue = Inbox::new();
    for (width, height, alignment) in [
        (0, 1, 1),
        (1, 0, 1),
        (1, 1, 0),
        (1, 1, 3),
        (1, 1, 64),
        (1, usize::MAX, 4),
        (usize::MAX, 1, 4),
        (u32::MAX as usize, u32::MAX as usize, 1),
    ] {
        let mut raw = vec![1, 2, 3, 4];
        assert!(!queue.submit_decoded(
            queue.ticket(0, 1),
            DecodedPixels {
                width,
                height,
                alignment,
                order: PixelOrder::Rgba,
                scratch: &mut raw
            }
        ));
        assert_eq!(raw, [1, 2, 3, 4]);
    }
    assert!(queue.take(0).is_none());
}

#[test]
fn decoder_recovers_buffers_after_replacement_and_invalidation() {
    let queue = Inbox::new();
    let old = pixel(queue.ticket(0, 1));
    let ptr = old.pixels.as_ptr();
    assert!(queue.submit(old));
    let mut raw = vec![1, 2, 3, 4];
    let ticket = queue.ticket(0, 2);
    let submit = |raw: &mut Vec<u8>| {
        queue.submit_decoded(
            ticket,
            DecodedPixels {
                width: 1,
                height: 1,
                alignment: 1,
                order: PixelOrder::Bgra,
                scratch: raw,
            },
        )
    };
    assert!(submit(&mut raw));
    assert_eq!(raw.as_ptr(), ptr);
    queue.invalidate();
    assert!(!submit(&mut raw));
    assert_eq!(raw.as_ptr(), ptr);
    assert!(queue.take(0).is_none());
}
