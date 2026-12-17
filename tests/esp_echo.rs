// Exercise the adapter's timing policy on the host without linking esp-hal.
#[path = "../src/adapter/echo_capture.rs"]
mod echo_capture;

use echo_capture::{snapshot_valid, Capture, Plan};

#[test]
fn collects_during_transmission_and_waits_for_delivery() {
    let capture = Capture::Collecting;
    assert_eq!(
        capture.plan(100, None, 40, 300, 50, true),
        Some(Plan::Collect)
    );
    assert_eq!(
        capture.plan(100, None, 40, 300, 50, false),
        Some(Plan::Wait)
    );
    assert_eq!(
        capture.plan(179, Some(140), 40, 300, 50, true),
        Some(Plan::Collect)
    );
    assert_eq!(
        capture.plan(179, Some(140), 40, 300, 50, false),
        Some(Plan::Wait)
    );
    // An empty FIFO still requires the final snapshot after delivery.
    assert_eq!(
        capture.plan(180, Some(140), 40, 300, 50, false),
        Some(Plan::Finalize)
    );
}

#[test]
fn refuses_a_missed_window_even_after_prior_capture() {
    let capture = Capture::Collecting;
    assert_eq!(
        capture.plan(249, Some(140), 40, 300, 50, true),
        Some(Plan::Finalize)
    );
    assert_eq!(
        capture.plan(250, Some(140), 40, 300, 50, true),
        Some(Plan::Missed)
    );
    assert_eq!(
        capture.plan(300, None, 40, 300, 50, false),
        Some(Plan::Missed)
    );
    for state in [Capture::Complete, Capture::Unavailable] {
        assert_eq!(
            state.plan(100, None, 40, 300, 50, true),
            Some(Plan::Wait)
        );
    }
}

#[test]
fn rejects_overrun_regression_and_arithmetic_overflow() {
    assert!(snapshot_valid(100, 150, 300, 50));
    assert!(!snapshot_valid(100, 151, 300, 50));
    assert!(!snapshot_valid(250, 300, 300, 50));
    assert!(!snapshot_valid(100, 99, 300, 50));
    assert_eq!(
        Capture::Collecting.plan(u64::MAX, None, 40, u64::MAX, 50, true),
        None
    );
    assert_eq!(
        Capture::Collecting.plan(100, Some(u64::MAX), 40, 300, 50, true),
        None
    );
}
