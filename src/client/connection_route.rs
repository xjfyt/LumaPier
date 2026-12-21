#[derive(Clone, Copy)]
pub(crate) enum Source {
    Manual,
    RelayResponse,
    Punch { intranet: bool },
}

/// A WebRTC offer keeps its rendezvous socket for trickle signaling. TCP
/// punching can only use a separate, offer-less request.
pub(crate) fn allow_tcp(enabled: bool, force_relay: bool, has_offer: bool) -> bool {
    enabled && !force_relay && !has_offer
}

// Only classify the outer winner. A relay response can itself race WebRTC, and
// an unknown ICE pair is conservatively treated as non-direct by both races.
pub(crate) fn classify(typ: &str, direct: bool, source: Source, force_relay: bool) -> &'static str {
    if direct && typ == "TCP" && matches!(source, Source::Punch { intranet: true }) {
        "lan_tcp"
    } else if direct {
        "direct"
    } else if typ == "WebRTC" {
        "webrtc_relay_or_unknown"
    } else if force_relay {
        "classic_relay_forced"
    } else if matches!(source, Source::Punch { intranet: true }) {
        "lan_relay_fallback"
    } else if matches!(source, Source::Punch { .. }) {
        "relay_fallback"
    } else {
        "relay_response"
    }
}

#[cfg(test)]
mod tests {
    use super::{allow_tcp, classify, Source};

    #[test]
    fn tcp_requires_explicitly_allowed_classic_transport() {
        assert!(allow_tcp(true, false, false));
        assert!(!allow_tcp(false, false, false));
        assert!(!allow_tcp(true, true, false));
        assert!(!allow_tcp(true, false, true));
    }

    #[test]
    fn only_confirmed_intranet_tcp_is_counted_as_lan() {
        let lan = Source::Punch { intranet: true };
        assert_eq!(classify("TCP", true, lan, false), "lan_tcp");
        assert_eq!(classify("TCP", true, Source::Manual, false), "direct");
        assert_eq!(classify("IPv6", true, lan, false), "direct");
        assert_eq!(classify("Relay", false, lan, false), "lan_relay_fallback");
    }

    #[test]
    fn route_sample_distinguishes_final_winners_from_relay_fallback() {
        let punch = Source::Punch { intranet: false };
        let response = Source::RelayResponse;
        assert_eq!(classify("WebRTC", true, response, true), "direct");
        assert_eq!(
            classify("WebRTC", false, punch, false),
            "webrtc_relay_or_unknown"
        );
        assert_eq!(classify("Relay", false, punch, false), "relay_fallback");
        assert_eq!(classify("Relay", false, response, false), "relay_response");
        assert_eq!(
            classify("WebSocket", false, punch, true),
            "classic_relay_forced"
        );
    }
}
