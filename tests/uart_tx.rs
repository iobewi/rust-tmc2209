use rust_tmc2209::transport;

#[path = "../src/adapter/tx.rs"]
mod tx;

use transport::Progress;
use tx::{ProofError, State, Status};

const IDLE: Status = Status {
    done: false,
    idle: true,
};
const DONE: Status = Status {
    done: true,
    idle: true,
};
const BUSY: Status = Status {
    done: true,
    idle: false,
};

fn submit(start: u64, finish: u64, n: usize, accepted: Option<usize>) -> (State, bool) {
    let mut state = State::Idle(None);
    state.begin().unwrap();
    let proven = state.record(start, finish, n, accepted, 4).unwrap();
    (state, proven)
}

#[test]
fn nominal_baud_binding() {
    for (baud, min, max) in [
        (19_200, 50, 60),
        (57_600, 17, 20),
        (115_200, 8, 10),
        (230_400, 4, 5),
        (460_800, 2, 3),
    ] {
        assert!(tx::nominal_baud_valid(baud, min, max));
    }
    assert!(!tx::nominal_baud_valid(0, 4, 5));
    assert!(!tx::nominal_baud_valid(460_800, 4, 5));
    assert!(!tx::nominal_baud_valid(57_600, 4, 5));
    assert!(!tx::nominal_baud_valid(2, 1, u64::MAX));
}

#[test]
fn strict_submission_bound_and_no_second_submission() {
    let (mut fast, proven) = submit(100, 138, 4, Some(4));
    assert!(proven);
    assert_eq!(fast.begin(), Err(ProofError::State));
    let (mut slow, proven) = submit(100, 139, 4, Some(4));
    assert!(!proven);
    assert_eq!(slow.begin(), Err(ProofError::State));
    assert_eq!(slow.nominal(150, 151, DONE, 5), Err(ProofError::Unproven));
}

#[test]
fn nominal_requires_event_idle_and_guard() {
    let (mut state, _) = submit(100, 102, 4, Some(4));
    assert_eq!(state.nominal(104, 105, IDLE, 5), Ok(Progress::Pending));
    assert_eq!(state.end(), None);
    assert_eq!(state.nominal(106, 107, BUSY, 5), Ok(Progress::Pending));
    assert_eq!(state.nominal(110, 111, DONE, 5), Ok(Progress::Pending));
    assert_eq!(state.end(), Some(117));
    assert_eq!(state.nominal(116, 117, DONE, 5), Ok(Progress::Pending));
    assert_eq!(
        state.nominal(117, 118, DONE, 5),
        Ok(Progress::Complete(117))
    );
    assert!(state.is_idle());
}

#[test]
fn event_before_first_poll_and_lost_event() {
    let (mut state, _) = submit(100, 102, 8, Some(8));
    assert_eq!(state.nominal(300, 301, DONE, 5), Ok(Progress::Pending));
    assert_eq!(state.nominal(307, 308, IDLE, 5), Err(ProofError::Unproven));
    assert_eq!(state.end(), None);
    assert!(!state.is_idle());
    assert_eq!(state.cancel(512, 513, IDLE, 5, 5), Ok(Progress::Pending));
    assert_eq!(
        state.cancel(513, 514, IDLE, 5, 5),
        Ok(Progress::Complete(514))
    );
}

#[test]
fn slow_or_unknown_submission_recovers_without_done() {
    for (n, accepted, bound) in [
        (4, Some(4), 361),
        (8, Some(8), 561),
        (8, None, 561),
        (8, Some(0), 561),
        (8, Some(9), 561),
        (8, Some(2), 261),
    ] {
        let (mut state, proven) = submit(100, 150, n, accepted);
        assert!(!proven);
        assert_eq!(
            state.cancel(bound - 1, bound, DONE, 5, 5),
            Ok(Progress::Pending)
        );
        assert_eq!(
            state.cancel(bound, bound + 1, IDLE, 5, 5),
            Ok(Progress::Complete(bound + 1))
        );
        assert!(state.is_idle());
    }
}

#[test]
fn cancellation_rejects_nonempty_or_busy_after_bound() {
    let (mut state, _) = submit(100, 150, 4, Some(4));
    assert_eq!(
        state.cancel(361, 362, BUSY, 5, 5),
        Err(ProofError::NotStopped)
    );
    assert_eq!(state.cancel(363, 364, IDLE, 5, 5), Err(ProofError::Clock));
    assert_eq!(state.begin(), Err(ProofError::State));
}

#[test]
fn cancel_pending_or_no_submission_uses_fresh_anchor() {
    let (mut state, _) = submit(100, 102, 4, Some(2));
    assert_eq!(state.cancel(212, 213, IDLE, 5, 5), Ok(Progress::Pending));
    assert_eq!(
        state.cancel(213, 214, IDLE, 5, 5),
        Ok(Progress::Complete(214))
    );
    let mut idle = State::Idle(None);
    assert_eq!(idle.cancel(9, 10, IDLE, 5, 5), Ok(Progress::Complete(10)));
}

#[test]
fn clock_and_arithmetic_fail_closed() {
    let mut state = State::Idle(None);
    state.begin().unwrap();
    assert_eq!(state.record(2, 1, 4, Some(4), 4), Err(ProofError::Clock));
    assert_eq!(state.cancel(3, 4, IDLE, 5, 5), Err(ProofError::Clock));
    let mut state = State::Idle(None);
    state.begin().unwrap();
    assert_eq!(
        state.record(u64::MAX - 1, u64::MAX, 4, Some(4), 4),
        Err(ProofError::Clock)
    );
    let (mut state, _) = submit(100, 102, 4, Some(4));
    assert_eq!(state.nominal(101, 103, DONE, 5), Err(ProofError::Clock));
    let (mut state, _) = submit(100, 102, 4, Some(4));
    assert_eq!(state.nominal(110, 109, DONE, 5), Err(ProofError::Clock));
    let (mut state, _) = submit(100, 102, 4, Some(4));
    assert_eq!(
        state.nominal(u64::MAX, u64::MAX, DONE, 5),
        Err(ProofError::Clock)
    );
    let (mut state, _) = submit(100, 102, 4, Some(4));
    assert_eq!(
        state.cancel(110, 111, IDLE, u64::MAX, 5),
        Err(ProofError::Clock)
    );
}
