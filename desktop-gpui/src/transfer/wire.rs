use super::storage;
use serde::Deserialize;
use uuid::Uuid;

const CHUNK: usize = 65536;
const HEADER: usize = 48;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Event {
    #[serde(rename = "file_waiting")]
    Waiting { sid: String },
    FileOffer {
        sid: String,
        id: String,
        peer: String,
        name: String,
        size: u64,
        sha256: String,
    },
    #[serde(rename = "file_started")]
    Started { sid: String },
    #[serde(rename = "file_ack")]
    Ack { sid: String, offset: u64 },
    #[serde(rename = "file_ended")]
    Ended { sid: Option<String>, reason: String },
}

pub(super) fn valid_sid(sid: &str) -> bool {
    Uuid::try_parse(sid).is_ok_and(|id| id.hyphenated().to_string() == sid)
}
pub(super) fn valid_offer(sid: &str, name: &str, size: u64, hash: &str) -> bool {
    valid_sid(sid)
        && storage::valid_name(name)
        && (1..=storage::LIMIT as u64).contains(&size)
        && hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

// One packet in flight. The cumulative ACK must describe exactly this block.
pub(super) fn next(offset: usize, total: usize) -> usize {
    (offset + CHUNK).min(total)
}
pub(super) fn packet(sid: &str, data: &[u8], offset: usize) -> Vec<u8> {
    let end = next(offset, data.len());
    let mut packet = Vec::with_capacity(HEADER + end - offset);
    packet.extend_from_slice(b"LPF1");
    packet.extend_from_slice(sid.as_bytes());
    packet.extend_from_slice(&(offset as u64).to_be_bytes());
    packet.extend_from_slice(&data[offset..end]);
    packet
}
pub(super) fn receive(sid: &str, packet: &[u8], buffer: &mut Vec<u8>, total: usize) -> bool {
    let offset = buffer.len();
    if offset >= total
        || !(HEADER + 1..=HEADER + (total - offset).min(CHUNK)).contains(&packet.len())
        || !packet.starts_with(b"LPF1")
        || &packet[4..40] != sid.as_bytes()
        || packet[40..48] != (offset as u64).to_be_bytes()
    {
        return false;
    }
    buffer.extend_from_slice(&packet[HEADER..]);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_duplicates_skips_other_sessions_and_overflow() {
        let file = vec![12; CHUNK + 3];
        let sid = Uuid::new_v4().to_string();
        let other = Uuid::new_v4().to_string();
        let mut sink = vec![];
        let first = packet(&sid, &file, 0);
        let last = packet(&sid, &file, CHUNK);
        assert!(!receive(&sid, &last, &mut sink, file.len()));
        assert!(!receive(&other, &first, &mut sink, file.len()));
        assert!(!receive(&sid, &first[..26], &mut sink, file.len()));
        assert!(receive(&sid, &first, &mut sink, file.len()));
        assert!(!receive(&sid, &first, &mut sink, file.len()));
        assert!(!receive(&sid, &last, &mut sink, file.len() - 1));
        assert!(receive(&sid, &last, &mut sink, file.len()));
        assert!(!receive(&sid, &last, &mut sink, file.len()));
        assert_eq!(sink, file);
    }
    #[test]
    fn validates_incoming_metadata_before_local_prompt() {
        let sid = Uuid::new_v4().to_string();
        let hash = storage::digest(b"sample");
        assert!(valid_offer(&sid, "中文.txt", storage::LIMIT as u64, &hash));
        assert!(!valid_offer("fake", "readme.txt", 2, &hash));
        assert!(!valid_offer(&sid, "../x", 2, &hash));
        assert!(!valid_offer(&sid, "x", 0, &hash));
        assert!(!valid_offer(&sid, "x", storage::LIMIT as u64 + 1, &hash));
        assert!(!valid_offer(&sid, "x", 2, "no-checksum"));
    }
}
