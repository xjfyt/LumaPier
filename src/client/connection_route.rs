// Only classify the outer winner. A relay response can itself race WebRTC, and
// an unknown ICE pair is conservatively treated as non-direct by both races.
pub(crate) fn classify(
    typ: &str,
    direct: bool,
    via_connect: bool,
    force_relay: bool,
) -> &'static str {
    if direct {
        "direct"
    } else if typ == "WebRTC" {
        "webrtc_relay_or_unknown"
    } else if force_relay {
        "classic_relay_forced"
    } else if via_connect {
        "relay_fallback"
    } else {
        "relay_response"
    }
}

#[cfg(test)]
mod tests {
    use super::classify;

    #[test]
    fn route_sample_distinguishes_final_winners_from_relay_fallback() {
        assert_eq!(classify("WebRTC", true, false, true), "direct");
        assert_eq!(
            classify("WebRTC", false, true, false),
            "webrtc_relay_or_unknown"
        );
        assert_eq!(classify("Relay", false, true, false), "relay_fallback");
        assert_eq!(classify("Relay", false, false, false), "relay_response");
        assert_eq!(
            classify("WebSocket", false, true, true),
            "classic_relay_forced"
        );
    }
}
