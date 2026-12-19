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
