//! Feed the decoder every reference, but read back only the newest
//! validated GPU sample in a short run of already queued P pictures.
use super::{Picture, is_avc};
use crate::live::avc::{Decoded, Decoder};

pub(super) struct Batch {
    pub(super) picture: Option<Decoded>,
    pub(super) failed: bool,
}

pub(super) fn read(
    video: &mut Decoder,
    packet: &[u8],
    rx: &async_channel::Receiver<Picture>,
    carry: &mut Option<Picture>,
    ready: impl Fn() -> bool,
    mut skipped: impl FnMut(),
) -> Batch {
    let mut source = match video.stage(packet) {
        Ok(Some(source)) => source,
        Ok(None) => {
            return Batch {
                picture: video.decode(packet),
                failed: false,
            };
        }
        Err(()) => {
            return Batch {
                picture: None,
                failed: true,
            };
        }
    };
    let mut failed = false;
    for _ in 1..3 {
        if !ready() {
            break;
        }
        let Ok(newer) = rx.try_recv() else { break };
        if newer.replacement || !is_avc(&newer.bytes) || !ready() {
            *carry = Some(newer);
            break;
        }
        match video.stage(&newer.bytes[36..]) {
            Ok(Some(next)) => {
                source = next;
                skipped();
            }
            // IDR, JPEG, sequence gap or unrecognised data: the previous
            // sample is still valid. Route this input normally afterwards.
            Ok(None) => {
                *carry = Some(newer);
                break;
            }
            Err(()) => {
                failed = true;
                break;
            }
        }
    }
    Batch {
        picture: video.present(source),
        failed,
    }
}
