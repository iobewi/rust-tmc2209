use rust_tmc2209::transport;

#[path = "../src/adapter/qualification_model.rs"]
mod model;

use model::{DelayGate, Histogram};

#[test]
fn delay_is_fixed_target_and_one_shot() {
    let mut gate = DelayGate::Disarmed;
    let target = [5, 0, 0xa2, 0, 0, 0, 0, 0];
    assert!(!gate.take(&target));
    assert!(gate.arm());
    assert!(!gate.arm());
    assert!(!gate.take(&[5, 0, 6, 0]));
    assert!(!gate.take(&[5, 1, 0xa2, 0, 0, 0, 0, 0]));
    assert!(!gate.take(&[5, 0, 0xa2, 0, 0, 0, 1, 0]));
    assert!(gate.take(&target));
    assert!(!gate.take(&target));
    assert!(!gate.arm());
}

#[test]
fn histogram_strict_crossing_and_saturated_bin() {
    let mut stats = Histogram::new();
    stats.observe(100, 138, true);
    stats.observe(100, 139, true);
    stats.observe(100, 300, true);
    stats.observe(100, 99, true);
    stats.observe(100, 101, false);
    assert_eq!(stats.total, 5);
    assert_eq!(stats.bins[39], 1);
    assert_eq!(stats.bins[40], 1);
    assert_eq!(stats.bins[127], 1);
    assert_eq!(stats.bins[2], 1);
    assert_eq!(stats.max, 201);
    assert_eq!(stats.crossings, 2);
    assert_eq!(stats.invalid, 2);
}

#[test]
fn overflow_plan_is_fixed_valid_read_only() {
    use model::{OVERFLOW_BATCHES, OVERFLOW_FRAME};
    use rust_tmc2209::{
        address::Address,
        datagram::{read_request, RegisterAddress},
    };

    let expected = read_request(Address::new(2).unwrap(), RegisterAddress::new(6).unwrap());
    assert_eq!(OVERFLOW_FRAME, expected);
    assert_eq!(OVERFLOW_BATCHES * OVERFLOW_FRAME.len(), 136);
}
