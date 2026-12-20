//! Bounded RX decisions shared by the ESP adapter and host fault model.

/// Sticky UART receive faults. Multiple flags can be set together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RxFaults {
    pub overflow: bool,
    pub framing: bool,
    pub parity: bool,
    pub glitch: bool,
    pub break_detected: bool,
}

impl RxFaults {
    pub const fn any(self) -> bool {
        self.overflow || self.framing || self.parity || self.glitch || self.break_detected
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RxError {
    Faults(RxFaults),
    InvalidCount(usize),
    ChangedFaults(RxFaults),
    UnexpectedData,
    ResetState,
    ResetClock,
}

// A private register-operation seam, not a second UART transport.
pub(crate) trait RxIo {
    fn faults(&self) -> RxFaults;
    fn count(&self) -> usize;
    fn pop(&mut self) -> u8;
    fn clear(&mut self, faults: RxFaults);
}

fn checked_count(io: &impl RxIo) -> Result<usize, RxError> {
    let count = io.count();
    if count > 128 {
        return Err(RxError::InvalidCount(count));
    }
    Ok(count)
}

fn clean(io: &impl RxIo) -> Result<(), RxError> {
    let faults = io.faults();
    if faults.any() {
        return Err(RxError::Faults(faults));
    }
    Ok(())
}

pub(crate) fn pending(io: &impl RxIo) -> Result<usize, RxError> {
    clean(io)?;
    let count = checked_count(io)?;
    clean(io)?;
    Ok(count)
}

pub(crate) fn read(io: &mut impl RxIo, buffer: &mut [u8]) -> Result<usize, RxError> {
    let count = pending(io)?.min(buffer.len());
    for byte in &mut buffer[..count] {
        *byte = io.pop();
    }
    clean(io)?;
    Ok(count)
}

fn unchanged(io: &impl RxIo, expected: RxFaults) -> Result<(), RxError> {
    let faults = io.faults();
    if faults != expected {
        return Err(RxError::ChangedFaults(faults));
    }
    Ok(())
}

// Only called after external quiescence has been established.
pub(crate) fn discard(io: &mut impl RxIo, expected: RxFaults) -> Result<usize, RxError> {
    unchanged(io, expected)?;
    let count = checked_count(io)?;
    unchanged(io, expected)?;
    for _ in 0..count {
        let _ = io.pop();
    }
    unchanged(io, expected)?;
    Ok(count)
}

// Caller must hold a continuous idle proof through this operation.
// Clear only recorded bits, once, and never retry W1C to force success.
pub(crate) fn close(io: &mut impl RxIo, expected: RxFaults) -> Result<(), RxError> {
    unchanged(io, expected)?;
    if checked_count(io)? != 0 {
        return Err(RxError::UnexpectedData);
    }
    unchanged(io, expected)?;
    if expected.any() {
        io.clear(expected);
    }
    if pending(io)? != 0 {
        return Err(RxError::UnexpectedData);
    }
    Ok(())
}

/// Checked absolute boundary shared by motor recovery and the host model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DrainBoundaryError {
    State,
    Clock,
}

pub(crate) fn drain_ready(
    now: u64,
    idle_through: u64,
    delivery: u64,
    gpio_guard: u64,
    through: u64,
) -> Result<bool, DrainBoundaryError> {
    if idle_through
        .checked_add(delivery)
        .ok_or(DrainBoundaryError::Clock)?
        != through
    {
        return Err(DrainBoundaryError::State);
    }
    let guard_through = idle_through
        .checked_add(gpio_guard)
        .ok_or(DrainBoundaryError::Clock)?;
    Ok(now >= through.max(guard_through))
}

// RX reset is a separate capability: console and raw snapshots never call it.
pub(crate) trait RxResetIo: RxIo {
    fn update_pending(&self) -> bool;
    fn reset_asserted(&self) -> bool;
    fn set_rx_reset(&mut self, asserted: bool);
    fn request_update(&mut self);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Reset {
    #[default]
    Check,
    Assert,
    AssertUpdate,
    WaitAssert,
    Release,
    ReleaseUpdate,
    WaitRelease,
    Released,
    Requalify(u64),
    Done,
    Faulted,
}

fn no_new_faults(io: &impl RxIo, expected: RxFaults) -> Result<RxFaults, RxError> {
    let actual = io.faults();
    if (actual.overflow && !expected.overflow)
        || (actual.framing && !expected.framing)
        || (actual.parity && !expected.parity)
        || (actual.glitch && !expected.glitch)
        || (actual.break_detected && !expected.break_detected)
    {
        return Err(RxError::ChangedFaults(actual));
    }
    Ok(actual)
}

impl Reset {
    // Caller holds uninterrupted independent idle evidence and the existing
    // recovery deadline/poll budget. No spin or second reset attempt here.
    pub(crate) fn poll(
        &mut self,
        io: &mut impl RxResetIo,
        expected: RxFaults,
        now: u64,
        fresh_window: u64,
    ) -> Result<bool, RxError> {
        let state = *self;
        *self = Self::Faulted;
        if !expected.overflow {
            return Err(RxError::ResetState);
        }
        let _ = no_new_faults(io, expected)?;
        *self = match state {
            Self::Check if io.update_pending() => Self::Check,
            Self::Check if !io.reset_asserted() => {
                unchanged(io, expected)?;
                Self::Assert
            }
            Self::Assert if !io.update_pending() && !io.reset_asserted() => {
                unchanged(io, expected)?;
                io.set_rx_reset(true);
                Self::AssertUpdate
            }
            Self::AssertUpdate if !io.update_pending() && io.reset_asserted() => {
                io.request_update();
                Self::WaitAssert
            }
            Self::WaitAssert if io.update_pending() => Self::WaitAssert,
            Self::WaitAssert if io.reset_asserted() => Self::Release,
            Self::Release if !io.update_pending() && io.reset_asserted() => {
                io.set_rx_reset(false);
                Self::ReleaseUpdate
            }
            Self::ReleaseUpdate if !io.update_pending() && !io.reset_asserted() => {
                io.request_update();
                Self::WaitRelease
            }
            Self::WaitRelease if io.update_pending() => Self::WaitRelease,
            Self::WaitRelease if !io.reset_asserted() => Self::Released,
            Self::Released if !io.update_pending() && !io.reset_asserted() => {
                // A new clock observation strictly after acknowledgement.
                Self::Requalify(now.checked_add(fresh_window).ok_or(RxError::ResetClock)?)
            }
            Self::Requalify(through) if !io.update_pending() && !io.reset_asserted() => {
                if now < through {
                    Self::Requalify(through)
                } else {
                    // Reset may have cleared recorded flags by itself.
                    // Never clear a newly observed/unrecorded fault.
                    let remaining = no_new_faults(io, expected)?;
                    close(io, remaining)?;
                    Self::Done
                }
            }
            _ => return Err(RxError::ResetState),
        };
        Ok(*self == Self::Done)
    }
}
