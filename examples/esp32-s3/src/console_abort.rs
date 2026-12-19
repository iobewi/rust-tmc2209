//! Shared local inhibition and console activity detection.
use esp_hal::gpio::Output;
use rust_tmc2209::adapter::esp::{EspPort, RxError};

#[derive(Debug)]
pub(crate) enum AbortSignal {
    Activity,
    Fault(RxError),
}

pub(crate) fn check_abort(console: &EspPort<'_>) -> Result<(), AbortSignal> {
    match console.pending_rx() {
        Ok(0) => Ok(()),
        Ok(_) => Err(AbortSignal::Activity),
        Err(error) => Err(AbortSignal::Fault(error)),
    }
}

pub(crate) fn inhibit(enn: &mut Output<'_>, step: &mut Output<'_>, dir: &mut Output<'_>) {
    enn.set_high();
    step.set_low();
    dir.set_low();
}
