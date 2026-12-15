//! Validated UART slave addresses.

/// A hardware-selected slave address (MS2:MS1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Address(u8);

/// The input is outside the four supported slave addresses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidAddress(pub u8);

impl Address {
    /// Validate without masking or truncation.
    pub const fn new(value: u8) -> Result<Self, InvalidAddress> {
        if value <= 3 {
            Ok(Self(value))
        } else {
            Err(InvalidAddress(value))
        }
    }

    /// Return the wire address.
    pub const fn get(self) -> u8 {
        self.0
    }
}
