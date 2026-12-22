//! Optional JPEG APP15 metadata. Only affects captions. Never use peer
//! metadata for buffer sizes, input coordinates or granting control.
#[cfg(any(windows, target_os = "macos", test))]
pub(super) fn marker((w, h): (u32, u32)) -> Option<Vec<u8>> {
    let mut data = b"LPD1".to_vec();
    data.extend_from_slice(&u16::try_from(w).ok()?.to_be_bytes());
    data.extend_from_slice(&u16::try_from(h).ok()?.to_be_bytes());
    Some(data)
}

pub(super) fn read(jpeg: &[u8]) -> Option<(u32, u32)> {
    let mut data = jpeg.strip_prefix(&[0xff, 0xd8])?;
    // jpeg-encoder emits APP0 (JFIF) before application segments.
    if let Some(jfif) = data.strip_prefix(&[0xff, 0xe0]) {
        let len = u16::from_be_bytes(jfif.get(..2)?.try_into().ok()?) as usize;
        if !(2..=64).contains(&len) {
            return None;
        }
        data = jfif.get(len..)?;
    }
    let bytes = data.strip_prefix(b"\xff\xef\x00\x0aLPD1")?.get(..4)?;
    let width = u16::from_be_bytes([bytes[0], bytes[1]]);
    let height = u16::from_be_bytes([bytes[2], bytes[3]]);
    (width > 0 && height > 0).then_some((width.into(), height.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absent_or_truncated_metadata_never_claims_a_resolution() {
        let sample = b"\xff\xd8\xff\xef\x00\x0aLPD1\x07\x80\x04\x38";
        for n in 0..sample.len() {
            assert_eq!(read(&sample[..n]), None);
        }
        assert_eq!(read(sample), Some((1920, 1080)));
        assert_eq!(read(b"\xff\xd8\xff\xe0\xff\xff"), None);
        assert_eq!(read(b"\xff\xd8\xff\xd9"), None);
        assert!(marker((65536, 1)).is_none());
    }
}
