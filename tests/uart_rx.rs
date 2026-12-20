#[path = "../src/adapter/rx.rs"]
mod rx;

use rx::{Reset, RxError, RxFaults, RxIo, RxResetIo};
use std::cell::Cell;
use std::collections::VecDeque;

struct Model {
    fifo: VecDeque<u8>,
    faults: Cell<RxFaults>,
    samples: Cell<usize>,
    inject_at: Option<usize>,
    inject_on_pop: bool,
    invalid_count: Option<usize>,
    pops: usize,
    clears: usize,
    stuck: bool,
    reset_asserted: bool,
    update_pending: bool,
    reset_writes: Vec<bool>,
    updates: usize,
}

impl Model {
    fn new(count: usize) -> Self {
        Self {
            fifo: (0..count).map(|n| n as u8).collect(),
            faults: Cell::new(RxFaults::default()),
            samples: Cell::new(0),
            inject_at: None,
            inject_on_pop: false,
            invalid_count: None,
            pops: 0,
            clears: 0,
            stuck: false,
            reset_asserted: false,
            update_pending: false,
            reset_writes: Vec::new(),
            updates: 0,
        }
    }

    fn inject(&self) {
        let mut faults = self.faults.get();
        faults.overflow = true;
        self.faults.set(faults);
    }
}

impl RxIo for Model {
    fn faults(&self) -> RxFaults {
        let n = self.samples.get() + 1;
        self.samples.set(n);
        if self.inject_at == Some(n) {
            self.inject();
        }
        self.faults.get()
    }

    fn count(&self) -> usize {
        self.invalid_count.unwrap_or(self.fifo.len())
    }

    fn pop(&mut self) -> u8 {
        self.pops += 1;
        if self.inject_on_pop {
            self.inject();
        }
        self.fifo.pop_front().expect("FIFO underflow")
    }

    fn clear(&mut self, faults: RxFaults) {
        self.clears += 1;
        assert_eq!(faults, self.faults.get());
        if !self.stuck {
            self.faults.set(RxFaults::default());
        }
    }
}

#[test]
fn bounded_snapshot_counts_and_order() {
    for count in [0, 1, 8, 12, 13, 128] {
        let mut model = Model::new(count);
        let mut bytes = [0; 128];
        assert_eq!(rx::pending(&model), Ok(count));
        assert_eq!(model.pops, 0);
        assert_eq!(rx::read(&mut model, &mut bytes), Ok(count));
        assert_eq!(
            bytes[..count],
            (0..count).map(|n| n as u8).collect::<Vec<_>>()
        );
        assert_eq!(model.pops, count);
        assert_eq!(model.clears, 0);
    }
    let mut model = Model::new(128);
    assert_eq!(rx::read(&mut model, &mut [0; 13]), Ok(13));
    assert_eq!(model.fifo.len(), 115);
    model.invalid_count = Some(129);
    assert_eq!(
        rx::read(&mut model, &mut []),
        Err(RxError::InvalidCount(129))
    );
    assert_eq!(model.pops, 13);
}

#[test]
fn overflow_at_each_snapshot_boundary_is_not_publishable() {
    for at in 1..=3 {
        for count in [0, 8] {
            let mut model = Model::new(count);
            model.inject_at = Some(at);
            assert!(matches!(
                rx::read(&mut model, &mut [0; 13]),
                Err(RxError::Faults(_))
            ));
            assert_eq!(model.clears, 0);
            if at <= 2 {
                assert_eq!(model.pops, 0);
            }
        }
    }
    let mut model = Model::new(8);
    model.inject_on_pop = true;
    assert!(matches!(
        rx::read(&mut model, &mut [0; 13]),
        Err(RxError::Faults(_))
    ));
    assert_eq!(model.clears, 0);
}

#[test]
fn all_fatal_flags_reject_even_empty_observation() {
    let faults = [
        RxFaults {
            overflow: true,
            ..RxFaults::default()
        },
        RxFaults {
            framing: true,
            ..RxFaults::default()
        },
        RxFaults {
            parity: true,
            ..RxFaults::default()
        },
        RxFaults {
            glitch: true,
            ..RxFaults::default()
        },
        RxFaults {
            break_detected: true,
            ..RxFaults::default()
        },
        RxFaults {
            overflow: true,
            break_detected: true,
            ..RxFaults::default()
        },
    ];
    for fault in faults {
        let mut model = Model::new(0);
        model.faults.set(fault);
        assert_eq!(rx::pending(&model), Err(RxError::Faults(fault)));
        assert_eq!(rx::read(&mut model, &mut []), Err(RxError::Faults(fault)));
        assert_eq!(model.clears, 0);
    }
}

#[test]
fn drain_records_faults_and_clears_only_on_empty() {
    let mut model = Model::new(128);
    model.inject();
    let expected = model.faults();
    assert_eq!(
        rx::close(&mut model, expected),
        Err(RxError::UnexpectedData)
    );
    assert_eq!(model.clears, 0);
    assert_eq!(rx::discard(&mut model, expected), Ok(128));
    assert_eq!(model.clears, 0);
    assert_eq!(rx::discard(&mut model, expected), Ok(0));
    assert_eq!(rx::close(&mut model, expected), Ok(()));
    assert_eq!(model.clears, 1);
    assert_eq!(rx::pending(&model), Ok(0));
}

#[test]
fn new_fault_or_stuck_flag_does_not_close() {
    let mut model = Model::new(1);
    let expected = model.faults();
    model.inject_on_pop = true;
    assert!(matches!(
        rx::discard(&mut model, expected),
        Err(RxError::ChangedFaults(_))
    ));
    assert_eq!(model.clears, 0);
    let mut model = Model::new(0);
    model.inject();
    model.stuck = true;
    let expected = model.faults();
    assert_eq!(
        rx::close(&mut model, expected),
        Err(RxError::Faults(expected))
    );
    assert_eq!(model.clears, 1);
}

#[test]
fn bus_recovery_boundary_requires_delivery_once_and_gpio_guard() {
    use rust_tmc2209::transport::Timing;
    for bit in [53, 18, 9, 5, 3] {
        let timing = Timing {
            bit,
            gaps: 5,
            margin: 3,
            delivery: 5,
        };
        let end = 100;
        let recovery = end + timing.recovery_window().unwrap();
        let idle_end = recovery - timing.delivery;
        let wire = end + timing.wire_window().unwrap();
        assert!(wire < idle_end);
        assert_eq!(
            rx::drain_ready(recovery, idle_end, timing.delivery, 2, recovery),
            Ok(true)
        );
        assert_eq!(
            rx::drain_ready(recovery, idle_end, timing.delivery, 8, recovery),
            Ok(false)
        );
        assert_eq!(
            rx::drain_ready(recovery - 1, idle_end, timing.delivery, 2, recovery),
            Ok(false)
        );
        assert_eq!(
            rx::drain_ready(idle_end + 8, idle_end, timing.delivery, 8, recovery),
            Ok(true)
        );
        for wrong in [recovery - 1, recovery + 1, recovery + timing.delivery] {
            assert_eq!(
                rx::drain_ready(recovery, idle_end, timing.delivery, 2, wrong),
                Err(rx::DrainBoundaryError::State)
            );
        }
    }
}

#[test]
fn drain_boundary_overflow_fails_closed() {
    assert_eq!(
        rx::drain_ready(u64::MAX, u64::MAX, 1, 0, u64::MAX),
        Err(rx::DrainBoundaryError::Clock)
    );
    assert_eq!(
        rx::drain_ready(u64::MAX, u64::MAX - 1, 1, 2, u64::MAX),
        Err(rx::DrainBoundaryError::Clock)
    );
}

#[path = "../src/adapter/probe_frame.rs"]
mod probe_frame;

#[test]
fn diagnostic_probe_retains_only_the_four_historical_frames() {
    use probe_frame::ProbeFrame;
    use rust_tmc2209::{address::Address, datagram};
    let register = datagram::RegisterAddress::new(6).unwrap();
    assert_eq!(
        ProbeFrame::Ioin0.bytes(),
        &datagram::read_request(Address::new(0).unwrap(), register)
    );
    assert_eq!(
        ProbeFrame::Ioin1.bytes(),
        &datagram::read_request(Address::new(1).unwrap(), register)
    );
    assert_eq!(ProbeFrame::Loopback4.bytes(), &[0x55, 0xaa, 0, 0xff]);
    assert_eq!(
        ProbeFrame::Loopback8.bytes(),
        &[0x55, 0xaa, 0, 0xff, 0x81, 0x7e, 0x35, 0xca]
    );
}

impl RxResetIo for Model {
    fn update_pending(&self) -> bool {
        self.update_pending
    }

    fn reset_asserted(&self) -> bool {
        self.reset_asserted
    }

    fn set_rx_reset(&mut self, asserted: bool) {
        self.reset_writes.push(asserted);
        self.reset_asserted = asserted;
    }

    fn request_update(&mut self) {
        self.updates += 1;
        self.update_pending = true;
    }
}

fn overflow_model() -> (Model, RxFaults) {
    let model = Model::new(0);
    model.inject();
    let expected = model.faults();
    (model, expected)
}

#[test]
fn actual_reset_sequence_requires_two_acks_and_fresh_window() {
    let (mut model, expected) = overflow_model();
    let mut reset = Reset::default();
    for now in 0..3 {
        assert_eq!(reset.poll(&mut model, expected, now, 10), Ok(false));
    }
    assert_eq!(reset, Reset::WaitAssert);
    assert_eq!(model.reset_writes, [true]);
    assert_eq!(model.updates, 1);
    assert_eq!(reset.poll(&mut model, expected, 3, 10), Ok(false));
    model.update_pending = false;
    for now in 4..7 {
        assert_eq!(reset.poll(&mut model, expected, now, 10), Ok(false));
    }
    assert_eq!(reset, Reset::WaitRelease);
    assert_eq!(model.reset_writes, [true, false]);
    assert_eq!(model.updates, 2);
    assert_eq!(reset.poll(&mut model, expected, 7, 10), Ok(false));
    model.update_pending = false;
    assert_eq!(reset.poll(&mut model, expected, 8, 10), Ok(false));
    assert_eq!(reset, Reset::Released);
    assert_eq!(reset.poll(&mut model, expected, 9, 10), Ok(false));
    assert_eq!(reset, Reset::Requalify(19));
    assert_eq!(reset.poll(&mut model, expected, 18, 10), Ok(false));
    assert_eq!(model.clears, 0);
    assert_eq!(reset.poll(&mut model, expected, 19, 10), Ok(true));
    assert_eq!(model.clears, 1);
    assert_eq!(rx::pending(&model), Ok(0));
    assert_eq!(
        reset.poll(&mut model, expected, 20, 10),
        Err(RxError::ResetState)
    );
    assert_eq!(model.reset_writes, [true, false]);
}

#[test]
fn actual_reset_stuck_at_either_ack_or_foreign_update_never_rewrites() {
    for edge in 0..3 {
        let (mut model, expected) = overflow_model();
        let mut reset = Reset::default();
        if edge == 0 {
            model.update_pending = true;
        } else {
            for now in 0..3 {
                assert_eq!(reset.poll(&mut model, expected, now, 10), Ok(false));
            }
            if edge == 2 {
                model.update_pending = false;
                for now in 3..6 {
                    assert_eq!(reset.poll(&mut model, expected, now, 10), Ok(false));
                }
            }
        }
        let writes = model.reset_writes.clone();
        let updates = model.updates;
        for now in 6..20 {
            assert_eq!(reset.poll(&mut model, expected, now, 10), Ok(false));
        }
        assert_eq!(model.reset_writes, writes);
        assert_eq!(model.updates, updates);
        assert_eq!(model.clears, 0);
    }
}

#[test]
fn actual_reset_rejects_unrecorded_fault_and_no_overflow() {
    let mut model = Model::new(0);
    let mut reset = Reset::default();
    assert_eq!(
        reset.poll(&mut model, RxFaults::default(), 0, 10),
        Err(RxError::ResetState)
    );
    assert!(model.reset_writes.is_empty());

    let (mut model, expected) = overflow_model();
    let mut reset = Reset::default();
    assert_eq!(reset.poll(&mut model, expected, 0, 10), Ok(false));
    model.faults.set(RxFaults {
        framing: true,
        ..expected
    });
    assert!(matches!(
        reset.poll(&mut model, expected, 1, 10),
        Err(RxError::ChangedFaults(_))
    ));
    assert_eq!(reset, Reset::Faulted);
    assert!(model.reset_writes.is_empty());
}

#[test]
fn actual_reset_final_status_must_be_empty_and_clean() {
    for mode in 0..3 {
        let (mut model, expected) = overflow_model();
        let mut reset = Reset::Requalify(10);
        if mode == 0 {
            // Hardware may clear the recorded overflow flag itself.
            model.faults.set(RxFaults::default());
            assert_eq!(reset.poll(&mut model, expected, 10, 10), Ok(true));
            assert_eq!(model.clears, 0);
        } else if mode == 1 {
            model.fifo.push_back(0x02);
            assert_eq!(
                reset.poll(&mut model, expected, 10, 10),
                Err(RxError::UnexpectedData)
            );
            assert_eq!(model.clears, 0);
        } else {
            model.stuck = true;
            assert_eq!(
                reset.poll(&mut model, expected, 10, 10),
                Err(RxError::Faults(expected))
            );
            assert_eq!(model.clears, 1);
        }
    }
}
