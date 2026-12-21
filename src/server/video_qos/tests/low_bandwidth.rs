use super::*;

fn session(quality: Quality) -> VideoQoS {
    let mut qos = super::smoke::session(FPS, quality);
    qos.abr_config = true;
    qos.new_display("screen".into());
    qos.set_support_changing_quality("screen", true);
    qos.ratio = quality.ratio();
    qos.store_bitrate((6000.0 * qos.ratio) as u32);
    qos.user_network_delay(1, 10);
    qos.advance_ms(3000);
    qos
}

#[test]
fn growing_queue_uses_stronger_step_on_confirmation_only() {
    for (first, second, factor) in [(400, 900, 0.5), (900, 400, 0.8), (400, 400, 0.85)] {
        let mut qos = session(Quality::Balanced);
        let start = qos.ratio();
        qos.user_network_delay(1, first);
        assert_eq!(qos.ratio(), start);
        qos.user_network_delay(1, second);
        assert_eq!(qos.ratio(), start * factor);
        qos.advance_ms(2999);
        qos.user_network_delay(1, 1500);
        qos.update_display_data("screen", 30);
        assert_eq!(qos.ratio(), start * factor, "respect the cooldown");
    }
}

#[test]
fn balanced_can_drain_below_the_normal_floor_then_recovers_gradually() {
    let mut qos = session(Quality::Balanced);
    qos.user_custom_fps(1, 12);
    let floor = qos.min_ratio();
    qos.ratio = floor;
    qos.store_bitrate(1000);
    qos.user_network_delay(1, 1300);
    qos.update_display_data("screen", 12);
    assert_eq!(qos.ratio(), floor, "a spike alone cannot lower the floor");
    qos.user_network_delay(1, 1400);
    qos.update_display_data("screen", 12);
    assert_eq!(qos.ratio(), BR_MIN_HIGH_RESOLUTION);
    qos.store_bitrate(600);
    for _ in 0..3 {
        qos.advance_ms(1000);
        qos.user_network_delay(1, 10);
        qos.update_display_data("screen", 12);
        assert!(qos.fps() <= 12);
    }
    assert!(qos.ratio() > BR_MIN_HIGH_RESOLUTION);
    assert!(qos.ratio() < floor, "no jump back to 1 Mbps");
}

#[test]
fn emergency_floor_is_not_shared_evidence_or_a_quality_override() {
    let mut qos = session(Quality::Balanced);
    let floor = qos.min_ratio();
    qos.users.insert(2, UserData::default());
    qos.user_network_delay(2, 10);
    for id in [1, 2] {
        qos.user_network_delay(id, 1500);
    }
    assert_eq!(qos.min_ratio(), floor);
    assert_eq!(qos.ratio(), BR_BALANCED);

    for quality in [Quality::Balanced, Quality::Best, Quality::Custom(0.25)] {
        let mut qos = session(quality);
        qos.abr_config = false;
        for _ in 0..6 {
            qos.advance_ms(1000);
            qos.user_network_delay(1, 1500);
            qos.update_display_data("screen", 30);
        }
        assert_eq!(qos.ratio(), quality.ratio());
    }
}
