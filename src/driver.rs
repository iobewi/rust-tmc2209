//! Sealed typed register permissions and per-node transaction evidence.

use crate::registers::*;

mod sealed {
    pub trait Sealed {}
}

/// A register that may be read over the ordinary bus API.
pub trait Readable: sealed::Sealed {
    const ADDRESS: u8;
    fn decode(raw: u32) -> Self;
}

/// A persistent configuration or velocity command that may be written.
/// Implementations are sealed; raw addresses cannot bypass validation.
pub trait Writable: sealed::Sealed {
    const ADDRESS: u8;
    const READBACK_MASK: u32;
    fn encode(self) -> Result<u32, RegisterError>;
}

macro_rules! readable {
    ($($ty:ident),+ $(,)?) => {$(
        impl Readable for $ty {
            const ADDRESS: u8 = Self::DESCRIPTOR.address;
            fn decode(raw: u32) -> Self { Self::from_observed(raw) }
        }
    )+};
}

macro_rules! writable {
    ($($ty:ident => $mask:expr),+ $(,)?) => {$(
        impl Writable for $ty {
            const ADDRESS: u8 = Self::DESCRIPTOR.address;
            const READBACK_MASK: u32 = $mask;
            fn encode(self) -> Result<u32, RegisterError> { self.write_bits() }
        }
    )+};
}

macro_rules! seal {
    ($($ty:ident),+ $(,)?) => {$(impl sealed::Sealed for $ty {})+};
}

seal!(
    Gconf,
    Gstat,
    Ifcnt,
    Nodeconf,
    OtpRead,
    Ioin,
    FactoryConf,
    IholdIrun,
    Tpowerdown,
    Tstep,
    Tpwmthrs,
    Tcoolthrs,
    Vactual,
    Sgthrs,
    SgResult,
    Coolconf,
    Mscnt,
    Mscuract,
    Chopconf,
    DrvStatus,
    Pwmconf,
    PwmScale,
    PwmAuto
);
readable!(
    Gconf,
    Gstat,
    Ifcnt,
    OtpRead,
    Ioin,
    FactoryConf,
    Tstep,
    SgResult,
    Mscnt,
    Mscuract,
    Chopconf,
    DrvStatus,
    Pwmconf,
    PwmScale,
    PwmAuto
);
writable!(
    Gconf => Gconf::DESCRIPTOR.write_mask,
    Nodeconf => 0,
    FactoryConf => FactoryConf::DESCRIPTOR.write_mask,
    IholdIrun => 0,
    Tpowerdown => 0,
    Tpwmthrs => 0,
    Tcoolthrs => 0,
    Vactual => 0,
    Sgthrs => 0,
    Coolconf => 0,
    Chopconf => Chopconf::DESCRIPTOR.write_mask,
    Pwmconf => Pwmconf::DESCRIPTOR.write_mask,
);

/// Logical freshness stamp, not a physical timestamp.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sample {
    pub value: u32,
    pub epoch: u64,
    pub sequence: u64,
}

/// Requested is intent; accepted is a confirmed datagram; observed is a
/// validated read. None means unknown. Neither is a physical measurement.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Shadow {
    pub requested: Option<u32>,
    pub accepted: Option<Sample>,
    pub observed: Option<Sample>,
}

impl Shadow {
    pub(crate) const EMPTY: Self = Self {
        requested: None,
        accepted: None,
        observed: None,
    };
}
