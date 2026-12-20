//! Pure preparation and verified application of motor configuration.
//! Application requires externally inhibited motion and stable board inputs.
use crate::{
    bus::BusError,
    helpers::{
        current::{CurrentModel, CurrentSetting, Reference, Vsense},
        microsteps, timing, ConversionError, Ratio,
    },
    registers::{
        Chopconf, Coolconf, Gconf, IholdIrun, Pwmconf, RegisterError, Sgthrs, Tcoolthrs,
        Tpowerdown, Tpwmthrs, Vactual,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChopperMode {
    SpreadCycle,
    /// Upper nominal velocity in milli-microstep events/s; twice the STEP
    /// cycle frequency with DEDGE=1. None disables the threshold.
    StealthChop {
        upper_step_millihz: Option<u64>,
    },
}

/// STEP input or internal velocity generator selected by later explicit command.
/// Configuration itself never writes a nonzero VACTUAL.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MotionMode {
    StepDir { double_edge: bool, filter: bool },
    InternalVelocity,
}

/// Explicit register tuning; no motor-specific defaults are invented.
/// HSTRT/HEND/TBL/TOFF and PWMCONF are qualified register encodings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MotorConfig {
    pub sense_microohms: u32,
    pub vsense: Vsense,
    pub reference: Reference,
    pub clock_hz: u32,
    pub run_rms_microamps: u32,
    pub hold_rms_microamps: u32,
    pub microsteps: u16,
    pub interpolate: bool,
    pub reverse: bool,
    pub chopper: ChopperMode,
    pub motion: MotionMode,
    pub powerdown_min_microseconds: u64,
    pub hold_delay_min_microseconds: u64,
    pub chopconf: Chopconf,
    pub pwmconf: Pwmconf,
    pub stall: Option<StallConfig>,
}

/// Optional StallGuard4 and CoolStep settings, in the StealthChop region.
/// A zero SEMIN disables CoolStep but not StallGuard.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StallConfig {
    /// Lower nominal velocity in milli-microstep events/s, not cycles/s.
    pub lower_step_millihz: u64,
    pub sensitivity: u8,
    pub coolconf: Coolconf,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigError {
    Conversion(ConversionError),
    Register(RegisterError),
    HoldAboveRun,
    DisabledChopper,
    ProtectionDisabled,
    IncompatibleStepFilter,
    AutomaticTuningDelay,
    StallMode,
    EmptyStallWindow,
    CoolstepCurrent,
    UnsupportedPwmMode,
    UnsupportedFreewheel,
}

impl From<ConversionError> for ConfigError {
    fn from(error: ConversionError) -> Self {
        Self::Conversion(error)
    }
}

impl From<RegisterError> for ConfigError {
    fn from(error: RegisterError) -> Self {
        Self::Register(error)
    }
}

/// A prepared value cannot be altered or constructed externally.
/// The estimates are nominal, not guaranteed measured currents.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedConfig {
    pub(crate) gconf: Gconf,
    pub(crate) chopconf: Chopconf,
    pub(crate) disabled_chopconf: Chopconf,
    pub(crate) pwmconf: Pwmconf,
    pub(crate) current: IholdIrun,
    pub(crate) powerdown: Tpowerdown,
    pub(crate) tpwmthrs: Tpwmthrs,
    pub(crate) tcoolthrs: Tcoolthrs,
    pub(crate) sgthrs: Sgthrs,
    pub(crate) coolconf: Coolconf,
    pub(crate) stopped: Vactual,
    pub(crate) disabled_coolconf: Coolconf,
    pub(crate) disabled_tcoolthrs: Tcoolthrs,
    run: CurrentSetting,
    hold: CurrentSetting,
    powerdown_delay: Ratio,
    hold_delay: Ratio,
    motion: MotionMode,
}

impl PreparedConfig {
    pub const fn run(self) -> CurrentSetting {
        self.run
    }
    pub const fn hold(self) -> CurrentSetting {
        self.hold
    }
    pub const fn motion(self) -> MotionMode {
        self.motion
    }
    pub const fn gconf(self) -> Gconf {
        self.gconf
    }
    pub const fn chopconf(self) -> Chopconf {
        self.chopconf
    }
    pub const fn pwmconf(self) -> Pwmconf {
        self.pwmconf
    }
    pub const fn current(self) -> IholdIrun {
        self.current
    }
    pub const fn powerdown(self) -> Tpowerdown {
        self.powerdown
    }
    pub const fn tpwmthrs(self) -> Tpwmthrs {
        self.tpwmthrs
    }
    pub const fn tcoolthrs(self) -> Tcoolthrs {
        self.tcoolthrs
    }
    pub const fn sgthrs(self) -> Sgthrs {
        self.sgthrs
    }
    pub const fn coolconf(self) -> Coolconf {
        self.coolconf
    }
    pub const fn powerdown_microseconds(self) -> Ratio {
        self.powerdown_delay
    }
    pub const fn hold_delay_microseconds(self) -> Ratio {
        self.hold_delay
    }
}

impl MotorConfig {
    /// Validate every register before any UART access. This profile supports
    /// external sensing, register-selected MRES and stable low SPREAD input.
    /// StealthChop requires current-feedback autoscale; feed-forward voltage
    /// operation is deliberately excluded from this current-limit profile.
    /// All StealthChop configurations require TPOWERDOWN >= 2 for AT#1,
    /// even with fixed PWM_GRAD or equal run and hold currents.
    /// Zero-code hold with nonzero FREEWHEEL is excluded because its
    /// standstill behavior cannot be represented by the hold current estimate.
    pub fn prepare(self) -> Result<PreparedConfig, ConfigError> {
        if self.hold_rms_microamps > self.run_rms_microamps {
            return Err(ConfigError::HoldAboveRun);
        }
        let model = CurrentModel::new(self.sense_microohms, self.vsense, self.reference)?;
        let run = model.rms_limit(self.run_rms_microamps)?;
        let hold = model.rms_limit(self.hold_rms_microamps)?;
        let mres = microsteps::to_mres(self.microsteps)?;
        let powerdown = timing::powerdown_at_least(self.powerdown_min_microseconds, self.clock_hz)?;
        let hold_delay =
            timing::hold_delay_at_least(self.hold_delay_min_microseconds, self.clock_hz)?;
        let (double_edge, filter) = match self.motion {
            MotionMode::StepDir {
                double_edge,
                filter,
            } => (double_edge, filter),
            MotionMode::InternalVelocity => (false, false),
        };
        if double_edge && filter {
            return Err(ConfigError::IncompatibleStepFilter);
        }
        self.chopconf.write_bits()?;
        self.pwmconf.write_bits()?;
        if self.chopconf.toff() == 0 {
            return Err(ConfigError::DisabledChopper);
        }
        if self.chopconf.diss2g() != 0 || self.chopconf.diss2vs() != 0 {
            return Err(ConfigError::ProtectionDisabled);
        }
        let (spread, pwm_threshold) = match self.chopper {
            ChopperMode::SpreadCycle => (true, 0),
            ChopperMode::StealthChop { upper_step_millihz } => {
                if self.pwmconf.pwm_autoscale() == 0 {
                    return Err(ConfigError::UnsupportedPwmMode);
                }
                if powerdown.code < 2 {
                    return Err(ConfigError::AutomaticTuningDelay);
                }
                if hold.code == 0 && self.pwmconf.freewheel() != 0 {
                    return Err(ConfigError::UnsupportedFreewheel);
                }
                let threshold = match upper_step_millihz {
                    Some(speed) => timing::threshold(speed, self.clock_hz, self.microsteps)?,
                    None => 0,
                };
                (false, threshold)
            }
        };
        // Frequency arguments refer to effective microstep events per second,
        // not full STEP cycles when double-edge input is selected.
        let (cool_threshold, sgthrs, coolconf) = match self.stall {
            None => (0, Sgthrs::from_write(0)?, Coolconf::from_write(0)?),
            Some(stall) => {
                if spread {
                    return Err(ConfigError::StallMode);
                }
                stall.coolconf.write_bits()?;
                let lower =
                    timing::threshold(stall.lower_step_millihz, self.clock_hz, self.microsteps)?;
                if lower <= pwm_threshold {
                    return Err(ConfigError::EmptyStallWindow);
                }
                if stall.coolconf.semin() != 0 {
                    let minimum = if stall.coolconf.seimin() == 0 { 10 } else { 20 };
                    if run.code < minimum {
                        return Err(ConfigError::CoolstepCurrent);
                    }
                }
                (
                    lower,
                    Sgthrs::from_write(u32::from(stall.sensitivity))?,
                    stall.coolconf,
                )
            }
        };
        let gconf = Gconf::from_write(0)?
            .with_i_scale_analog(u32::from(matches!(
                self.reference,
                Reference::AnalogMicrovolts(_)
            )))?
            .with_en_spreadcycle(u32::from(spread))?
            .with_shaft(u32::from(self.reverse))?
            .with_pdn_disable(1)?
            .with_mstep_reg_select(1)?
            .with_multistep_filt(u32::from(filter))?
            .with_index_step(u32::from(matches!(
                self.motion,
                MotionMode::InternalVelocity
            )))?;
        let chopconf = self
            .chopconf
            .with_vsense(u32::from(self.vsense.bit()))?
            .with_mres(u32::from(mres))?
            .with_intpol(u32::from(self.interpolate))?
            .with_dedge(u32::from(double_edge))?;
        let current = IholdIrun::from_write(0)?
            .with_irun(u32::from(run.code))?
            .with_ihold(u32::from(hold.code))?
            .with_iholddelay(u32::from(hold_delay.code))?;
        Ok(PreparedConfig {
            gconf,
            chopconf,
            disabled_chopconf: chopconf.with_toff(0)?,
            pwmconf: self.pwmconf,
            current,
            powerdown: Tpowerdown::from_write(u32::from(powerdown.code))?,
            tpwmthrs: Tpwmthrs::from_write(pwm_threshold)?,
            tcoolthrs: Tcoolthrs::from_write(cool_threshold)?,
            sgthrs,
            coolconf,
            stopped: Vactual::from_write(0)?,
            disabled_coolconf: Coolconf::from_write(0)?,
            disabled_tcoolthrs: Tcoolthrs::from_write(0)?,
            run,
            hold,
            powerdown_delay: powerdown.microseconds,
            hold_delay: hold_delay.microseconds,
            motion: self.motion,
        })
    }
}

/// Ordered application stages. Confirmed prefix is historical evidence,
/// not a guarantee of current hardware state after failure or reset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    Preflight,
    StopVelocity,
    DisableChopper,
    DisableCoolstep,
    DisableStall,
    Global,
    Current,
    Powerdown,
    Pwm,
    PwmThreshold,
    StallSensitivity,
    CoolThreshold,
    Coolstep,
    FinalChopper,
    FinalCheck,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApplyCause<E> {
    Bus(BusError<E>),
    EnablePinActive,
    SpreadPinHigh,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ApplyError<E> {
    pub stage: Stage,
    pub confirmed_writes: u8,
    pub cause: ApplyCause<E>,
}

/// Number of confirmed writes; not permission to energize the motor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppliedConfig {
    pub confirmed_writes: u8,
}
