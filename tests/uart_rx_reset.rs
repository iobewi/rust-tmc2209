//! Executable specification of B6.1, NOT a production register driver.
//! DrainOnly remains selected. Each poll emits at most one action.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    CheckUpdate,
    Assert,
    RequestAssertUpdate,
    PollAssert,
    Deassert,
    RequestReleaseUpdate,
    PollRelease,
    Requalify(u64),
    Quiet,
    Faulted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Pending,
    AssertRxReset,
    RequestUpdate,
    DeassertRxReset,
    FreshProofRequired,
    Quiet,
    Faulted,
}

struct Observation {
    now: u64,
    cancelled: bool,
    tx_stopped: bool,
    scope_isolated: bool,
    overflow_recorded: bool,
    monitor_valid: bool,
    pre_reset_idle_proven: bool,
    update_pending: bool,
    fresh_idle_from: Option<u64>,
    empty_clean: bool,
}

impl Observation {
    fn at(now: u64) -> Self {
        Self {
            now,
            cancelled: true,
            tx_stopped: true,
            scope_isolated: true,
            overflow_recorded: true,
            monitor_valid: true,
            pre_reset_idle_proven: true,
            update_pending: false,
            fresh_idle_from: None,
            empty_clean: false,
        }
    }
}

struct ResetModel {
    state: State,
    last: u64,
    deadline: u64,
    remaining: u32,
}

impl ResetModel {
    fn new(start: u64, deadline: u64, polls: u32) -> Self {
        Self {
            state: State::CheckUpdate,
            last: start,
            deadline,
            remaining: polls,
        }
    }

    fn poll(&mut self, o: Observation) -> Action {
        match self.state {
            State::Quiet => return Action::Quiet,
            State::Faulted => return Action::Faulted,
            _ => {}
        }
        if self.remaining == 0
            || o.now < self.last
            || o.now >= self.deadline
            || !o.cancelled
            || !o.tx_stopped
            || !o.scope_isolated
            || !o.overflow_recorded
            || !o.monitor_valid
            || (!matches!(self.state, State::Requalify(_)) && !o.pre_reset_idle_proven)
        {
            self.state = State::Faulted;
            return Action::Faulted;
        }
        self.remaining -= 1;
        self.last = o.now;
        let (next, action) = match self.state {
            State::CheckUpdate if o.update_pending => (State::CheckUpdate, Action::Pending),
            State::CheckUpdate => (State::Assert, Action::Pending),
            State::Assert => (State::RequestAssertUpdate, Action::AssertRxReset),
            State::RequestAssertUpdate => (State::PollAssert, Action::RequestUpdate),
            State::PollAssert if o.update_pending => (State::PollAssert, Action::Pending),
            State::PollAssert => (State::Deassert, Action::Pending),
            State::Deassert => (State::RequestReleaseUpdate, Action::DeassertRxReset),
            State::RequestReleaseUpdate => (State::PollRelease, Action::RequestUpdate),
            State::PollRelease if o.update_pending => (State::PollRelease, Action::Pending),
            State::PollRelease => (State::Requalify(o.now), Action::FreshProofRequired),
            State::Requalify(released)
                if o.empty_clean
                    && o.fresh_idle_from
                        .is_some_and(|from| from >= released && from <= o.now) =>
            {
                (State::Quiet, Action::Quiet)
            }
            State::Requalify(released) => (State::Requalify(released), Action::Pending),
            State::Quiet | State::Faulted => unreachable!(),
        };
        self.state = next;
        action
    }
}

#[test]
fn reset_requires_each_update_and_new_idle_proof_after_release() {
    let mut m = ResetModel::new(0, 20, 20);
    let actions = [
        Action::Pending,
        Action::AssertRxReset,
        Action::RequestUpdate,
        Action::Pending,
        Action::DeassertRxReset,
        Action::RequestUpdate,
        Action::FreshProofRequired,
    ];
    for (n, expected) in actions.into_iter().enumerate() {
        assert_eq!(m.poll(Observation::at(n as u64)), expected);
    }
    let mut old = Observation::at(7);
    old.empty_clean = true;
    old.fresh_idle_from = Some(5);
    assert_eq!(m.poll(old), Action::Pending);
    let mut fresh = Observation::at(8);
    fresh.empty_clean = true;
    fresh.fresh_idle_from = Some(6);
    assert_eq!(m.poll(fresh), Action::Quiet);
}

#[test]
fn stuck_update_at_either_edge_exhausts_budget_without_more_writes() {
    for polls_before_stuck in [3, 6] {
        let mut m = ResetModel::new(0, 30, 10);
        for n in 0..polls_before_stuck {
            let _ = m.poll(Observation::at(n));
        }
        assert!(matches!(m.state, State::PollAssert | State::PollRelease));
        for n in polls_before_stuck..10 {
            let mut o = Observation::at(n);
            o.update_pending = true;
            assert_eq!(m.poll(o), Action::Pending);
        }
        assert_eq!(m.poll(Observation::at(10)), Action::Faulted);
        assert_eq!(m.poll(Observation::at(11)), Action::Faulted);
    }
}

#[test]
fn preexisting_update_or_deadline_never_causes_reset_write() {
    let mut m = ResetModel::new(0, 2, 10);
    for now in 0..2 {
        let mut o = Observation::at(now);
        o.update_pending = true;
        assert_eq!(m.poll(o), Action::Pending);
    }
    assert_eq!(m.poll(Observation::at(2)), Action::Faulted);
}

#[test]
fn invalid_gate_or_regressing_clock_fails_closed() {
    for field in 0..6 {
        let mut m = ResetModel::new(0, 10, 10);
        assert_eq!(m.poll(Observation::at(1)), Action::Pending);
        let mut o = Observation::at(2);
        match field {
            0 => o.cancelled = false,
            1 => o.tx_stopped = false,
            2 => o.scope_isolated = false,
            3 => o.overflow_recorded = false,
            4 => o.monitor_valid = false,
            _ => o.pre_reset_idle_proven = false,
        }
        assert_eq!(m.poll(o), Action::Faulted);
        assert_eq!(m.poll(Observation::at(3)), Action::Faulted);
    }
    let mut m = ResetModel::new(2, 10, 10);
    assert_eq!(m.poll(Observation::at(1)), Action::Faulted);
}
