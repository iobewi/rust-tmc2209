#[path = "../examples/esp32-s3/src/uart_profile.rs"]
mod uart_profile;

use uart_profile::{
    read_echo_headroom_us, BASELINE, FAST, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US, RATE_230400,
    RATE_460800, TURBO,
};

#[test]
fn tmc19a_profiles_preserve_fixed_guards_and_reset_turnaround_model() {
    assert_eq!(BASELINE.baud, 19_200);
    assert_eq!(BASELINE.timing.recovery_window(), Some(19_340));
    assert_eq!(FAST.baud, 57_600);
    assert_eq!(FAST.timing.recovery_window(), Some(8_140));
    assert_eq!(FAST.timing.gaps, BASELINE.timing.gaps);
    assert_eq!(FAST.timing.margin, BASELINE.timing.margin);
    assert_eq!(FAST.timing.delivery, BASELINE.timing.delivery);
    assert_eq!(FAST.tx_guard, BASELINE.tx_guard);
    assert_eq!(FAST.gpio_guard, BASELINE.gpio_guard);
    assert_eq!(FAST.snapshot, 20);
    assert_eq!(
        read_echo_headroom_us(FAST, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US),
        Some(23)
    );
    assert_eq!(FAST.timing.wire_window(), Some(6_580));
}

#[test]
fn tmc19a_model_rejects_missed_boundary_and_overflow() {
    assert_eq!(
        read_echo_headroom_us(FAST, FAST_MASTER_BIT_MAX_NS, 34),
        Some(1)
    );
    assert_eq!(
        read_echo_headroom_us(FAST, FAST_MASTER_BIT_MAX_NS, 35),
        None
    );
    assert_eq!(
        read_echo_headroom_us(FAST, FAST_MASTER_BIT_MAX_NS, 36),
        None
    );
    assert_eq!(read_echo_headroom_us(FAST, 20_000, FAST_OVERHEAD_US), None);
    assert_eq!(read_echo_headroom_us(FAST, 0, FAST_OVERHEAD_US), None);
    assert_eq!(
        read_echo_headroom_us(FAST, u64::MAX, FAST_OVERHEAD_US),
        None
    );
    assert_eq!(
        read_echo_headroom_us(FAST, FAST_MASTER_BIT_MAX_NS, u64::MAX),
        None
    );
}

#[test]
fn tmc19b_r1_preserves_fixed_guards_without_visibility_hypothesis() {
    assert_eq!(TURBO.baud, 115_200);
    assert_eq!(TURBO.timing.recovery_window(), Some(5_340));
    assert_eq!(TURBO.timing.wire_window(), Some(4_540));
    assert_eq!(TURBO.timing.gaps, FAST.timing.gaps);
    assert_eq!(TURBO.timing.margin, FAST.timing.margin);
    assert_eq!(TURBO.timing.delivery, FAST.timing.delivery);
    assert_eq!(TURBO.tx_guard, FAST.tx_guard);
    assert_eq!(TURBO.gpio_guard, FAST.gpio_guard);
    assert_eq!(TURBO.snapshot, FAST.snapshot);
    assert_eq!(BASELINE.rx_visibility_min, 0);
    assert_eq!(FAST.rx_visibility_min, 0);
    assert_eq!(TURBO.rx_visibility_min, 0);
    let historical_visibility = uart_profile::Profile {
        rx_visibility_min: 64,
        ..TURBO
    };
    assert_eq!(read_echo_headroom_us(TURBO, 8_750, FAST_OVERHEAD_US), None);
    assert_eq!(
        read_echo_headroom_us(historical_visibility, 8_750, 12),
        Some(13)
    );
    assert_eq!(
        read_echo_headroom_us(historical_visibility, 8_750, 24),
        Some(1)
    );
    assert_eq!(
        read_echo_headroom_us(historical_visibility, 8_750, 25),
        None
    );
}

#[test]
fn tmc19c_preserves_all_fixed_guards() {
    for (profile, baud, bit, master, slave, wire, recovery) in [
        (RATE_230400, 230_400, 5, 4, 3, 3_520, 3_940),
        (RATE_460800, 460_800, 3, 2, 1, 3_112, 3_380),
    ] {
        assert_eq!(profile.baud, baud);
        assert_eq!(profile.timing.bit, bit);
        assert_eq!(profile.master_bit_min, master);
        assert_eq!(profile.slave_bit_min, slave);
        assert_eq!(profile.timing.wire_window(), Some(wire));
        assert_eq!(profile.timing.recovery_window(), Some(recovery));
        assert_eq!(profile.timing.gaps, TURBO.timing.gaps);
        assert_eq!(profile.timing.margin, TURBO.timing.margin);
        assert_eq!(profile.timing.delivery, TURBO.timing.delivery);
        assert_eq!(profile.tx_guard, TURBO.tx_guard);
        assert_eq!(profile.gpio_guard, TURBO.gpio_guard);
        assert_eq!(profile.snapshot, TURBO.snapshot);
        assert_eq!(profile.rx_visibility_min, 0);
    }
}
