use rust_tmc2209::helpers::{
    current::{CurrentModel, Reference, Vsense},
    microsteps, timing, velocity, ConversionError,
};

#[test]
fn current_nominal_and_limits() {
    let model = CurrentModel::new(110_000, Vsense::High, Reference::Internal).unwrap();
    let full = model.estimate(31).unwrap();
    assert_eq!(full.peak_microamps.floor(), 2_500_000);
    assert_eq!(full.rms_lower_microamps.floor(), 1_767_766);
    assert_eq!(full.rms_upper_microamps.ceil(), 1_767_767);
    assert_eq!(model.peak_limit(1_250_000).unwrap().code, 15);
    assert_eq!(model.rms_limit(900_000).unwrap().code, 15);
    assert_eq!(model.rms_limit(0), Err(ConversionError::BelowMinimum));
    assert_eq!(model.estimate(32), Err(ConversionError::OutOfRange));
}

#[test]
fn current_analog_scaling() {
    let full = CurrentModel::new(110_000, Vsense::Low, Reference::Internal)
        .unwrap()
        .estimate(31)
        .unwrap();
    let half = CurrentModel::new(110_000, Vsense::Low, Reference::AnalogMicrovolts(1_250_000))
        .unwrap()
        .estimate(31)
        .unwrap();
    assert_eq!(
        full.peak_microamps.numerator(),
        2 * half.peak_microamps.numerator()
    );
    assert_eq!(
        full.peak_microamps.denominator(),
        half.peak_microamps.denominator()
    );
    assert!(CurrentModel::new(0, Vsense::High, Reference::Internal).is_err());
    assert!(CurrentModel::new(1, Vsense::High, Reference::AnalogMicrovolts(2_500_001)).is_err());
}

#[test]
fn all_mres_codes() {
    for code in 0..=u8::MAX {
        if code <= 8 {
            let steps = microsteps::from_mres(code).unwrap();
            assert_eq!(steps, 256 >> code);
            assert_eq!(microsteps::to_mres(steps), Ok(code));
        } else {
            assert!(microsteps::from_mres(code).is_err());
        }
    }
    assert!(microsteps::to_mres(3).is_err());
}

#[test]
fn velocity_direction_and_units() {
    let setting = velocity::from_milli_rpm(-60_000, 12_000_000, 200, 16).unwrap();
    assert_eq!(setting.code, -4474);
    assert_eq!(
        velocity::magnitude_rpm(setting, 200, 16).unwrap().nearest(),
        60
    );
    assert_eq!(velocity::decode(0, 12_000_000).unwrap().code, 0);
    assert!(velocity::decode(-8_388_608, 12_000_000).is_err());
    assert_eq!(
        velocity::from_milli_microsteps_per_second(1, 12_000_000),
        Err(ConversionError::BelowMinimum)
    );
    assert!(velocity::from_milli_rpm(i64::MIN, 1, u32::MAX, 256).is_err());
}

#[test]
fn delay_and_threshold() {
    assert_eq!(
        timing::powerdown(20, 12_000_000)
            .unwrap()
            .microseconds
            .nearest(),
        436_907
    );
    assert_eq!(
        timing::powerdown_at_least(436_907, 12_000_000)
            .unwrap()
            .code,
        21
    );
    assert_eq!(
        timing::hold_reduction(4, 31, 16, 16_000_000)
            .unwrap()
            .nearest(),
        983_040
    );
    assert_eq!(
        timing::step_time(1_000_000, 12_000_000, 16),
        Ok(timing::StepTime::Count(750))
    );
    assert_eq!(
        timing::step_time(0, 12_000_000, 16),
        Ok(timing::StepTime::Saturated)
    );
    assert_eq!(timing::threshold(1_000_000, 12_000_000, 16), Ok(750));
    assert_eq!(
        timing::threshold_step_hz(750, 12_000_000, 16)
            .unwrap()
            .nearest(),
        1000
    );
    assert!(timing::hold_delay(16, 12_000_000).is_err());
    assert!(timing::powerdown_at_least(u64::MAX, u32::MAX).is_err());
}
