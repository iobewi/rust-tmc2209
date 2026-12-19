use std::cell::{Cell, RefCell};

#[path = "../examples/esp32-s3/src/console_order.rs"]
mod console_order;
use console_order::{inhibit_then, prepare_gate, GateStartError};

#[test]
fn inhibition_precedes_cleanup_log_and_analysis_on_every_result() {
    for result in [Ok(()), Err("STOP"), Err("overflow"), Err("bus")] {
        let events = RefCell::new(Vec::new());
        let inhibited = Cell::new(false);
        let observed = inhibit_then(
            || {
                events.borrow_mut().push("inhibit");
                inhibited.set(true);
            },
            || {
                assert!(inhibited.get());
                events.borrow_mut().push("cleanup");
                events.borrow_mut().push("log");
                events.borrow_mut().push("analysis");
                result
            },
        );
        assert_eq!(observed, result);
        assert_eq!(*events.borrow(), ["inhibit", "cleanup", "log", "analysis"]);
    }
}

#[test]
fn receive_fault_prevents_new_gate_even_with_unconsumed_nonce() {
    for fault_at in 0..32 {
        let polls = Cell::new(0);
        let created = Cell::new(false);
        let result = prepare_gate(
            |_| {
                let index = polls.get();
                polls.set(index + 1);
                if index == fault_at {
                    Err("sticky")
                } else {
                    Ok(1)
                }
            },
            || created.set(true),
        );
        assert_eq!(result, Err(GateStartError::Receive("sticky")));
        assert_eq!(polls.get(), fault_at + 1);
        assert!(!created.get());
    }
}

#[test]
fn flood_stops_at_bound_and_clean_snapshot_allows_fresh_gate() {
    let polls = Cell::new(0);
    let result: Result<(), _> = prepare_gate(
        |_| {
            polls.set(polls.get() + 1);
            Ok::<_, ()>(1)
        },
        || panic!("flood must not create gate"),
    );
    assert_eq!(result, Err(GateStartError::NotEmpty));
    assert_eq!(polls.get(), 32);

    let polls = Cell::new(0);
    let created = Cell::new(false);
    let result = prepare_gate(
        |_| {
            polls.set(polls.get() + 1);
            Ok::<_, ()>(usize::from(polls.get() < 3))
        },
        || {
            assert_eq!(polls.get(), 3);
            created.set(true);
            0x1234_abce
        },
    );
    assert_eq!(result, Ok(0x1234_abce));
    assert!(created.get());
}
