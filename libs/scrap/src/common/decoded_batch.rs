// Limit deferred YUV storage across packets in a single message. A long burst
// is reduced to one successfully converted fallback plus this bounded window.
const MAX_PENDING_BYTES: usize = 16 * 1024 * 1024;
const MAX_PENDING_FRAMES: usize = 4;

/// Feed every packet in order, even when the codec delays or reorders output.
/// Only a conversion failure or a large burst needs more than one RGB pass.
pub(super) fn convert_latest<D, P, F, E>(
    decoder: &mut D,
    packets: &[P],
    mut decode: impl for<'a> FnMut(&'a mut D, &P) -> Result<&'a mut Vec<F>, E>,
    bytes: impl Fn(&F) -> usize,
    mut convert: impl FnMut(&F) -> bool,
) -> Result<bool, E> {
    let Some((last, prefix)) = packets.split_last() else {
        return Ok(false);
    };
    let mut pending = Vec::new();
    let mut used = 0usize;
    let mut fallback = None;
    let mut fallback_visible = false;
    for packet in prefix {
        for frame in decode(decoder, packet)?.drain(..) {
            used = used.saturating_add(bytes(&frame));
            pending.push(frame);
            if used > MAX_PENDING_BYTES || pending.len() > MAX_PENDING_FRAMES {
                let good = pending.drain(..).rev().find(&mut convert);
                fallback_visible = good.is_some();
                if let Some(good) = good {
                    fallback = Some(good);
                }
                used = 0;
            }
        }
    }

    // The usual single-packet message needs no extra allocation. A conversion
    // can resize or partially write RGB before failing, so render the saved
    // fallback again if all newer candidates fail.
    let tail = decode(decoder, last)?;
    if fallback_visible && pending.is_empty() && tail.is_empty() {
        return Ok(true);
    }
    Ok(tail
        .iter()
        .rev()
        .chain(pending.iter().rev())
        .chain(fallback.iter())
        .any(convert))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feeds_all_packets_and_tries_newest_outputs_first() {
        for (packets, expected, attempts) in [
            (vec![], Ok(false), vec![]),
            (vec![0, 0], Ok(false), vec![]),
            (vec![1, 2, 3], Ok(true), vec![3]),
            (vec![1, 1, 1, 1, 3, 0], Ok(true), vec![3]),
            (vec![1, 2, 0], Ok(true), vec![2]),
            (vec![1, 4], Ok(true), vec![4, 3]),
            (vec![1, 5], Ok(true), vec![5, 1]),
            (vec![5], Ok(false), vec![5]),
            (vec![1, 2, -1], Err(-1), vec![]),
        ] {
            let mut fed = vec![];
            let mut converted = vec![];
            let result = convert_latest(
                &mut Vec::new(),
                &packets,
                |out, &packet| {
                    fed.push(packet);
                    out.clear();
                    match packet {
                        -1 => return Err(-1),
                        0 => {}
                        4 => out.extend([3, 4]),
                        n => out.push(n),
                    }
                    Ok(out)
                },
                |_| 1,
                |&frame| {
                    converted.push(frame);
                    frame <= 3
                },
            );
            assert_eq!(fed, packets);
            assert_eq!(result, expected);
            assert_eq!(converted, attempts);
        }
    }

    #[test]
    fn burst_compaction_keeps_a_good_fallback_across_failed_conversions() {
        for size in [1, MAX_PENDING_BYTES + 1] {
            let mut rgb = 0;
            let mut attempts = 0;
            let packets = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
            let result = convert_latest(
                &mut Vec::new(),
                &packets,
                |out, &packet| {
                    out.clear();
                    out.push(packet);
                    Ok::<_, ()>(out)
                },
                |_| size,
                |&frame| {
                    attempts += 1;
                    rgb = frame;
                    frame <= 5
                },
            );
            assert_eq!(result, Ok(true));
            assert_eq!(rgb, 5);
            assert_eq!(attempts, if size == 1 { 8 } else { 12 });
        }
    }
}
