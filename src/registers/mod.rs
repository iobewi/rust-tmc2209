//! Pure register representation, TMC2209 Rev. 1.09, chapter 5.
//! No bus access. Read observations retain raw bits; writes are validated.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    ReadOnly,
    WriteOnly,
    ReadWrite,
    WriteOneToClear,
    Excluded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reset {
    Fixed(u32),
    Otp,
    /// Fixed bits plus OTP-derived bits, with explicit detailed reset evidence.
    MixedOtp,
    /// Reset flag asserted, other status bits may change with hardware state.
    ResetFlag,
    Live,
    Excluded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Field {
    pub name: &'static str,
    pub shift: u8,
    pub width: u8,
    pub min: i32,
    pub max: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Descriptor {
    pub name: &'static str,
    pub address: u8,
    pub access: Access,
    pub defined_mask: u32,
    pub write_mask: u32,
    pub reset: Reset,
    pub fields: &'static [Field],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegisterError {
    ReservedOrForbiddenBits,
    FieldRange,
    FieldCombination,
}

fn signed(raw: u32, width: u8) -> i32 {
    let sign = 1u32 << (width - 1);
    (raw ^ sign) as i32 - sign as i32
}

/// Register 0x00.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Gconf(u32);

impl Gconf {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Gconf",
        address: 0x00,
        access: Access::ReadWrite,
        defined_mask: 0x000003ff,
        write_mask: 0x000001ff,
        reset: Reset::MixedOtp,
        fields: &[
            Field {
                name: "i_scale_analog",
                shift: 0,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "internal_rsense",
                shift: 1,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "en_spreadcycle",
                shift: 2,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "shaft",
                shift: 3,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "index_otpw",
                shift: 4,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "index_step",
                shift: 5,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "pdn_disable",
                shift: 6,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "mstep_reg_select",
                shift: 7,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "multistep_filt",
                shift: 8,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "test_mode",
                shift: 9,
                width: 1,
                min: 0,
                max: 0,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn i_scale_analog(self) -> u32 {
        self.0 & 0x00000001
    }
    pub const fn internal_rsense(self) -> u32 {
        (self.0 >> 1) & 0x00000001
    }
    pub const fn en_spreadcycle(self) -> u32 {
        (self.0 >> 2) & 0x00000001
    }
    pub const fn shaft(self) -> u32 {
        (self.0 >> 3) & 0x00000001
    }
    pub const fn index_otpw(self) -> u32 {
        (self.0 >> 4) & 0x00000001
    }
    pub const fn index_step(self) -> u32 {
        (self.0 >> 5) & 0x00000001
    }
    pub const fn pdn_disable(self) -> u32 {
        (self.0 >> 6) & 0x00000001
    }
    pub const fn mstep_reg_select(self) -> u32 {
        (self.0 >> 7) & 0x00000001
    }
    pub const fn multistep_filt(self) -> u32 {
        (self.0 >> 8) & 0x00000001
    }
    pub const fn test_mode(self) -> u32 {
        (self.0 >> 9) & 0x00000001
    }
    pub fn with_i_scale_analog(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00000001) | bits)
    }
    pub fn with_internal_rsense(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00000002) | (bits << 1))
    }
    pub fn with_en_spreadcycle(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00000004) | (bits << 2))
    }
    pub fn with_shaft(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00000008) | (bits << 3))
    }
    pub fn with_index_otpw(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00000010) | (bits << 4))
    }
    pub fn with_index_step(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00000020) | (bits << 5))
    }
    pub fn with_pdn_disable(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00000040) | (bits << 6))
    }
    pub fn with_mstep_reg_select(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00000080) | (bits << 7))
    }
    pub fn with_multistep_filt(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00000100) | (bits << 8))
    }
}

/// Register 0x01.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Gstat(u32);

impl Gstat {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Gstat",
        address: 0x01,
        access: Access::WriteOneToClear,
        defined_mask: 0x00000007,
        write_mask: 0x00000003,
        reset: Reset::ResetFlag,
        fields: &[
            Field {
                name: "reset",
                shift: 0,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "drv_err",
                shift: 1,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "uv_cp",
                shift: 2,
                width: 1,
                min: 0,
                max: 1,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn reset(self) -> u32 {
        self.0 & 0x00000001
    }
    pub const fn drv_err(self) -> u32 {
        (self.0 >> 1) & 0x00000001
    }
    pub const fn uv_cp(self) -> u32 {
        (self.0 >> 2) & 0x00000001
    }
}

/// Register 0x02.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ifcnt(u32);

impl Ifcnt {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Ifcnt",
        address: 0x02,
        access: Access::ReadOnly,
        defined_mask: 0x000000ff,
        write_mask: 0x00000000,
        reset: Reset::Fixed(0),
        fields: &[Field {
            name: "count",
            shift: 0,
            width: 8,
            min: 0,
            max: 255,
        }],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn count(self) -> u32 {
        self.0 & 0x000000ff
    }
}

/// Register 0x03.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Nodeconf(u32);

impl Nodeconf {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Nodeconf",
        address: 0x03,
        access: Access::WriteOnly,
        defined_mask: 0x00000f00,
        write_mask: 0x00000f00,
        reset: Reset::Fixed(0),
        fields: &[Field {
            name: "senddelay",
            shift: 8,
            width: 4,
            min: 0,
            max: 15,
        }],
    };
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn senddelay(self) -> u32 {
        (self.0 >> 8) & 0x0000000f
    }
    pub fn with_senddelay(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=15).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000000f;
        Self::from_write((self.0 & !0x00000f00) | (bits << 8))
    }
}

/// Register 0x04.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OtpProg;

impl OtpProg {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "OtpProg",
        address: 0x04,
        access: Access::Excluded,
        defined_mask: 0x0000ff37,
        write_mask: 0x00000000,
        reset: Reset::Excluded,
        fields: &[
            Field {
                name: "otpbit",
                shift: 0,
                width: 3,
                min: 0,
                max: 7,
            },
            Field {
                name: "otpbyte",
                shift: 4,
                width: 2,
                min: 0,
                max: 2,
            },
            Field {
                name: "otpmagic",
                shift: 8,
                width: 8,
                min: 0,
                max: 255,
            },
        ],
    };
}

/// Register 0x05.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OtpRead(u32);

impl OtpRead {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "OtpRead",
        address: 0x05,
        access: Access::ReadOnly,
        defined_mask: 0x00ffffff,
        write_mask: 0x00000000,
        reset: Reset::Otp,
        fields: &[
            Field {
                name: "otp0",
                shift: 0,
                width: 8,
                min: 0,
                max: 255,
            },
            Field {
                name: "otp1",
                shift: 8,
                width: 8,
                min: 0,
                max: 255,
            },
            Field {
                name: "otp2",
                shift: 16,
                width: 8,
                min: 0,
                max: 255,
            },
            Field {
                name: "fclktrim",
                shift: 0,
                width: 5,
                min: 0,
                max: 31,
            },
            Field {
                name: "ottrim",
                shift: 5,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "internal_rsense",
                shift: 6,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "tbl",
                shift: 7,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "mode_dependent",
                shift: 8,
                width: 9,
                min: 0,
                max: 511,
            },
            Field {
                name: "pwm_reg",
                shift: 17,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "pwm_freq",
                shift: 18,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "iholddelay",
                shift: 19,
                width: 2,
                min: 0,
                max: 3,
            },
            Field {
                name: "ihold",
                shift: 21,
                width: 2,
                min: 0,
                max: 3,
            },
            Field {
                name: "en_spreadcycle",
                shift: 23,
                width: 1,
                min: 0,
                max: 1,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn otp0(self) -> u32 {
        self.0 & 0x000000ff
    }
    pub const fn otp1(self) -> u32 {
        (self.0 >> 8) & 0x000000ff
    }
    pub const fn otp2(self) -> u32 {
        (self.0 >> 16) & 0x000000ff
    }
    pub const fn fclktrim(self) -> u32 {
        self.0 & 0x0000001f
    }
    pub const fn ottrim(self) -> u32 {
        (self.0 >> 5) & 0x00000001
    }
    pub const fn internal_rsense(self) -> u32 {
        (self.0 >> 6) & 0x00000001
    }
    pub const fn tbl(self) -> u32 {
        (self.0 >> 7) & 0x00000001
    }
    pub const fn mode_dependent(self) -> u32 {
        (self.0 >> 8) & 0x000001ff
    }
    pub const fn pwm_reg(self) -> u32 {
        (self.0 >> 17) & 0x00000001
    }
    pub const fn pwm_freq(self) -> u32 {
        (self.0 >> 18) & 0x00000001
    }
    pub const fn iholddelay(self) -> u32 {
        (self.0 >> 19) & 0x00000003
    }
    pub const fn ihold(self) -> u32 {
        (self.0 >> 21) & 0x00000003
    }
    pub const fn en_spreadcycle(self) -> u32 {
        (self.0 >> 23) & 0x00000001
    }
}

/// Register 0x06.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ioin(u32);

impl Ioin {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Ioin",
        address: 0x06,
        access: Access::ReadOnly,
        defined_mask: 0xff0003dd,
        write_mask: 0x00000000,
        reset: Reset::Live,
        fields: &[
            Field {
                name: "enn",
                shift: 0,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "ms1",
                shift: 2,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "ms2",
                shift: 3,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "diag",
                shift: 4,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "pdn_uart",
                shift: 6,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "step",
                shift: 7,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "spread_en",
                shift: 8,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "dir",
                shift: 9,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "version",
                shift: 24,
                width: 8,
                min: 0,
                max: 255,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn enn(self) -> u32 {
        self.0 & 0x00000001
    }
    pub const fn ms1(self) -> u32 {
        (self.0 >> 2) & 0x00000001
    }
    pub const fn ms2(self) -> u32 {
        (self.0 >> 3) & 0x00000001
    }
    pub const fn diag(self) -> u32 {
        (self.0 >> 4) & 0x00000001
    }
    pub const fn pdn_uart(self) -> u32 {
        (self.0 >> 6) & 0x00000001
    }
    pub const fn step(self) -> u32 {
        (self.0 >> 7) & 0x00000001
    }
    pub const fn spread_en(self) -> u32 {
        (self.0 >> 8) & 0x00000001
    }
    pub const fn dir(self) -> u32 {
        (self.0 >> 9) & 0x00000001
    }
    pub const fn version(self) -> u32 {
        (self.0 >> 24) & 0x000000ff
    }
}

/// Register 0x07: expert-only volatile factory trim override (datasheet p. 25).
/// FCLKTRIM changes the oscillator and invalidates clock-derived conversions
/// until the actual frequency is established. OTTRIM changes thermal trip
/// thresholds; preserve the factory value unless independently justified.
/// A valid encoding is not authorization or proof of electrical safety.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FactoryConf(u32);

impl FactoryConf {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "FactoryConf",
        address: 0x07,
        access: Access::ReadWrite,
        defined_mask: 0x0000031f,
        write_mask: 0x0000031f,
        reset: Reset::MixedOtp,
        fields: &[
            Field {
                name: "fclktrim",
                shift: 0,
                width: 5,
                min: 0,
                max: 31,
            },
            Field {
                name: "ottrim",
                shift: 8,
                width: 2,
                min: 0,
                max: 3,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn fclktrim(self) -> u32 {
        self.0 & 0x0000001f
    }
    pub const fn ottrim(self) -> u32 {
        (self.0 >> 8) & 0x00000003
    }
    pub fn with_fclktrim(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=31).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000001f;
        Self::from_write((self.0 & !0x0000001f) | bits)
    }
    pub fn with_ottrim(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=3).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000003;
        Self::from_write((self.0 & !0x00000300) | (bits << 8))
    }
}

/// Register 0x10.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IholdIrun(u32);

impl IholdIrun {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "IholdIrun",
        address: 0x10,
        access: Access::WriteOnly,
        defined_mask: 0x000f1f1f,
        write_mask: 0x000f1f1f,
        reset: Reset::MixedOtp,
        fields: &[
            Field {
                name: "ihold",
                shift: 0,
                width: 5,
                min: 0,
                max: 31,
            },
            Field {
                name: "irun",
                shift: 8,
                width: 5,
                min: 0,
                max: 31,
            },
            Field {
                name: "iholddelay",
                shift: 16,
                width: 4,
                min: 0,
                max: 15,
            },
        ],
    };
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn ihold(self) -> u32 {
        self.0 & 0x0000001f
    }
    pub const fn irun(self) -> u32 {
        (self.0 >> 8) & 0x0000001f
    }
    pub const fn iholddelay(self) -> u32 {
        (self.0 >> 16) & 0x0000000f
    }
    pub fn with_ihold(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=31).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000001f;
        Self::from_write((self.0 & !0x0000001f) | bits)
    }
    pub fn with_irun(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=31).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000001f;
        Self::from_write((self.0 & !0x00001f00) | (bits << 8))
    }
    pub fn with_iholddelay(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=15).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000000f;
        Self::from_write((self.0 & !0x000f0000) | (bits << 16))
    }
}

/// Register 0x11.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tpowerdown(u32);

impl Tpowerdown {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Tpowerdown",
        address: 0x11,
        access: Access::WriteOnly,
        defined_mask: 0x000000ff,
        write_mask: 0x000000ff,
        reset: Reset::Fixed(20),
        fields: &[Field {
            name: "value",
            shift: 0,
            width: 8,
            min: 0,
            max: 255,
        }],
    };
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn value(self) -> u32 {
        self.0 & 0x000000ff
    }
    pub fn with_value(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=255).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x000000ff;
        Self::from_write((self.0 & !0x000000ff) | bits)
    }
}

/// Register 0x12.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tstep(u32);

impl Tstep {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Tstep",
        address: 0x12,
        access: Access::ReadOnly,
        defined_mask: 0x000fffff,
        write_mask: 0x00000000,
        reset: Reset::Live,
        fields: &[Field {
            name: "value",
            shift: 0,
            width: 20,
            min: 0,
            max: 1048575,
        }],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn value(self) -> u32 {
        self.0 & 0x000fffff
    }
}

/// Register 0x13.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tpwmthrs(u32);

impl Tpwmthrs {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Tpwmthrs",
        address: 0x13,
        access: Access::WriteOnly,
        defined_mask: 0x000fffff,
        write_mask: 0x000fffff,
        reset: Reset::Otp,
        fields: &[Field {
            name: "value",
            shift: 0,
            width: 20,
            min: 0,
            max: 1048575,
        }],
    };
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn value(self) -> u32 {
        self.0 & 0x000fffff
    }
    pub fn with_value(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1048575).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x000fffff;
        Self::from_write((self.0 & !0x000fffff) | bits)
    }
}

/// Register 0x14.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tcoolthrs(u32);

impl Tcoolthrs {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Tcoolthrs",
        address: 0x14,
        access: Access::WriteOnly,
        defined_mask: 0x000fffff,
        write_mask: 0x000fffff,
        reset: Reset::Fixed(0),
        fields: &[Field {
            name: "value",
            shift: 0,
            width: 20,
            min: 0,
            max: 1048575,
        }],
    };
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn value(self) -> u32 {
        self.0 & 0x000fffff
    }
    pub fn with_value(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1048575).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x000fffff;
        Self::from_write((self.0 & !0x000fffff) | bits)
    }
}

/// Register 0x22.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Vactual(u32);

impl Vactual {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Vactual",
        address: 0x22,
        access: Access::WriteOnly,
        defined_mask: 0x00ffffff,
        write_mask: 0x00ffffff,
        reset: Reset::Fixed(0),
        fields: &[Field {
            name: "velocity",
            shift: 0,
            width: 24,
            min: -8388607,
            max: 8388607,
        }],
    };
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        if !(-8388607..=8388607).contains(&signed(raw & 0x00ffffff, 24)) {
            return Err(RegisterError::FieldRange);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub fn velocity(self) -> i32 {
        signed(self.0 & 0x00ffffff, 24)
    }
    pub fn with_velocity(self, value: i32) -> Result<Self, RegisterError> {
        if !(-8388607..=8388607).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = (value as u32) & 0x00ffffff;
        Self::from_write((self.0 & !0x00ffffff) | bits)
    }
}

/// Register 0x40.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sgthrs(u32);

impl Sgthrs {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Sgthrs",
        address: 0x40,
        access: Access::WriteOnly,
        defined_mask: 0x000000ff,
        write_mask: 0x000000ff,
        reset: Reset::Fixed(0),
        fields: &[Field {
            name: "value",
            shift: 0,
            width: 8,
            min: 0,
            max: 255,
        }],
    };
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn value(self) -> u32 {
        self.0 & 0x000000ff
    }
    pub fn with_value(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=255).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x000000ff;
        Self::from_write((self.0 & !0x000000ff) | bits)
    }
}

/// Register 0x41.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SgResult(u32);

impl SgResult {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "SgResult",
        address: 0x41,
        access: Access::ReadOnly,
        defined_mask: 0x000003ff,
        write_mask: 0x00000000,
        reset: Reset::Live,
        fields: &[Field {
            name: "value",
            shift: 0,
            width: 10,
            min: 0,
            max: 510,
        }],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    /// Physical result is even and at most 510; preserve anomalous observations.
    pub const fn is_physical(self) -> bool {
        self.value() & 0x201 == 0
    }

    pub const fn value(self) -> u32 {
        self.0 & 0x000003ff
    }
}

/// Register 0x42.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Coolconf(u32);

impl Coolconf {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Coolconf",
        address: 0x42,
        access: Access::WriteOnly,
        defined_mask: 0x0000ef6f,
        write_mask: 0x0000ef6f,
        reset: Reset::Fixed(0),
        fields: &[
            Field {
                name: "semin",
                shift: 0,
                width: 4,
                min: 0,
                max: 15,
            },
            Field {
                name: "seup",
                shift: 5,
                width: 2,
                min: 0,
                max: 3,
            },
            Field {
                name: "semax",
                shift: 8,
                width: 4,
                min: 0,
                max: 15,
            },
            Field {
                name: "sedn",
                shift: 13,
                width: 2,
                min: 0,
                max: 3,
            },
            Field {
                name: "seimin",
                shift: 15,
                width: 1,
                min: 0,
                max: 1,
            },
        ],
    };
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn semin(self) -> u32 {
        self.0 & 0x0000000f
    }
    pub const fn seup(self) -> u32 {
        (self.0 >> 5) & 0x00000003
    }
    pub const fn semax(self) -> u32 {
        (self.0 >> 8) & 0x0000000f
    }
    pub const fn sedn(self) -> u32 {
        (self.0 >> 13) & 0x00000003
    }
    pub const fn seimin(self) -> u32 {
        (self.0 >> 15) & 0x00000001
    }
    pub fn with_semin(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=15).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000000f;
        Self::from_write((self.0 & !0x0000000f) | bits)
    }
    pub fn with_seup(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=3).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000003;
        Self::from_write((self.0 & !0x00000060) | (bits << 5))
    }
    pub fn with_semax(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=15).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000000f;
        Self::from_write((self.0 & !0x00000f00) | (bits << 8))
    }
    pub fn with_sedn(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=3).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000003;
        Self::from_write((self.0 & !0x00006000) | (bits << 13))
    }
    pub fn with_seimin(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00008000) | (bits << 15))
    }
}

/// Register 0x6a.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Mscnt(u32);

impl Mscnt {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Mscnt",
        address: 0x6a,
        access: Access::ReadOnly,
        defined_mask: 0x000003ff,
        write_mask: 0x00000000,
        reset: Reset::Live,
        fields: &[Field {
            name: "value",
            shift: 0,
            width: 10,
            min: 0,
            max: 1023,
        }],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn value(self) -> u32 {
        self.0 & 0x000003ff
    }
}

/// Register 0x6b.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Mscuract(u32);

impl Mscuract {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Mscuract",
        address: 0x6b,
        access: Access::ReadOnly,
        defined_mask: 0x01ff01ff,
        write_mask: 0x00000000,
        reset: Reset::Live,
        fields: &[
            Field {
                name: "cur_b",
                shift: 0,
                width: 9,
                min: -255,
                max: 255,
            },
            Field {
                name: "cur_a",
                shift: 16,
                width: 9,
                min: -255,
                max: 255,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub fn cur_b(self) -> i32 {
        signed(self.0 & 0x000001ff, 9)
    }
    pub fn cur_a(self) -> i32 {
        signed((self.0 >> 16) & 0x000001ff, 9)
    }
}

/// Register 0x6c.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Chopconf(u32);

impl Chopconf {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Chopconf",
        address: 0x6c,
        access: Access::ReadWrite,
        defined_mask: 0xff0387ff,
        write_mask: 0xff0387ff,
        reset: Reset::MixedOtp,
        fields: &[
            Field {
                name: "toff",
                shift: 0,
                width: 4,
                min: 0,
                max: 15,
            },
            Field {
                name: "hstrt",
                shift: 4,
                width: 3,
                min: 0,
                max: 7,
            },
            Field {
                name: "hend",
                shift: 7,
                width: 4,
                min: 0,
                max: 15,
            },
            Field {
                name: "tbl",
                shift: 15,
                width: 2,
                min: 0,
                max: 3,
            },
            Field {
                name: "vsense",
                shift: 17,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "mres",
                shift: 24,
                width: 4,
                min: 0,
                max: 8,
            },
            Field {
                name: "intpol",
                shift: 28,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "dedge",
                shift: 29,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "diss2g",
                shift: 30,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "diss2vs",
                shift: 31,
                width: 1,
                min: 0,
                max: 1,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        if !(0..=8).contains(&(((raw >> 24) & 0x0000000f) as i32)) {
            return Err(RegisterError::FieldRange);
        }
        let value = Self(raw);
        if (value.toff() == 1 && value.tbl() < 2) || value.hend() + value.hstrt() > 18 {
            return Err(RegisterError::FieldCombination);
        }
        Ok(value)
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn toff(self) -> u32 {
        self.0 & 0x0000000f
    }
    pub const fn hstrt(self) -> u32 {
        (self.0 >> 4) & 0x00000007
    }
    pub const fn hend(self) -> u32 {
        (self.0 >> 7) & 0x0000000f
    }
    pub const fn tbl(self) -> u32 {
        (self.0 >> 15) & 0x00000003
    }
    pub const fn vsense(self) -> u32 {
        (self.0 >> 17) & 0x00000001
    }
    pub const fn mres(self) -> u32 {
        (self.0 >> 24) & 0x0000000f
    }
    pub const fn intpol(self) -> u32 {
        (self.0 >> 28) & 0x00000001
    }
    pub const fn dedge(self) -> u32 {
        (self.0 >> 29) & 0x00000001
    }
    pub const fn diss2g(self) -> u32 {
        (self.0 >> 30) & 0x00000001
    }
    pub const fn diss2vs(self) -> u32 {
        (self.0 >> 31) & 0x00000001
    }
    pub fn with_toff(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=15).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000000f;
        Self::from_write((self.0 & !0x0000000f) | bits)
    }
    pub fn with_hstrt(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=7).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000007;
        Self::from_write((self.0 & !0x00000070) | (bits << 4))
    }
    pub fn with_hend(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=15).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000000f;
        Self::from_write((self.0 & !0x00000780) | (bits << 7))
    }
    pub fn with_tbl(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=3).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000003;
        Self::from_write((self.0 & !0x00018000) | (bits << 15))
    }
    pub fn with_vsense(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00020000) | (bits << 17))
    }
    pub fn with_mres(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=8).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000000f;
        Self::from_write((self.0 & !0x0f000000) | (bits << 24))
    }
    pub fn with_intpol(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x10000000) | (bits << 28))
    }
    pub fn with_dedge(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x20000000) | (bits << 29))
    }
    pub fn with_diss2g(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x40000000) | (bits << 30))
    }
    pub fn with_diss2vs(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x80000000) | (bits << 31))
    }
}

/// Register 0x6f.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DrvStatus(u32);

impl DrvStatus {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "DrvStatus",
        address: 0x6f,
        access: Access::ReadOnly,
        defined_mask: 0xc01f0fff,
        write_mask: 0x00000000,
        reset: Reset::Live,
        fields: &[
            Field {
                name: "otpw",
                shift: 0,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "ot",
                shift: 1,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "s2ga",
                shift: 2,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "s2gb",
                shift: 3,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "s2vsa",
                shift: 4,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "s2vsb",
                shift: 5,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "ola",
                shift: 6,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "olb",
                shift: 7,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "t120",
                shift: 8,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "t143",
                shift: 9,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "t150",
                shift: 10,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "t157",
                shift: 11,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "cs_actual",
                shift: 16,
                width: 5,
                min: 0,
                max: 31,
            },
            Field {
                name: "stealth",
                shift: 30,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "stst",
                shift: 31,
                width: 1,
                min: 0,
                max: 1,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn otpw(self) -> u32 {
        self.0 & 0x00000001
    }
    pub const fn ot(self) -> u32 {
        (self.0 >> 1) & 0x00000001
    }
    pub const fn s2ga(self) -> u32 {
        (self.0 >> 2) & 0x00000001
    }
    pub const fn s2gb(self) -> u32 {
        (self.0 >> 3) & 0x00000001
    }
    pub const fn s2vsa(self) -> u32 {
        (self.0 >> 4) & 0x00000001
    }
    pub const fn s2vsb(self) -> u32 {
        (self.0 >> 5) & 0x00000001
    }
    pub const fn ola(self) -> u32 {
        (self.0 >> 6) & 0x00000001
    }
    pub const fn olb(self) -> u32 {
        (self.0 >> 7) & 0x00000001
    }
    pub const fn t120(self) -> u32 {
        (self.0 >> 8) & 0x00000001
    }
    pub const fn t143(self) -> u32 {
        (self.0 >> 9) & 0x00000001
    }
    pub const fn t150(self) -> u32 {
        (self.0 >> 10) & 0x00000001
    }
    pub const fn t157(self) -> u32 {
        (self.0 >> 11) & 0x00000001
    }
    pub const fn cs_actual(self) -> u32 {
        (self.0 >> 16) & 0x0000001f
    }
    pub const fn stealth(self) -> u32 {
        (self.0 >> 30) & 0x00000001
    }
    pub const fn stst(self) -> u32 {
        (self.0 >> 31) & 0x00000001
    }
}

/// Register 0x70.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pwmconf(u32);

impl Pwmconf {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "Pwmconf",
        address: 0x70,
        access: Access::ReadWrite,
        defined_mask: 0xff3fffff,
        write_mask: 0xff3fffff,
        reset: Reset::MixedOtp,
        fields: &[
            Field {
                name: "pwm_ofs",
                shift: 0,
                width: 8,
                min: 0,
                max: 255,
            },
            Field {
                name: "pwm_grad",
                shift: 8,
                width: 8,
                min: 0,
                max: 255,
            },
            Field {
                name: "pwm_freq",
                shift: 16,
                width: 2,
                min: 0,
                max: 3,
            },
            Field {
                name: "pwm_autoscale",
                shift: 18,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "pwm_autograd",
                shift: 19,
                width: 1,
                min: 0,
                max: 1,
            },
            Field {
                name: "freewheel",
                shift: 20,
                width: 2,
                min: 0,
                max: 3,
            },
            Field {
                name: "pwm_reg",
                shift: 24,
                width: 4,
                min: 1,
                max: 15,
            },
            Field {
                name: "pwm_lim",
                shift: 28,
                width: 4,
                min: 0,
                max: 15,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    /// Validate an ordinary write word; no reserved bits are silently masked.
    pub fn from_write(raw: u32) -> Result<Self, RegisterError> {
        if raw & !Self::DESCRIPTOR.write_mask != 0 {
            return Err(RegisterError::ReservedOrForbiddenBits);
        }
        if !(1..=15).contains(&(((raw >> 24) & 0x0000000f) as i32)) {
            return Err(RegisterError::FieldRange);
        }
        Ok(Self(raw))
    }

    /// Revalidate observed or constructed values before any future write.
    pub fn write_bits(self) -> Result<u32, RegisterError> {
        Self::from_write(self.0).map(|value| value.0)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn pwm_ofs(self) -> u32 {
        self.0 & 0x000000ff
    }
    pub const fn pwm_grad(self) -> u32 {
        (self.0 >> 8) & 0x000000ff
    }
    pub const fn pwm_freq(self) -> u32 {
        (self.0 >> 16) & 0x00000003
    }
    pub const fn pwm_autoscale(self) -> u32 {
        (self.0 >> 18) & 0x00000001
    }
    pub const fn pwm_autograd(self) -> u32 {
        (self.0 >> 19) & 0x00000001
    }
    pub const fn freewheel(self) -> u32 {
        (self.0 >> 20) & 0x00000003
    }
    pub const fn pwm_reg(self) -> u32 {
        (self.0 >> 24) & 0x0000000f
    }
    pub const fn pwm_lim(self) -> u32 {
        (self.0 >> 28) & 0x0000000f
    }
    pub fn with_pwm_ofs(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=255).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x000000ff;
        Self::from_write((self.0 & !0x000000ff) | bits)
    }
    pub fn with_pwm_grad(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=255).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x000000ff;
        Self::from_write((self.0 & !0x0000ff00) | (bits << 8))
    }
    pub fn with_pwm_freq(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=3).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000003;
        Self::from_write((self.0 & !0x00030000) | (bits << 16))
    }
    pub fn with_pwm_autoscale(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00040000) | (bits << 18))
    }
    pub fn with_pwm_autograd(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=1).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000001;
        Self::from_write((self.0 & !0x00080000) | (bits << 19))
    }
    pub fn with_freewheel(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=3).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x00000003;
        Self::from_write((self.0 & !0x00300000) | (bits << 20))
    }
    pub fn with_pwm_reg(self, value: u32) -> Result<Self, RegisterError> {
        if !(1..=15).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000000f;
        Self::from_write((self.0 & !0x0f000000) | (bits << 24))
    }
    pub fn with_pwm_lim(self, value: u32) -> Result<Self, RegisterError> {
        if !(0..=15).contains(&value) {
            return Err(RegisterError::FieldRange);
        }
        let bits = value & 0x0000000f;
        Self::from_write((self.0 & !0xf0000000) | (bits << 28))
    }
}

/// Register 0x71.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PwmScale(u32);

impl PwmScale {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "PwmScale",
        address: 0x71,
        access: Access::ReadOnly,
        defined_mask: 0x01ff00ff,
        write_mask: 0x00000000,
        reset: Reset::Live,
        fields: &[
            Field {
                name: "pwm_scale_sum",
                shift: 0,
                width: 8,
                min: 0,
                max: 255,
            },
            Field {
                name: "pwm_scale_auto",
                shift: 16,
                width: 9,
                min: -255,
                max: 255,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn pwm_scale_sum(self) -> u32 {
        self.0 & 0x000000ff
    }
    pub fn pwm_scale_auto(self) -> i32 {
        signed((self.0 >> 16) & 0x000001ff, 9)
    }
}

/// Register 0x72.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PwmAuto(u32);

impl PwmAuto {
    pub const DESCRIPTOR: Descriptor = Descriptor {
        name: "PwmAuto",
        address: 0x72,
        access: Access::ReadOnly,
        defined_mask: 0x00ff00ff,
        write_mask: 0x00000000,
        reset: Reset::Live,
        fields: &[
            Field {
                name: "pwm_ofs_auto",
                shift: 0,
                width: 8,
                min: 0,
                max: 255,
            },
            Field {
                name: "pwm_grad_auto",
                shift: 16,
                width: 8,
                min: 0,
                max: 255,
            },
        ],
    };
    /// Preserve the complete observed register word, including unknown bits.
    pub const fn from_observed(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn pwm_ofs_auto(self) -> u32 {
        self.0 & 0x000000ff
    }
    pub const fn pwm_grad_auto(self) -> u32 {
        (self.0 >> 16) & 0x000000ff
    }
}

/// Explicit W1C command, separate from an observed GSTAT value.
/// UV_CP is live and is not included in the clear mask.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GstatClear(u32);

impl GstatClear {
    pub const fn new(reset: bool, drv_err: bool) -> Self {
        Self((reset as u32) | ((drv_err as u32) << 1))
    }

    pub const fn write_bits(self) -> u32 {
        self.0
    }
}

pub const REGISTERS: &[Descriptor] = &[
    Gconf::DESCRIPTOR,
    Gstat::DESCRIPTOR,
    Ifcnt::DESCRIPTOR,
    Nodeconf::DESCRIPTOR,
    OtpProg::DESCRIPTOR,
    OtpRead::DESCRIPTOR,
    Ioin::DESCRIPTOR,
    FactoryConf::DESCRIPTOR,
    IholdIrun::DESCRIPTOR,
    Tpowerdown::DESCRIPTOR,
    Tstep::DESCRIPTOR,
    Tpwmthrs::DESCRIPTOR,
    Tcoolthrs::DESCRIPTOR,
    Vactual::DESCRIPTOR,
    Sgthrs::DESCRIPTOR,
    SgResult::DESCRIPTOR,
    Coolconf::DESCRIPTOR,
    Mscnt::DESCRIPTOR,
    Mscuract::DESCRIPTOR,
    Chopconf::DESCRIPTOR,
    DrvStatus::DESCRIPTOR,
    Pwmconf::DESCRIPTOR,
    PwmScale::DESCRIPTOR,
    PwmAuto::DESCRIPTOR,
];

pub fn descriptor(address: u8) -> Option<&'static Descriptor> {
    REGISTERS
        .iter()
        .find(|register| register.address == address)
}

/// Conditional OTP aliases (chapter 5.1.1). Codes are not register values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OtpMode {
    StealthChop {
        pwm_grad: u32,
        pwm_autograd: u32,
        tpwmthrs: u32,
        pwm_ofs: u32,
    },
    SpreadCycle {
        chopconf_3_0: u32,
        chopconf_4: u32,
        chopconf_7_5: u32,
        chopconf_8: u32,
    },
}

/// Reset evidence, not a writable register or an observation.
/// Known mask includes only bits established by the detailed tables.
/// A conflicting overview example is retained separately, never applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResetEvidence {
    pub known_mask: u32,
    pub value: u32,
    pub overview_example: Option<u32>,
}

impl OtpRead {
    /// Interpret aliases using the stored OTP mode, not the live GCONF mode.
    pub const fn mode(self) -> OtpMode {
        if self.en_spreadcycle() == 0 {
            OtpMode::StealthChop {
                pwm_grad: (self.0 >> 8) & 15,
                pwm_autograd: (self.0 >> 12) & 1,
                tpwmthrs: (self.0 >> 13) & 7,
                pwm_ofs: (self.0 >> 16) & 1,
            }
        } else {
            OtpMode::SpreadCycle {
                chopconf_3_0: (self.0 >> 8) & 15,
                chopconf_4: (self.0 >> 12) & 1,
                chopconf_7_5: (self.0 >> 13) & 7,
                chopconf_8: (self.0 >> 16) & 1,
            }
        }
    }

    /// Detailed-table reset predictions, not proof of actual hardware state.
    /// CHOPCONF and PWMCONF overview examples conflict with detailed OTP
    /// defaults. Both sources are represented without claiming equivalence.
    pub fn reset_evidence(self, address: u8) -> Option<ResetEvidence> {
        let reg = descriptor(address)?;
        let (known_mask, value, overview_example) = match address {
            0x00 => (
                reg.defined_mask,
                0x101 | (self.internal_rsense() << 1) | (self.en_spreadcycle() << 2),
                None,
            ),
            0x01 => (1, 1, None),
            0x05 => (reg.defined_mask, self.raw() & reg.defined_mask, None),
            0x07 => (
                reg.defined_mask,
                self.fclktrim() | (self.ottrim() << 8),
                None,
            ),
            0x10 => (
                reg.defined_mask,
                [16, 2, 8, 24][self.ihold() as usize]
                    | (31 << 8)
                    | ([1, 2, 4, 8][self.iholddelay() as usize] << 16),
                None,
            ),
            0x13 => {
                let value = match self.mode() {
                    OtpMode::StealthChop { tpwmthrs, .. } => {
                        [0, 200, 300, 400, 500, 800, 1200, 4000][tpwmthrs as usize]
                    }
                    OtpMode::SpreadCycle { .. } => 0,
                };
                (reg.defined_mask, value, None)
            }
            0x6c => {
                let low = match self.mode() {
                    OtpMode::StealthChop { .. } => 0x53,
                    OtpMode::SpreadCycle { .. } => self.mode_dependent(),
                };
                // MRES may be pin-selected; do not assert its reset readback.
                let known_mask = reg.defined_mask & !0x0f000000;
                let tbl = if self.tbl() == 0 { 2 } else { 1 };
                (known_mask, 0x10000000 | (tbl << 15) | low, Some(0x10000053))
            }
            0x70 => {
                let (grad, ofs, autograd) = match self.mode() {
                    OtpMode::StealthChop {
                        pwm_grad,
                        pwm_autograd,
                        pwm_ofs,
                        ..
                    } => (
                        [
                            14, 16, 18, 21, 24, 27, 31, 35, 40, 46, 52, 59, 67, 77, 88, 100,
                        ][pwm_grad as usize],
                        if pwm_ofs == 0 { 36 } else { 0 },
                        u32::from(pwm_autograd == 0 && pwm_ofs == 0),
                    ),
                    OtpMode::SpreadCycle { .. } => (0, 36, 1),
                };
                let pwm_reg = if self.pwm_reg() == 0 { 8 } else { 2 };
                let pwm_freq = if self.pwm_freq() == 0 { 1 } else { 2 };
                (
                    reg.defined_mask,
                    (12 << 28)
                        | (pwm_reg << 24)
                        | (autograd << 19)
                        | (1 << 18)
                        | (pwm_freq << 16)
                        | (grad << 8)
                        | ofs,
                    Some(0xc10d0024),
                )
            }
            _ => match reg.reset {
                Reset::Fixed(value) => (reg.defined_mask, value, None),
                _ => return None,
            },
        };
        Some(ResetEvidence {
            known_mask,
            value,
            overview_example,
        })
    }
}
