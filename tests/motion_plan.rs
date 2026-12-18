// Test the actual one-shot plan and motor profile without linking esp-hal.
#[path = "../examples/esp32-s3/src/motion_plan.rs"]
mod motion_plan;
use motion_plan::{
    period_us, ArmGate, Axis, CRUISE_PERIOD_US, LEGS, PULSES, RAMP_PULSES, START_PERIOD_US,
    STEP_HIGH_US,
};

#[test]
fn pulse_plan_is_symmetric_bounded_and_balanced() {
    assert_eq!(PULSES, 200 * 16);
    assert_eq!(STEP_HIGH_US, 5);
    assert_eq!(period_us(0), START_PERIOD_US);
    assert_eq!(period_us(PULSES - 1), START_PERIOD_US);
    assert_eq!(period_us(RAMP_PULSES), CRUISE_PERIOD_US);
    assert_eq!(period_us(PULSES), START_PERIOD_US);
    for i in 0..PULSES {
        let period = period_us(i);
        assert!((CRUISE_PERIOD_US..=START_PERIOD_US).contains(&period));
        assert_eq!(period, period_us(PULSES - 1 - i));
        if i > 0 && i <= RAMP_PULSES {
            assert!(period <= period_us(i - 1));
        }
    }
    let (pairs, remainder) = LEGS.as_chunks::<2>();
    assert!(remainder.is_empty());
    for (pair, axis) in pairs.iter().zip([Axis::Left, Axis::Right, Axis::Both]) {
        assert_eq!(pair[0].axis, axis);
        assert_eq!(pair[1].axis, axis);
        assert!(!pair[0].high_dir);
        assert!(pair[1].high_dir);
    }
}

#[test]
fn boot_button_requires_new_debounced_gesture_and_never_rearms() {
    let mut gate = ArmGate::new();
    for _ in 0..100 {
        assert!(!gate.sample(true));
    }
    for _ in 0..30 {
        assert!(!gate.sample(false));
    }
    for _ in 0..29 {
        assert!(!gate.sample(true));
    }
    assert!(!gate.sample(false));
    for _ in 0..30 {
        assert!(!gate.sample(true));
    }
    for _ in 0..29 {
        assert!(!gate.sample(false));
    }
    assert!(!gate.sample(true));
    for _ in 0..29 {
        assert!(!gate.sample(false));
    }
    assert!(gate.sample(false));
    for _ in 0..100 {
        assert!(!gate.sample(true));
        assert!(!gate.sample(false));
    }
}

#[test]
fn motor_profile_matches_fixed_register_words() {
    let p = motion_plan::prepare().unwrap();
    assert_eq!(p.gconf().raw(), 0x1c0);
    assert_eq!(p.chopconf().raw(), 0x14030053);
    assert_eq!(p.pwmconf().raw(), 0xc10d0024);
    assert_eq!(p.current().raw(), 0x20c05);
    assert_eq!(p.powerdown().raw(), 3);
    assert_eq!(p.tpwmthrs().raw(), 0);
    assert_eq!(p.tcoolthrs().raw(), 0);
    assert_eq!(p.sgthrs().raw(), 0);
    assert_eq!(p.coolconf().raw(), 0);
    assert_eq!(p.run().estimate.rms_upper_microamps.ceil(), 397_748);
    assert_eq!(p.hold().estimate.rms_upper_microamps.ceil(), 183_576);
}
