//! Internal velocity generator, datasheet chapter 14.
//! Speeds refer to the selected microstep resolution, not always 1/256.
use super::{microsteps, ConversionError, Ratio};

const SCALE: u128 = 1 << 24;
const MAX_CODE: u128 = 8_388_607;

/// Signed VACTUAL and exact magnitude of realized microsteps/second.
/// Direction is represented by the sign of code. Zero selects STEP input.
/// Only validated constructors can create a setting; arbitrary ratios cannot
/// be injected as speeds.
///
/// ```compile_fail
/// use rust_tmc2209::helpers::velocity::{decode, VelocitySetting};
/// let speed = decode(1, 1).unwrap().magnitude_microsteps_per_second();
/// let _ = VelocitySetting { code: 0, magnitude_microsteps_per_second: speed };
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VelocitySetting {
    code: i32,
    magnitude_microsteps_per_second: Ratio,
}

impl VelocitySetting {
    pub const fn code(self) -> i32 {
        self.code
    }

    pub const fn magnitude_microsteps_per_second(self) -> Ratio {
        self.magnitude_microsteps_per_second
    }
}

pub fn decode(code: i32, clock_hz: u32) -> Result<VelocitySetting, ConversionError> {
    if clock_hz == 0 {
        return Err(ConversionError::ZeroParameter);
    }
    if u128::from(code.unsigned_abs()) > MAX_CODE {
        return Err(ConversionError::OutOfRange);
    }
    Ok(VelocitySetting {
        code,
        magnitude_microsteps_per_second: Ratio::new(
            u128::from(code.unsigned_abs()) * u128::from(clock_hz),
            SCALE,
        ),
    })
}

/// Requested signed milli-microsteps/s, nearest representable code,
/// ties away from zero. Reject nonzero requests quantized to STEP mode.
pub fn from_milli_microsteps_per_second(
    speed: i64,
    clock_hz: u32,
) -> Result<VelocitySetting, ConversionError> {
    if clock_hz == 0 {
        return Err(ConversionError::ZeroParameter);
    }
    let magnitude = Ratio::new(
        u128::from(speed.unsigned_abs()) * SCALE,
        u128::from(clock_hz) * 1000,
    );
    encode_magnitude(magnitude, speed < 0, clock_hz)
}

fn encode_magnitude(
    magnitude: Ratio,
    negative: bool,
    clock_hz: u32,
) -> Result<VelocitySetting, ConversionError> {
    if magnitude.numerator() > MAX_CODE * magnitude.denominator() {
        return Err(ConversionError::AboveMaximum);
    }
    let rounded = magnitude.nearest();
    if rounded == 0 && magnitude.numerator() != 0 {
        return Err(ConversionError::BelowMinimum);
    }
    let code = i32::try_from(rounded).map_err(|_| ConversionError::AboveMaximum)?;
    decode(if negative { -code } else { code }, clock_hz)
}

/// Signed milli-RPM, full steps per revolution and selected microsteps.
pub fn from_milli_rpm(
    speed: i64,
    clock_hz: u32,
    fullsteps_per_revolution: u32,
    microsteps: u16,
) -> Result<VelocitySetting, ConversionError> {
    if clock_hz == 0 || fullsteps_per_revolution == 0 {
        return Err(ConversionError::ZeroParameter);
    }
    microsteps::to_mres(microsteps)?;
    let numerator = u128::from(speed.unsigned_abs())
        * u128::from(fullsteps_per_revolution)
        * u128::from(microsteps)
        * SCALE;
    let denominator = 60_000 * u128::from(clock_hz);
    encode_magnitude(Ratio::new(numerator, denominator), speed < 0, clock_hz)
}

pub fn magnitude_rpm(
    setting: VelocitySetting,
    fullsteps_per_revolution: u32,
    microsteps: u16,
) -> Result<Ratio, ConversionError> {
    if fullsteps_per_revolution == 0 {
        return Err(ConversionError::ZeroParameter);
    }
    microsteps::to_mres(microsteps)?;
    let speed = setting.magnitude_microsteps_per_second;
    Ok(Ratio::new(
        speed.numerator() * 60,
        speed.denominator() * u128::from(fullsteps_per_revolution) * u128::from(microsteps),
    ))
}
