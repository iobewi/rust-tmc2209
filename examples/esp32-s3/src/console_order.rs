//! Shared sequencing and bounded gate preparation, independent of hardware.

/// All completion/cleanup/report work happens only after local inhibition.
pub(crate) fn inhibit_then<T>(inhibit: impl FnOnce(), after: impl FnOnce() -> T) -> T {
    inhibit();
    after()
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum GateStartError<E> {
    Receive(E),
    NotEmpty,
}

/// Drop stale input before creating a new command gate. A sticky RX error
/// or a queue that cannot be drained within the bound prevents gate creation.
pub(crate) fn prepare_gate<T, E>(
    mut snapshot: impl FnMut(&mut [u8]) -> Result<usize, E>,
    fresh: impl FnOnce() -> T,
) -> Result<T, GateStartError<E>> {
    let mut discard = [0; 32];
    for _ in 0..32 {
        if snapshot(&mut discard).map_err(GateStartError::Receive)? == 0 {
            return Ok(fresh());
        }
    }
    Err(GateStartError::NotEmpty)
}
