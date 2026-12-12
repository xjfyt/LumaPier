// Each ControlPermissions field reserves two bits. Android previously ignored
// the field, so accept explicit denials only and never turn on a local option.
pub(crate) fn denials_only(permissions: u64) -> u64 {
    permissions & !(permissions >> 1) & 0x0155_5555
}

pub(crate) fn locked_switches(permissions: u64) -> impl Iterator<Item = &'static str> {
    // Connection manager switch names and ControlPermissions.Permission ordinals.
    const SWITCHES: [(&str, u32); 8] = [
        ("keyboard", 0),
        ("clipboard", 2),
        ("file", 3),
        ("audio", 4),
        ("restart", 8),
        ("recording", 9),
        ("block_input", 10),
        ("privacy_mode", 12),
    ];
    let denied = denials_only(permissions);
    SWITCHES
        .into_iter()
        .filter_map(move |(name, index)| (denied & (1 << (2 * index)) != 0).then_some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denials_never_turn_on_a_local_capability() {
        for index in 0..13 {
            let bit = 1 << (2 * index);
            assert_eq!(denials_only(bit), bit);
            assert_eq!(denials_only(2 * bit), 0);
            assert_eq!(denials_only(3 * bit), 0);
        }
        assert_eq!(denials_only(1 << 26), 0);
        assert_eq!(denials_only(0), 0);
    }

    #[test]
    fn only_restricted_switches_are_locked() {
        assert_eq!(
            locked_switches(81).collect::<Vec<_>>(),
            ["keyboard", "clipboard", "file"]
        );
        assert_eq!(
            locked_switches((1 << 8) | (1 << 24) | (2 << 16)).collect::<Vec<_>>(),
            ["audio", "privacy_mode"]
        );
        assert_eq!(locked_switches(0).count(), 0);
    }
}
