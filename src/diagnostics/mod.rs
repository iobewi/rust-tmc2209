//! Register-derived diagnostics, not physical measurements.
//! A successful acquisition is sequential, not an atomic hardware snapshot.
use crate::{
    address::Address,
    registers::{DrvStatus, Gstat, Ioin, Mscnt, Mscuract, PwmAuto, PwmScale, SgResult, Tstep},
};

/// Global status flags. Reset is observable in pure decoding, but a reset
/// detected during bus acquisition is a transaction error, not a snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GlobalStatus {
    pub reset: bool,
    pub driver_error: bool,
    pub charge_pump_undervoltage: bool,
}

impl From<Gstat> for GlobalStatus {
    fn from(value: Gstat) -> Self {
        Self {
            reset: value.reset() != 0,
            driver_error: value.drv_err() != 0,
            charge_pump_undervoltage: value.uv_cp() != 0,
        }
    }
}

/// Per-phase indications. Open-load flags are not continuity measurements;
/// their validity depends on operating conditions (including standstill).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhaseStatus {
    pub short_to_ground: bool,
    pub short_to_supply: bool,
    pub open_load_indication: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DriverStatus {
    pub overtemperature_warning: bool,
    pub overtemperature_shutdown: bool,
    pub phase_a: PhaseStatus,
    pub phase_b: PhaseStatus,
    pub temperature_120_flag: bool,
    pub temperature_143_flag: bool,
    pub temperature_150_flag: bool,
    pub temperature_157_flag: bool,
    pub current_scale_code: u32,
    pub stealthchop: bool,
    pub standstill: bool,
}

impl From<DrvStatus> for DriverStatus {
    fn from(value: DrvStatus) -> Self {
        Self {
            overtemperature_warning: value.otpw() != 0,
            overtemperature_shutdown: value.ot() != 0,
            phase_a: PhaseStatus {
                short_to_ground: value.s2ga() != 0,
                short_to_supply: value.s2vsa() != 0,
                open_load_indication: value.ola() != 0,
            },
            phase_b: PhaseStatus {
                short_to_ground: value.s2gb() != 0,
                short_to_supply: value.s2vsb() != 0,
                open_load_indication: value.olb() != 0,
            },
            temperature_120_flag: value.t120() != 0,
            temperature_143_flag: value.t143() != 0,
            temperature_150_flag: value.t150() != 0,
            temperature_157_flag: value.t157() != 0,
            current_scale_code: value.cs_actual(),
            stealthchop: value.stealth() != 0,
            standstill: value.stst() != 0,
        }
    }
}

impl DriverStatus {
    /// Explicit shutdown/short indications, not a comprehensive safety verdict.
    pub const fn fault_indicated(self) -> bool {
        self.overtemperature_shutdown
            || self.phase_a.short_to_ground
            || self.phase_b.short_to_ground
            || self.phase_a.short_to_supply
            || self.phase_b.short_to_supply
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pins {
    pub enn_high: bool,
    pub ms1: bool,
    pub ms2: bool,
    pub diag: bool,
    pub pdn_uart: bool,
    pub step: bool,
    pub spread: bool,
    pub dir: bool,
    pub version: u32,
}

impl From<Ioin> for Pins {
    fn from(value: Ioin) -> Self {
        Self {
            enn_high: value.enn() != 0,
            ms1: value.ms1() != 0,
            ms2: value.ms2() != 0,
            diag: value.diag() != 0,
            pdn_uart: value.pdn_uart() != 0,
            step: value.step() != 0,
            spread: value.spread_en() != 0,
            dir: value.dir() != 0,
            version: value.version(),
        }
    }
}

/// SG_RESULT is a load-related code, not torque or a validated stall verdict.
/// A valid encoding does not establish that StallGuard is operating in its
/// qualified velocity, current and chopper region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StallSample {
    Encoded(u32),
    InvalidEncoding(u32),
}

impl From<SgResult> for StallSample {
    fn from(value: SgResult) -> Self {
        if value.is_physical() && value.raw() & !SgResult::DESCRIPTOR.defined_mask == 0 {
            Self::Encoded(value.value())
        } else {
            Self::InvalidEncoding(value.raw())
        }
    }
}

/// TSTEP is normalized to 1/256 microsteps. Maximum count means standstill
/// or overflow, not proof of mechanical standstill.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepSample {
    Count(u32),
    Saturated,
}

impl From<Tstep> for StepSample {
    fn from(value: Tstep) -> Self {
        if value.value() == 0x000f_ffff {
            Self::Saturated
        } else {
            Self::Count(value.value())
        }
    }
}

/// Electrical sequencer position and signed internal phase-current targets.
/// Neither rotor position nor measured phase current is supplied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sequencer {
    pub electrical_index: u32,
    pub phase_a_target: i32,
    pub phase_b_target: i32,
}

/// PWM regulation codes, not measured voltage, current or duty-cycle percent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PwmStatus {
    pub scale_sum: u32,
    pub scale_auto: i32,
    pub offset_auto: u32,
    pub gradient_auto: u32,
}

/// All raw words retained for inspection, including reserved bits.
/// GSTAT is sampled at both ends of a sequential acquisition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RawDiagnostics {
    pub gstat_before: Gstat,
    pub driver: DrvStatus,
    pub pins: Ioin,
    pub stall: SgResult,
    pub step: Tstep,
    pub position: Mscnt,
    pub phase_targets: Mscuract,
    pub pwm_scale: PwmScale,
    pub pwm_auto: PwmAuto,
    pub gstat_after: Gstat,
}

impl RawDiagnostics {
    pub fn global_before(self) -> GlobalStatus {
        self.gstat_before.into()
    }

    pub fn global_after(self) -> GlobalStatus {
        self.gstat_after.into()
    }

    pub fn driver_status(self) -> DriverStatus {
        self.driver.into()
    }

    pub fn pin_status(self) -> Pins {
        self.pins.into()
    }

    pub fn stall_sample(self) -> StallSample {
        self.stall.into()
    }

    pub fn step_sample(self) -> StepSample {
        self.step.into()
    }

    pub fn sequencer(self) -> Sequencer {
        Sequencer {
            electrical_index: self.position.value(),
            phase_a_target: self.phase_targets.cur_a(),
            phase_b_target: self.phase_targets.cur_b(),
        }
    }

    pub fn pwm_status(self) -> PwmStatus {
        PwmStatus {
            scale_sum: self.pwm_scale.pwm_scale_sum(),
            scale_auto: self.pwm_scale.pwm_scale_auto(),
            offset_auto: self.pwm_auto.pwm_ofs_auto(),
            gradient_auto: self.pwm_auto.pwm_grad_auto(),
        }
    }
}

/// Successful sequential acquisition, tied to a bus epoch and sequence.
/// These values are historical; they do not prove current physical state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Diagnostics {
    pub(crate) address: Address,
    pub(crate) epoch: u64,
    pub(crate) sequence: u64,
    pub(crate) raw: RawDiagnostics,
}

impl Diagnostics {
    pub const fn address(self) -> Address {
        self.address
    }

    pub const fn epoch(self) -> u64 {
        self.epoch
    }

    pub const fn sequence(self) -> u64 {
        self.sequence
    }

    pub const fn raw(self) -> RawDiagnostics {
        self.raw
    }
}
