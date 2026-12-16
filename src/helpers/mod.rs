//! Pure integer physical conversions. No UART or board-specific defaults.
pub mod current;
pub mod microsteps;
pub mod timing;
pub mod velocity;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConversionError {
    ZeroParameter,
    OutOfRange,
    BelowMinimum,
    AboveMaximum,
    Disabled,
}

/// Exact nonnegative rational in the units documented by its producer.
/// Constructed only by the helpers with proven positive denominators.
/// Equality compares the stored numerator and denominator, not numerical
/// equivalence of differently represented fractions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ratio {
    numerator: u128,
    denominator: u128,
}

impl Ratio {
    const fn new(numerator: u128, denominator: u128) -> Self {
        Self {
            numerator,
            denominator,
        }
    }

    pub const fn numerator(self) -> u128 {
        self.numerator
    }

    pub const fn denominator(self) -> u128 {
        self.denominator
    }

    pub const fn floor(self) -> u128 {
        self.numerator / self.denominator
    }

    pub const fn ceil(self) -> u128 {
        self.numerator.div_ceil(self.denominator)
    }

    /// Nearest integer, ties upward, without doubling the numerator.
    pub const fn nearest(self) -> u128 {
        let q = self.floor();
        let r = self.numerator % self.denominator;
        if r >= self.denominator.div_ceil(2) {
            q + 1
        } else {
            q
        }
    }
}
