//! Clock-derived delays and 1/256 microstep thresholds (chapter 5).
use super::{microsteps, ConversionError, Ratio};

const DELAY_CLOCKS: u128 = 1 << 18;
pub const MAX_TSTEP: u32 = (1 << 20) - 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DelaySetting {
    pub code: u8,
    pub microseconds: Ratio,
}

fn delay(code: u8, clock_hz: u32, max: u8) -> Result<DelaySetting, ConversionError> {
    if clock_hz == 0 {
        return Err(ConversionError::ZeroParameter);
    }
    if code > max {
        return Err(ConversionError::OutOfRange);
    }
    Ok(DelaySetting {
        code,
        microseconds: Ratio::new(
            u128::from(code) * DELAY_CLOCKS * 1_000_000,
            u128::from(clock_hz),
        ),
    })
}

fn delay_at_least(
    microseconds: u64,
    clock_hz: u32,
    max: u8,
) -> Result<DelaySetting, ConversionError> {
    if clock_hz == 0 {
        return Err(ConversionError::ZeroParameter);
    }
    let code = (u128::from(microseconds) * u128::from(clock_hz)).div_ceil(DELAY_CLOCKS * 1_000_000);
    if code > u128::from(max) {
        return Err(ConversionError::AboveMaximum);
    }
    delay(
        u8::try_from(code).map_err(|_| ConversionError::AboveMaximum)?,
        clock_hz,
        max,
    )
}

pub fn powerdown(code: u8, clock_hz: u32) -> Result<DelaySetting, ConversionError> {
    delay(code, clock_hz, 255)
}

/// Minimum requested delay; automatic StealthChop tuning requires code >= 2,
/// a configuration constraint not implicitly imposed by this pure converter.
pub fn powerdown_at_least(
    microseconds: u64,
    clock_hz: u32,
) -> Result<DelaySetting, ConversionError> {
    delay_at_least(microseconds, clock_hz, 255)
}

pub fn hold_delay(code: u8, clock_hz: u32) -> Result<DelaySetting, ConversionError> {
    delay(code, clock_hz, 15)
}

pub fn hold_delay_at_least(
    microseconds: u64,
    clock_hz: u32,
) -> Result<DelaySetting, ConversionError> {
    delay_at_least(microseconds, clock_hz, 15)
}

/// Total nominal reduction duration, excluding TPOWERDOWN.
pub fn hold_reduction(
    code: u8,
    run: u8,
    hold: u8,
    clock_hz: u32,
) -> Result<Ratio, ConversionError> {
    if run > 31 || hold > run {
        return Err(ConversionError::OutOfRange);
    }
    let delay = hold_delay(code, clock_hz)?.microseconds;
    Ok(Ratio::new(
        delay.numerator() * u128::from(run - hold),
        delay.denominator(),
    ))
}

/// Measured TSTEP model: distinguish standstill/overflow from a finite count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepTime {
    Count(u32),
    Saturated,
}

/// Input frequency in milli-microstep events/s at selected resolution.
/// For STEP/DIR with DEDGE=0 this equals the full pulse-cycle frequency;
/// with DEDGE=1 each rising and falling edge is an event (twice the cycle
/// frequency). VACTUAL speeds refer to internal microstep events directly.
/// Floor to whole clocks, saturate at the documented standstill code.
pub fn step_time(
    step_millihz: u64,
    clock_hz: u32,
    microsteps: u16,
) -> Result<StepTime, ConversionError> {
    let count = step_count(step_millihz, clock_hz, microsteps)?;
    if count >= u128::from(MAX_TSTEP) {
        Ok(StepTime::Saturated)
    } else {
        Ok(StepTime::Count(
            u32::try_from(count).map_err(|_| ConversionError::OutOfRange)?,
        ))
    }
}

fn step_count(step_millihz: u64, clock_hz: u32, microsteps: u16) -> Result<u128, ConversionError> {
    if clock_hz == 0 {
        return Err(ConversionError::ZeroParameter);
    }
    microsteps::to_mres(microsteps)?;
    if step_millihz == 0 {
        return Ok(u128::from(MAX_TSTEP));
    }
    Ok(u128::from(clock_hz) * 1000 * u128::from(microsteps) / (u128::from(step_millihz) * 256))
}

/// Nonzero threshold code, floor rounding. The resulting nominal switching
/// frequency is at least the requested frequency (ignoring hysteresis).
/// TPWMTHRS and TCOOLTHRS govern different comparisons against TSTEP;
/// the caller must select a rounding policy appropriate to the desired
/// operating region. This helper implements floor in count space only.
/// Never accidentally disable a
/// threshold or silently saturate an unrepresentable finite speed.
/// The maximum threshold code is representable, but a saturated TSTEP
/// (standstill or overflow) can also satisfy the nominal TCOOLTHRS comparison.
/// This helper does not establish a valid StallGuard/CoolStep operating speed.
pub fn threshold(
    step_millihz: u64,
    clock_hz: u32,
    microsteps: u16,
) -> Result<u32, ConversionError> {
    if step_millihz == 0 {
        return Err(ConversionError::Disabled);
    }
    let count = step_count(step_millihz, clock_hz, microsteps)?;
    if count == 0 {
        return Err(ConversionError::BelowMinimum);
    }
    if count > u128::from(MAX_TSTEP) {
        return Err(ConversionError::AboveMaximum);
    }
    u32::try_from(count).map_err(|_| ConversionError::AboveMaximum)
}

/// Nominal switching microstep-event frequency, Hz, before hysteresis.
/// Datasheet p. 28 gives the lower TSTEP comparison as (code * 15/16) - 1;
/// this corresponds to the higher switching velocity. No hysteresis
/// correction or hardware integer rounding is applied by this helper.
pub fn threshold_step_hz(
    code: u32,
    clock_hz: u32,
    microsteps: u16,
) -> Result<Ratio, ConversionError> {
    if clock_hz == 0 {
        return Err(ConversionError::ZeroParameter);
    }
    microsteps::to_mres(microsteps)?;
    if code == 0 {
        return Err(ConversionError::Disabled);
    }
    if code > MAX_TSTEP {
        return Err(ConversionError::OutOfRange);
    }
    Ok(Ratio::new(
        u128::from(clock_hz) * u128::from(microsteps),
        u128::from(code) * 256,
    ))
}
