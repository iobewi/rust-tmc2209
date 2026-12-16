use rust_tmc2209::{
    diagnostics::{DriverStatus, GlobalStatus, Pins, RawDiagnostics, StallSample, StepSample},
    registers::{DrvStatus, Gstat, Ioin, Mscnt, Mscuract, PwmAuto, PwmScale, SgResult, Tstep},
};

#[test]
fn global_status_flags() {
    for word in 0..8 {
        let status = GlobalStatus::from(Gstat::from_observed(word));
        assert_eq!(status.reset, word & 1 != 0);
        assert_eq!(status.driver_error, word & 2 != 0);
        assert_eq!(status.charge_pump_undervoltage, word & 4 != 0);
    }
}

#[test]
fn driver_flags_and_current_scale() {
    for bit in 0..32 {
        let value = 1u32 << bit;
        let status = DriverStatus::from(DrvStatus::from_observed(value));
        assert_eq!(status.overtemperature_warning, bit == 0);
        assert_eq!(status.overtemperature_shutdown, bit == 1);
        assert_eq!(status.phase_a.short_to_ground, bit == 2);
        assert_eq!(status.phase_b.short_to_ground, bit == 3);
        assert_eq!(status.phase_a.short_to_supply, bit == 4);
        assert_eq!(status.phase_b.short_to_supply, bit == 5);
        assert_eq!(status.phase_a.open_load_indication, bit == 6);
        assert_eq!(status.phase_b.open_load_indication, bit == 7);
        assert_eq!(status.temperature_120_flag, bit == 8);
        assert_eq!(status.temperature_143_flag, bit == 9);
        assert_eq!(status.temperature_150_flag, bit == 10);
        assert_eq!(status.temperature_157_flag, bit == 11);
        assert_eq!(status.current_scale_code, (value >> 16) & 31);
        assert_eq!(status.stealthchop, bit == 30);
        assert_eq!(status.standstill, bit == 31);
        assert_eq!(status.fault_indicated(), (1..=5).contains(&bit));
    }
}

#[test]
fn pin_flags() {
    for bit in 0..32 {
        let value = 1u32 << bit;
        let pins = Pins::from(Ioin::from_observed(value));
        assert_eq!(pins.enn_high, bit == 0);
        assert_eq!(pins.ms1, bit == 2);
        assert_eq!(pins.ms2, bit == 3);
        assert_eq!(pins.diag, bit == 4);
        assert_eq!(pins.pdn_uart, bit == 6);
        assert_eq!(pins.step, bit == 7);
        assert_eq!(pins.spread, bit == 8);
        assert_eq!(pins.dir, bit == 9);
        assert_eq!(pins.version, value >> 24);
    }
}

#[test]
fn stall_encoding_and_step_saturation() {
    for raw in 0..1024 {
        let expected = if raw <= 510 && raw % 2 == 0 {
            StallSample::Encoded(raw)
        } else {
            StallSample::InvalidEncoding(raw)
        };
        assert_eq!(StallSample::from(SgResult::from_observed(raw)), expected);
    }
    assert_eq!(
        StallSample::from(SgResult::from_observed(1 << 31)),
        StallSample::InvalidEncoding(1 << 31)
    );
    for raw in [0, 1, 0xffffe] {
        assert_eq!(
            StepSample::from(Tstep::from_observed(raw)),
            StepSample::Count(raw)
        );
    }
    assert_eq!(
        StepSample::from(Tstep::from_observed(0xfffff)),
        StepSample::Saturated
    );
}

#[test]
fn sequencer_and_pwm_codes() {
    let raw = RawDiagnostics {
        gstat_before: Gstat::from_observed(2),
        driver: DrvStatus::from_observed(0x401f0001),
        pins: Ioin::from_observed(0x21000001),
        stall: SgResult::from_observed(510),
        step: Tstep::from_observed(0xfffff),
        position: Mscnt::from_observed(1023),
        phase_targets: Mscuract::from_observed(0x00ff0101),
        pwm_scale: PwmScale::from_observed(0x01ff00ab),
        pwm_auto: PwmAuto::from_observed(0x00cd00ef),
        gstat_after: Gstat::from_observed(4),
    };
    assert!(raw.global_before().driver_error);
    assert!(raw.global_after().charge_pump_undervoltage);
    assert_eq!(raw.sequencer().electrical_index, 1023);
    assert_eq!(raw.sequencer().phase_a_target, 255);
    assert_eq!(raw.sequencer().phase_b_target, -255);
    assert_eq!(raw.pwm_status().scale_sum, 0xab);
    assert_eq!(raw.pwm_status().scale_auto, -1);
    assert_eq!(raw.pwm_status().offset_auto, 0xef);
    assert_eq!(raw.pwm_status().gradient_auto, 0xcd);
    assert_eq!(raw.pin_status().version, 0x21);
    assert!(raw.driver_status().stealthchop);
    assert_eq!(raw.stall_sample(), StallSample::Encoded(510));
    assert_eq!(raw.step_sample(), StepSample::Saturated);
}
