//! Two deliberately distinct profiles for an inhibited, motor-free bench.
//! These are register test vectors, not motor-specific tuning.
use rust_tmc2209::{
    config::{ChopperMode, ConfigError, MotionMode, MotorConfig, PreparedConfig},
    helpers::current::{Reference, Vsense},
    registers::{Chopconf, Pwmconf},
};

pub fn prepare() -> Result<[PreparedConfig; 2], ConfigError> {
    let a = MotorConfig {
        sense_microohms: 110_000,
        vsense: Vsense::High,
        reference: Reference::Internal,
        clock_hz: 12_000_000,
        run_rms_microamps: 900_000,
        hold_rms_microamps: 450_000,
        microsteps: 16,
        interpolate: true,
        reverse: false,
        chopper: ChopperMode::StealthChop {
            upper_step_millihz: None,
        },
        motion: MotionMode::StepDir {
            double_edge: false,
            filter: true,
        },
        powerdown_min_microseconds: 50_000,
        hold_delay_min_microseconds: 25_000,
        chopconf: Chopconf::from_write(0x10010053)?,
        pwmconf: Pwmconf::from_write(0xc10d0024)?,
        stall: None,
    };
    let b = MotorConfig {
        run_rms_microamps: 750_000,
        hold_rms_microamps: 375_000,
        microsteps: 32,
        motion: MotionMode::StepDir {
            double_edge: false,
            filter: false,
        },
        powerdown_min_microseconds: 75_000,
        hold_delay_min_microseconds: 50_000,
        pwmconf: Pwmconf::from_write(0xc10d0020)?,
        ..a
    };
    Ok([a.prepare()?, b.prepare()?])
}
