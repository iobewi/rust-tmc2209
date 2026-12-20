//! Application-only sequencing for the one-shot basic example.
//! No action here proves physical standstill, tuning, or a safety cutoff.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Continue,
    Enable,
    WaitMillisecond,
    CheckStationary(usize),
    Run(usize),
    Inhibit,
    Clear(usize),
}

// Datasheet p. 38–39: >130 ms nominal stationary AT1 interval.
// A 200 ms software dwell provides margin but is not a tuning-success flag.
pub const STATIONARY_MS: usize = 200;

pub fn execute<E>(
    authorized: bool,
    mut action: impl FnMut(Action) -> Result<bool, E>,
) -> Result<bool, E> {
    if !authorized || !action(Action::Continue)? {
        return Ok(false);
    }
    let outcome = (|| {
        if !action(Action::Enable)? {
            return Ok(false);
        }
        for _ in 0..STATIONARY_MS {
            if !action(Action::Continue)? || !action(Action::WaitMillisecond)? {
                return Ok(false);
            }
        }
        for node in 0..2 {
            if !action(Action::Continue)? || !action(Action::CheckStationary(node))? {
                return Ok(false);
            }
        }
        for node in 0..2 {
            if !action(Action::Continue)? || !action(Action::Run(node))? {
                return Ok(false);
            }
        }
        for _ in 0..2_000 {
            if !action(Action::Continue)? || !action(Action::WaitMillisecond)? {
                return Ok(false);
            }
        }
        Ok(true)
    })();

    // GPIO inhibition is infallible in the basic adapter. Never clear or
    // retry UART commands before this action, including on uncertain writes.
    action(Action::Inhibit)?;
    let completed = outcome?;
    for node in 0..2 {
        action(Action::Clear(node))?;
    }
    Ok(completed)
}

/// Necessary register indications, not sufficient physical AT1 evidence.
/// PWM_SCALE_AUTO=0 is the integer form of the p. 35 convergence condition.
pub fn stationary_indications(
    raw: rust_tmc2209::diagnostics::RawDiagnostics,
    address: rust_tmc2209::address::Address,
    run_code: u8,
) -> bool {
    let driver = raw.driver_status();
    let before = raw.global_before();
    let after = raw.global_after();
    raw.pins.version() == 0x21
        && (raw.pins.ms1() | (raw.pins.ms2() << 1)) == u32::from(address.get())
        && raw.pins.enn() == 0
        && raw.pins.step() == 0
        && raw.pins.dir() == 0
        && raw.pins.spread_en() == 0
        && driver.standstill
        && driver.stealthchop
        && driver.current_scale_code == u32::from(run_code)
        && raw.pwm_status().scale_auto == 0
        && !driver.fault_indicated()
        && !driver.overtemperature_warning
        && !before.reset
        && !before.driver_error
        && !before.charge_pump_undervoltage
        && !after.reset
        && !after.driver_error
        && !after.charge_pump_undervoltage
}
