//! Desktop host boundary. Build with `--no-default-features --features native-host`.
//! These types stay in Rust. No toolkit, FFI or native texture pointers are
//! needed to receive owned, CPU-decoded frames.

pub use crate::{
    client::QualityStatus,
    ui_cm_interface::{Client as ConnectedClient, ConnectionManager, InvokeUiCM},
    ui_session_interface::{InvokeUiSession, Session},
};
pub use base::message_proto;
pub use hbb_common::rendezvous_proto::ConnType;
pub use lumapier_media::{Frame, Inbox, Ticket};
pub use scrap::{ImageFormat, ImageRgb};

use lumapier_media::{DecodedPixels, PixelOrder};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

/// One output per session. All clones of the handler must share this output.
/// Invalidate its inbox when display indices change, close it on disconnect.
#[derive(Default)]
pub struct FrameOutput {
    pub inbox: Arc<Inbox>,
    sequence: AtomicU64,
}

impl FrameOutput {
    pub(crate) fn begin(&self, display: usize) -> Ticket {
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        self.inbox.ticket(display, sequence)
    }

    pub(crate) fn submit(&self, ticket: Ticket, image: &mut ImageRgb) -> bool {
        // libyuv names channels by register order, not memory order.
        let order = match image.fmt {
            ImageFormat::ARGB => PixelOrder::Bgra,
            ImageFormat::ABGR => PixelOrder::Rgba,
            ImageFormat::Raw => return false,
        };
        self.inbox.submit_decoded(
            ticket,
            DecodedPixels {
                width: image.w,
                height: image.h,
                alignment: image.align,
                order,
                scratch: &mut image.raw,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_handoff_skips_stale_pixels_and_maps_libyuv_byte_order() {
        let output = FrameOutput::default();
        let mut image = ImageRgb::new(ImageFormat::ARGB, 1);
        image.w = 1;
        image.h = 1;
        image.raw = vec![1, 2, 3, 255];
        let stale = output.begin(0);
        output.inbox.invalidate();
        assert!(!output.submit(stale, &mut image));
        let original = image.raw.as_ptr();
        assert!(output.submit(output.begin(0), &mut image));
        let frame = output.inbox.take(0).unwrap();
        assert_eq!(frame.pixels.as_ptr(), original);
        assert_eq!(frame.pixels, [1, 2, 3, 255]);
        image.raw = frame.pixels;
        image.fmt = ImageFormat::ABGR;
        assert!(output.submit(output.begin(1), &mut image));
        assert_eq!(output.inbox.take(1).unwrap().pixels, [3, 2, 1, 255]);
        image.fmt = ImageFormat::Raw;
        image.raw = vec![1, 2, 3];
        assert!(!output.submit(output.begin(0), &mut image));
    }
}
