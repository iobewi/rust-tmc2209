//! MRES encoding (not a claim about the active pin-selected resolution).
use super::ConversionError;

pub fn from_mres(code: u8) -> Result<u16, ConversionError> {
    if code > 8 {
        return Err(ConversionError::OutOfRange);
    }
    Ok(256 >> code)
}

pub fn to_mres(microsteps: u16) -> Result<u8, ConversionError> {
    for code in 0..=8 {
        if from_mres(code)? == microsteps {
            return Ok(code);
        }
    }
    Err(ConversionError::OutOfRange)
}
