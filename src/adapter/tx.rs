//! Pure TX proof decisions shared by the ESP adapter and host tests.
//! All physical bounds are prerequisites, not established by this module.

use crate::transport::{Progress, Tick};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProofError {
    State,
    Clock,
    Unproven,
    NotStopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Status {
    pub done: bool,
    pub idle: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Flight {
    latest_enqueue: Tick,
    bytes: usize,
    last: Tick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Idle(Option<Tick>),
    Pending(Flight, Option<Tick>),
    Unproven(Flight),
    Irrecoverable,
}

pub(crate) fn nominal_baud_valid(baud: u32, minimum: Tick, maximum: Tick) -> bool {
    let baud = Tick::from(baud);
    matches!(
        (minimum.checked_mul(baud), maximum.checked_mul(baud)),
        (Some(low), Some(high)) if low <= 1_000_000 && high >= 1_000_000
    )
}

impl State {
    pub(crate) const fn is_idle(self) -> bool {
        matches!(self, Self::Idle(_))
    }

    pub(crate) const fn end(self) -> Option<Tick> {
        match self {
            Self::Idle(end) | Self::Pending(_, end) => end,
            _ => None,
        }
    }

    // Mark possible hardware effects before the one and only HAL submission.
    pub(crate) fn begin(&mut self) -> Result<(), ProofError> {
        if !self.is_idle() {
            return Err(ProofError::State);
        }
        *self = Self::Irrecoverable;
        Ok(())
    }

    // S and F are truncated microseconds. One tick covers quantization;
    // any additional clock/MMIO uncertainty must be excluded by qualification.
    pub(crate) fn record(
        &mut self,
        start: Tick,
        finish: Tick,
        requested: usize,
        accepted: Option<usize>,
        min_bit: Tick,
    ) -> Result<bool, ProofError> {
        if *self != Self::Irrecoverable || !matches!(requested, 4 | 8) {
            return Err(ProofError::State);
        }
        let elapsed = finish
            .checked_sub(start)
            .and_then(|v| v.checked_add(1))
            .ok_or(ProofError::Clock)?;
        let latest_enqueue = finish.checked_add(1).ok_or(ProofError::Clock)?;
        let char_min = min_bit.checked_mul(10).ok_or(ProofError::Clock)?;
        let known = accepted.filter(|&n| n != 0 && n <= requested);
        let flight = Flight {
            latest_enqueue,
            bytes: known.unwrap_or(requested),
            last: finish,
        };
        let proven = known.is_some() && elapsed < char_min;
        *self = if proven {
            Self::Pending(flight, None)
        } else {
            Self::Unproven(flight)
        };
        Ok(proven)
    }

    fn clock_ok(&mut self, before: Tick, after: Tick, last: Tick) -> Result<(), ProofError> {
        if before < last || after < before {
            *self = Self::Irrecoverable;
            return Err(ProofError::Clock);
        }
        Ok(())
    }

    pub(crate) fn nominal(
        &mut self,
        before: Tick,
        after: Tick,
        status: Status,
        guard: Tick,
    ) -> Result<Progress<Tick>, ProofError> {
        match *self {
            Self::Idle(Some(end)) => {
                self.clock_ok(before, after, end)?;
                if !status.idle {
                    *self = Self::Irrecoverable;
                    return Err(ProofError::NotStopped);
                }
                Ok(Progress::Complete(end))
            }
            Self::Pending(mut flight, observed) => {
                self.clock_ok(before, after, flight.last)?;
                flight.last = after;
                if observed.is_some() && (!status.done || !status.idle) {
                    *self = Self::Unproven(flight);
                    return Err(ProofError::Unproven);
                }
                let end = match observed {
                    Some(end) => Some(end),
                    None if status.done && status.idle => {
                        match after.checked_add(1).and_then(|v| v.checked_add(guard)) {
                            Some(end) => Some(end),
                            None => {
                                *self = Self::Irrecoverable;
                                return Err(ProofError::Clock);
                            }
                        }
                    }
                    None => None,
                };
                if let Some(end) = end {
                    if before >= end && status.done && status.idle {
                        *self = Self::Idle(Some(end));
                        return Ok(Progress::Complete(end));
                    }
                }
                *self = Self::Pending(flight, end);
                Ok(Progress::Pending)
            }
            Self::Unproven(_) => Err(ProofError::Unproven),
            Self::Idle(None) => Err(ProofError::State),
            Self::Irrecoverable => Err(ProofError::Clock),
        }
    }

    // Independent cancellation proof: never consumes TX_DONE, never submits.
    // Requires continuous serializer progress in the reviewed hardware envelope.
    pub(crate) fn cancel(
        &mut self,
        before: Tick,
        after: Tick,
        status: Status,
        max_bit: Tick,
        guard: Tick,
    ) -> Result<Progress<Tick>, ProofError> {
        match *self {
            Self::Idle(end) => {
                self.clock_ok(before, after, end.unwrap_or(0))?;
                if !status.idle {
                    *self = Self::Irrecoverable;
                    return Err(ProofError::NotStopped);
                }
            }
            Self::Pending(mut flight, _) | Self::Unproven(mut flight) => {
                self.clock_ok(before, after, flight.last)?;
                flight.last = after;
                let bound = (flight.bytes as Tick)
                    .checked_mul(10)
                    .and_then(|bits| bits.checked_add(1))
                    .and_then(|bits| bits.checked_mul(max_bit))
                    .and_then(|duration| flight.latest_enqueue.checked_add(duration))
                    .and_then(|end| end.checked_add(guard));
                let Some(bound) = bound else {
                    *self = Self::Irrecoverable;
                    return Err(ProofError::Clock);
                };
                if before < bound {
                    *self = Self::Unproven(flight);
                    return Ok(Progress::Pending);
                }
                if !status.idle {
                    *self = Self::Irrecoverable;
                    return Err(ProofError::NotStopped);
                }
            }
            Self::Irrecoverable => return Err(ProofError::Clock),
        }
        *self = Self::Idle(Some(after));
        Ok(Progress::Complete(after))
    }
}
