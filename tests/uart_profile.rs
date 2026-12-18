#[path = "../examples/esp32-s3/src/uart_profile.rs"]
mod uart_profile;

use uart_profile::{echo_headroom_us, BASELINE, FAST, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US};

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
        echo_headroom_us(FAST, 4, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US),
        Some(23)
    );
    assert_eq!(
        echo_headroom_us(FAST, 8, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US),
        Some(3)
    );
}

#[test]
fn tmc19a_model_rejects_missed_boundary_and_overflow() {
    assert_eq!(echo_headroom_us(FAST, 8, FAST_MASTER_BIT_MAX_NS, 15), None);
    assert_eq!(echo_headroom_us(FAST, 8, FAST_MASTER_BIT_MAX_NS, 16), None);
    assert_eq!(echo_headroom_us(FAST, 4, 20_000, FAST_OVERHEAD_US), None);
    assert_eq!(
        echo_headroom_us(FAST, 5, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US),
        None
    );
    assert_eq!(echo_headroom_us(FAST, 4, u64::MAX, FAST_OVERHEAD_US), None);
    assert_eq!(
        echo_headroom_us(FAST, 4, FAST_MASTER_BIT_MAX_NS, u64::MAX),
        None
    );
}
