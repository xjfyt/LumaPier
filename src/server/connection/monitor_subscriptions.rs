#[derive(Debug, PartialEq)]
pub(super) struct Recovery {
    pub selected: usize,
    pub removed: Vec<usize>,
    pub subscribe: bool,
}

/// Only replace lost subscriptions. An empty layout is a transient capture
/// outage, while an empty subscription set can be an intentional client pause.
pub(super) fn reconcile(
    selected: usize,
    subscribed: impl Iterator<Item = usize>,
    primary: Option<usize>,
    available: impl Fn(usize) -> bool,
) -> Option<Recovery> {
    let primary = primary.filter(|index| available(*index))?;
    let (retained, removed): (Vec<_>, Vec<_>) = subscribed.partition(|i| available(*i));
    if removed.is_empty() {
        return None;
    }
    // Do not open an extra screen when a second viewing window survives.
    // The service map has no stable order, so make the fallback deterministic.
    let subscribe = retained.is_empty();
    let selected = if retained.contains(&selected) {
        selected
    } else if retained.contains(&primary) {
        primary
    } else {
        retained.into_iter().min().unwrap_or(primary)
    };
    Some(Recovery {
        selected,
        removed,
        subscribe,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_cycle_does_not_drop_or_reopen_live_subscriptions() {
        for primary in [None, Some(0)] {
            assert_eq!(reconcile(1, [0, 1].into_iter(), primary, |_| false), None);
        }
        assert_eq!(reconcile(1, [0, 1].into_iter(), Some(0), |_| true), None);
    }

    #[test]
    fn an_explicit_pause_stays_paused() {
        assert_eq!(reconcile(0, std::iter::empty(), Some(0), |_| true), None);
    }

    #[test]
    fn replace_the_last_lost_subscription_with_the_primary_once() {
        let plan = reconcile(2, [2].into_iter(), Some(1), |i| i < 2).unwrap();
        assert_eq!(plan.removed, [2]);
        assert!(plan.subscribe);
        assert_eq!(plan.selected, 1);
        assert_eq!(reconcile(1, [1].into_iter(), Some(1), |i| i < 2), None);
    }

    #[test]
    fn an_offline_output_can_still_have_an_in_range_index() {
        let plan = reconcile(0, [0, 1].into_iter(), Some(2), |i| i != 0).unwrap();
        assert_eq!(plan.removed, [0]);
        assert_eq!(plan.selected, 1);
        assert!(!plan.subscribe);
    }

    #[test]
    fn keep_valid_selection_and_prefer_a_subscribed_primary_when_lost() {
        for (selected, expected) in [(2, 2), (4, 1)] {
            let plan = reconcile(selected, [2, 4, 1].into_iter(), Some(1), |i| i < 3).unwrap();
            assert_eq!(plan.removed, [4]);
            assert_eq!(plan.selected, expected);
            assert!(!plan.subscribe);
        }
    }
}
