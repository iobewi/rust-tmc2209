//! Pure timing decisions for staged ESP echo capture.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Capture {
    Collecting,
    Complete,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Plan {
    Wait,
    Collect,
    Finalize,
    Missed,
}

impl Capture {
    /// None denotes arithmetic failure, never an available window.
    pub(super) fn plan(
        self,
        now: u64,
        end: Option<u64>,
        delivery: u64,
        cutoff: u64,
        snapshot: u64,
        ready: bool,
    ) -> Option<Plan> {
        if self != Self::Collecting {
            return Some(Plan::Wait);
        }
        if now.checked_add(snapshot)? >= cutoff {
            return Some(Plan::Missed);
        }
        if let Some(end) = end {
            if now >= end.checked_add(delivery)? {
                return Some(Plan::Finalize);
            }
        }
        Some(if ready { Plan::Collect } else { Plan::Wait })
    }
}

/// A snapshot ending on the cutoff is already ambiguous.
pub(super) fn snapshot_valid(before: u64, after: u64, cutoff: u64, snapshot: u64) -> bool {
    after < cutoff
        && after
            .checked_sub(before)
            .is_some_and(|elapsed| elapsed <= snapshot)
}
