//! Fixed-length UART request encoding (datasheet section 4.1).

use crate::{address::Address, crc::crc8};

/// A seven-bit wire register address, not a register access permission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegisterAddress(u8);

/// Invalid register address or prohibited ordinary write.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EncodeError {
    InvalidRegister(u8),
    OtpProgrammingExcluded,
}

impl RegisterAddress {
    pub const fn new(value: u8) -> Result<Self, EncodeError> {
        if value <= 0x7f {
            Ok(Self(value))
        } else {
            Err(EncodeError::InvalidRegister(value))
        }
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

/// Encode a read request. Register-specific permissions are not yet modeled.
pub fn read_request(slave: Address, register: RegisterAddress) -> [u8; 4] {
    let mut frame = [0x05, slave.get(), register.get(), 0];
    frame[3] = crc8(&frame[..3]);
    frame
}

/// Encode a write request, excluding OTP_PROG (0x04).
/// No hardware access occurs; register-specific permissions and masks
/// other than the OTP exclusion are deferred to the register layer.
pub fn write_request(
    slave: Address,
    register: RegisterAddress,
    value: u32,
) -> Result<[u8; 8], EncodeError> {
    if register.get() == 0x04 {
        return Err(EncodeError::OtpProgrammingExcluded);
    }
    let [a, b, c, d] = value.to_be_bytes();
    let mut frame = [0x05, slave.get(), register.get() | 0x80, a, b, c, d, 0];
    frame[7] = crc8(&frame[..7]);
    Ok(frame)
}
