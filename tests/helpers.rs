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
    assert_eq!(setting.code(), -4474);
    assert_eq!(
        velocity::magnitude_rpm(setting, 200, 16).unwrap().nearest(),
        60
    );
    assert_eq!(velocity::decode(0, 12_000_000).unwrap().code(), 0);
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

#[test]
fn velocity_setting_invariants() {
    for code in [-8_388_607, -1, 0, 1, 8_388_607] {
        let setting = velocity::decode(code, u32::MAX).unwrap();
        assert_eq!(setting.code(), code);
        let speed = setting.magnitude_microsteps_per_second();
        assert_eq!(
            speed.numerator(),
            u128::from(code.unsigned_abs()) * u128::from(u32::MAX)
        );
        assert_eq!(speed.denominator(), 1 << 24);
        let rpm = velocity::magnitude_rpm(setting, u32::MAX, 256).unwrap();
        assert_eq!(
            rpm.denominator(),
            (1u128 << 24) * u128::from(u32::MAX) * 256
        );
        assert_eq!(rpm.numerator(), speed.numerator() * 60);
        assert_eq!(speed.numerator() == 0, code == 0);
    }
}

#[test]
fn full_scale_fractional_limits() {
    let model = CurrentModel::new(123_457, Vsense::High, Reference::Internal).unwrap();
    let full = model.estimate(31).unwrap();
    assert_eq!(full.peak_microamps.floor(), 2_265_487);
    assert_eq!(
        model.peak_limit(2_265_488),
        Err(ConversionError::AboveMaximum)
    );
    assert_eq!(model.peak_limit(2_265_487).unwrap().code, 30);
    let rms_floor = u32::try_from(full.rms_lower_microamps.floor()).unwrap();
    assert_eq!(model.rms_limit(rms_floor).unwrap().code, 30);
    assert_eq!(
        model.rms_limit(rms_floor + 1),
        Err(ConversionError::AboveMaximum)
    );

    let zero = CurrentModel::new(110_000, Vsense::Low, Reference::AnalogMicrovolts(0)).unwrap();
    assert_eq!(zero.peak_limit(0).unwrap().code, 31);
    assert_eq!(zero.rms_limit(0).unwrap().code, 31);
    assert_eq!(zero.peak_limit(1), Err(ConversionError::AboveMaximum));
    assert_eq!(zero.rms_limit(1), Err(ConversionError::AboveMaximum));
}

#[test]
fn vsense_bit_mapping() {
    use rust_tmc2209::registers::Chopconf;
    for bit in 0..=u8::MAX {
        match bit {
            0 | 1 => {
                let sense = Vsense::from_bit(bit).unwrap();
                assert_eq!(sense.bit(), bit);
                assert_eq!(sense.microvolts(), if bit == 0 { 325_000 } else { 180_000 });
                let register = Chopconf::from_write(u32::from(sense.bit()) << 17).unwrap();
                assert_eq!(register.vsense(), u32::from(bit));
            }
            _ => assert_eq!(Vsense::from_bit(bit), Err(ConversionError::OutOfRange)),
        }
    }
}

#[test]
fn tmc23_reference_vectors() {
    // Datasheet pp. 28, 33, 65: independently calculated event rates.
    // 1 kHz full STEP cycles at 1/16, one or two active edges.
    for (events_millihz, expected) in [(1_000_000, 750), (2_000_000, 375)] {
        assert_eq!(
            timing::step_time(events_millihz, 12_000_000, 16),
            Ok(timing::StepTime::Count(expected))
        );
        assert_eq!(
            timing::threshold(events_millihz, 12_000_000, 16),
            Ok(expected)
        );
    }
    // Same physical normalized rate for 1/8 at 500 events/s and 1/16 at 1000.
    assert_eq!(
        timing::step_time(500_000, 12_000_000, 8),
        Ok(timing::StepTime::Count(750))
    );
    // Exact 16-event hysteresis grid: 800 -> 749 per datasheet.
    assert_eq!(
        timing::threshold_step_hz(800, 12_000_000, 16)
            .unwrap()
            .floor(),
        937
    );
    assert_eq!(
        timing::threshold_step_hz(749, 12_000_000, 16)
            .unwrap()
            .floor(),
        1001
    );
    // Floor and saturation: near 750.0, count must drop on faster input.
    assert_eq!(timing::threshold(1_000_001, 12_000_000, 16), Ok(749));
    assert_eq!(
        timing::threshold(1, 12_000_000, 256),
        Err(ConversionError::AboveMaximum)
    );
    assert_eq!(
        timing::threshold(u64::MAX, 12_000_000, 1),
        Err(ConversionError::BelowMinimum)
    );
    assert_eq!(
        timing::threshold(0, 12_000_000, 16),
        Err(ConversionError::Disabled)
    );
    // fCLK=2^24 means exactly 1 microstep/s per code; half-code ties away from zero.
    assert_eq!(
        velocity::from_milli_microsteps_per_second(1500, 16_777_216)
            .unwrap()
            .code(),
        2
    );
    assert_eq!(
        velocity::from_milli_microsteps_per_second(-1500, 16_777_216)
            .unwrap()
            .code(),
        -2
    );
    assert_eq!(
        velocity::from_milli_microsteps_per_second(8_388_607_000, 16_777_216)
            .unwrap()
            .code(),
        8_388_607
    );
    assert_eq!(
        velocity::from_milli_microsteps_per_second(8_388_608_000, 16_777_216),
        Err(ConversionError::AboveMaximum)
    );
}

#[test]
fn tmc23_maximum_threshold_and_saturated_step_time() {
    use rust_tmc2209::{
        diagnostics::StepSample,
        registers::{Tcoolthrs, Tstep},
    };

    // Synthetic clock 1,048,575 Hz at 256 microsteps, not a hardware profile:
    // 0.999, 1.000, 1.001 events/s give floor counts 1,049,624,
    // 1,048,575, 1,047,527 respectively.
    let clock = 1_048_575;
    assert_eq!(
        timing::threshold(999, clock, 256),
        Err(ConversionError::AboveMaximum)
    );
    assert_eq!(timing::threshold(1000, clock, 256), Ok(0xfffff));
    assert_eq!(timing::threshold(1001, clock, 256), Ok(1_047_527));
    assert_eq!(
        timing::threshold(0, clock, 256),
        Err(ConversionError::Disabled)
    );
    for rate in [0, 999, 1000] {
        assert_eq!(
            timing::step_time(rate, clock, 256),
            Ok(timing::StepTime::Saturated)
        );
    }
    assert_eq!(
        timing::step_time(1001, clock, 256),
        Ok(timing::StepTime::Count(1_047_527))
    );
    let threshold = Tcoolthrs::from_write(0xfffff).unwrap();
    assert_eq!(threshold.value(), 0xfffff);
    assert!(Tcoolthrs::from_write(0x100000).is_err());
    let step = Tstep::from_observed(0xfffff);
    // Nominal raw inequality holds, but the diagnostic remains saturated.
    assert!(threshold.value() >= step.value() && step.value() > 0);
    assert_eq!(StepSample::from(step), StepSample::Saturated);
    assert_eq!(
        timing::threshold_step_hz(0xfffff, clock, 256)
            .unwrap()
            .floor(),
        1
    );
}
