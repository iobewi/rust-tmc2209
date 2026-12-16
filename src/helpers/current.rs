//! External sense-resistor current model, datasheet chapter 9.
//! Nominal estimates only; no thermal, board-current or motor safety rating.
//! Internal MOSFET RDSon sensing with RREF is not supported.
use super::{ConversionError, Ratio};

/// Full-scale nominal sense comparator voltage, not the logic level of VSENSE.
/// High = 325 mV (VSENSE=0, VSR(TL)); Low = 180 mV (VSENSE=1, VSR(TH)).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Vsense {
    /// CHOPCONF.VSENSE=0, nominal 325 mV.
    High,
    /// CHOPCONF.VSENSE=1, nominal 180 mV.
    Low,
}

impl Vsense {
    /// Decode the CHOPCONF.VSENSE field, not the full register word.
    pub const fn from_bit(bit: u8) -> Result<Self, ConversionError> {
        match bit {
            0 => Ok(Self::High),
            1 => Ok(Self::Low),
            _ => Err(ConversionError::OutOfRange),
        }
    }

    /// Value to write to CHOPCONF.VSENSE.
    pub const fn bit(self) -> u8 {
        match self {
            Self::High => 0,
            Self::Low => 1,
        }
    }

    pub const fn microvolts(self) -> u32 {
        match self {
            Self::High => 325_000,
            Self::Low => 180_000,
        }
    }
}

/// Internal voltage reference or externally supplied analog reference.
/// Analog input is modeled in the nominal range 0..2.5 V.
/// Below 0.5 V is discouraged by the datasheet; accepting such a value
/// is a mathematical estimate only, not a recommended operating point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reference {
    Internal,
    AnalogMicrovolts(u32),
}

/// Model with external sense resistor, in micro-ohms (excludes the
/// datasheet's additive 20 milliohm internal resistance).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CurrentModel {
    sense_microohms: u32,
    vsense: Vsense,
    reference: Reference,
}

/// Exact model peak current in microamps. RMS bounds use a rational
/// enclosure of sqrt(2), not a rounded floating-point constant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CurrentEstimate {
    pub peak_microamps: Ratio,
    pub rms_lower_microamps: Ratio,
    pub rms_upper_microamps: Ratio,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CurrentSetting {
    pub code: u8,
    pub estimate: CurrentEstimate,
}

impl CurrentModel {
    pub fn new(
        sense_microohms: u32,
        vsense: Vsense,
        reference: Reference,
    ) -> Result<Self, ConversionError> {
        if sense_microohms == 0 {
            return Err(ConversionError::ZeroParameter);
        }
        if let Reference::AnalogMicrovolts(value) = reference {
            if value > 2_500_000 {
                return Err(ConversionError::OutOfRange);
            }
        }
        Ok(Self {
            sense_microohms,
            vsense,
            reference,
        })
    }

    pub fn estimate(self, code: u8) -> Result<CurrentEstimate, ConversionError> {
        if code > 31 {
            return Err(ConversionError::OutOfRange);
        }
        let reference = match self.reference {
            Reference::Internal => 2_500_000,
            Reference::AnalogMicrovolts(value) => value,
        };
        let numerator = (u128::from(code) + 1)
            * u128::from(self.vsense.microvolts())
            * u128::from(reference)
            * 1_000_000;
        let denominator = 32 * (u128::from(self.sense_microohms) + 20_000) * 2_500_000;
        // 1.414213562373095048 < sqrt(2) < 1.414213562373095049.
        let lower = Ratio::new(
            numerator * 1_000_000_000_000_000_000,
            denominator * 1_414_213_562_373_095_049,
        );
        let upper = Ratio::new(
            numerator * 1_000_000_000_000_000_000,
            denominator * 1_414_213_562_373_095_048,
        );
        Ok(CurrentEstimate {
            peak_microamps: Ratio::new(numerator, denominator),
            rms_lower_microamps: lower,
            rms_upper_microamps: upper,
        })
    }

    /// Highest code whose conservative nominal RMS upper bound is <= limit.
    /// No implicit saturation above the full-scale model range.
    /// The lower RMS enclosure certifies the upper endpoint of the allowed
    /// integer limit domain; code selection uses the upper RMS enclosure.
    /// This is deliberately conservative if an enclosure straddles an integer.
    /// CS=0 is 1/32 full scale, not a shutdown command.
    pub fn rms_limit(self, limit_microamps: u32) -> Result<CurrentSetting, ConversionError> {
        if u128::from(limit_microamps) > self.estimate(31)?.rms_lower_microamps.floor() {
            return Err(ConversionError::AboveMaximum);
        }
        for code in (0..=31).rev() {
            let estimate = self.estimate(code)?;
            if estimate.rms_upper_microamps.ceil() <= u128::from(limit_microamps) {
                return Ok(CurrentSetting { code, estimate });
            }
        }
        Err(ConversionError::BelowMinimum)
    }

    /// Highest code not exceeding the requested nominal peak limit.
    /// Reject integer limits above the exact full-scale peak current.
    pub fn peak_limit(self, limit_microamps: u32) -> Result<CurrentSetting, ConversionError> {
        if u128::from(limit_microamps) > self.estimate(31)?.peak_microamps.floor() {
            return Err(ConversionError::AboveMaximum);
        }
        for code in (0..=31).rev() {
            let estimate = self.estimate(code)?;
            if estimate.peak_microamps.ceil() <= u128::from(limit_microamps) {
                return Ok(CurrentSetting { code, estimate });
            }
        }
        Err(ConversionError::BelowMinimum)
    }
}
