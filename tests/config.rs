use rust_tmc2209::{
    config::{ChopperMode, ConfigError, MotionMode, MotorConfig, StallConfig},
    helpers::current::{Reference, Vsense},
    registers::{Chopconf, Coolconf, Pwmconf},
};

fn config() -> MotorConfig {
    MotorConfig {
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
            upper_step_millihz: Some(2_000_000),
        },
        motion: MotionMode::StepDir {
            double_edge: false,
            filter: true,
        },
        powerdown_min_microseconds: 50_000,
        hold_delay_min_microseconds: 25_000,
        chopconf: Chopconf::from_write(0x10010053).unwrap(),
        pwmconf: Pwmconf::from_write(0xc10d0024).unwrap(),
        stall: None,
    }
}

#[test]
fn prepare_physical_words() {
    let prepared = config().prepare().unwrap();
    assert_eq!(prepared.gconf().raw(), 0x1c0);
    assert_eq!(prepared.chopconf().raw(), 0x14010053);
    assert_eq!(prepared.run().code, 15);
    assert_eq!(prepared.hold().code, 7);
    assert_eq!(prepared.current().raw(), 0x20f07);
    assert_eq!(prepared.powerdown().value(), 3);
    assert_eq!(prepared.tpwmthrs().value(), 375);
    assert_eq!(prepared.tcoolthrs().value(), 0);
    assert_eq!(prepared.coolconf().raw(), 0);
}

#[test]
fn prepare_motion_modes() {
    let mut input = config();
    input.chopper = ChopperMode::SpreadCycle;
    input.motion = MotionMode::InternalVelocity;
    input.reverse = true;
    input.vsense = Vsense::Low;
    input.reference = Reference::AnalogMicrovolts(2_500_000);
    input.run_rms_microamps = 800_000;
    let prepared = input.prepare().unwrap();
    assert_eq!(prepared.gconf().raw(), 0xed);
    assert_eq!(prepared.chopconf().vsense(), 1);
    assert_eq!(prepared.tpwmthrs().value(), 0);
    assert_eq!(prepared.motion(), MotionMode::InternalVelocity);
    for code in 0..=8 {
        input.microsteps = 256 >> code;
        assert_eq!(input.prepare().unwrap().chopconf().mres(), code);
    }
}

#[test]
fn reject_inconsistent_configuration() {
    let mut input = config();
    input.hold_rms_microamps = 900_001;
    assert_eq!(input.prepare(), Err(ConfigError::HoldAboveRun));
    input = config();
    input.motion = MotionMode::StepDir {
        double_edge: true,
        filter: true,
    };
    assert_eq!(input.prepare(), Err(ConfigError::IncompatibleStepFilter));
    input = config();
    input.powerdown_min_microseconds = 0;
    assert_eq!(input.prepare(), Err(ConfigError::AutomaticTuningDelay));
    input = config();
    input.chopconf = input.chopconf.with_toff(0).unwrap();
    assert_eq!(input.prepare(), Err(ConfigError::DisabledChopper));
    input = config();
    input.chopconf = input.chopconf.with_diss2g(1).unwrap();
    assert_eq!(input.prepare(), Err(ConfigError::ProtectionDisabled));
    input = config();
    input.pwmconf = input.pwmconf.with_pwm_autoscale(0).unwrap();
    assert_eq!(input.prepare(), Err(ConfigError::UnsupportedPwmMode));
}

#[test]
fn stall_window_and_coolstep_current() {
    let mut input = config();
    let mut stall = StallConfig {
        lower_step_millihz: 1_000_000,
        sensitivity: 100,
        coolconf: Coolconf::from_write(1).unwrap(),
    };
    input.stall = Some(stall);
    let prepared = input.prepare().unwrap();
    assert_eq!(prepared.tcoolthrs().value(), 750);
    assert_eq!(prepared.sgthrs().value(), 100);
    assert_eq!(prepared.coolconf().semin(), 1);
    stall.lower_step_millihz = 2_000_000;
    input.stall = Some(stall);
    assert_eq!(input.prepare(), Err(ConfigError::EmptyStallWindow));
    stall.lower_step_millihz = 1_000_000;
    stall.coolconf = stall.coolconf.with_seimin(1).unwrap();
    input.stall = Some(stall);
    assert_eq!(input.prepare(), Err(ConfigError::CoolstepCurrent));
    input.chopper = ChopperMode::SpreadCycle;
    assert_eq!(input.prepare(), Err(ConfigError::StallMode));
}
