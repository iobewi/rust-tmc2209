#[path = "../examples/esp32-s3/src/uart_profile.rs"]
mod uart_profile;

use uart_profile::{
    read_echo_headroom_us, BASELINE, FAST, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US, TURBO,
    TURBO_MASTER_BIT_MAX_NS,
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
fn tmc19b_preserves_fixed_guards_and_needs_visibility_hypothesis() {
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
    assert_eq!(TURBO.rx_visibility_min, 64);
    let no_visibility = uart_profile::Profile {
        rx_visibility_min: 0,
        ..TURBO
    };
    assert_eq!(
        read_echo_headroom_us(no_visibility, TURBO_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US),
        None
    );
    assert_eq!(
        read_echo_headroom_us(TURBO, TURBO_MASTER_BIT_MAX_NS, 12),
        Some(13)
    );
    assert_eq!(
        read_echo_headroom_us(TURBO, TURBO_MASTER_BIT_MAX_NS, 24),
        Some(1)
    );
    assert_eq!(
        read_echo_headroom_us(TURBO, TURBO_MASTER_BIT_MAX_NS, 25),
        None
    );
}
