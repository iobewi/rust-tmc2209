use rust_tmc2209::registers::*;

#[test]
fn complete_addresses() {
    let expected = [
        0, 1, 2, 3, 4, 5, 6, 7, 16, 17, 18, 19, 20, 34, 64, 65, 66, 106, 107, 108, 111, 112, 113,
        114,
    ];
    assert_eq!(REGISTERS.len(), expected.len());
    for address in 0..=u8::MAX {
        assert_eq!(descriptor(address).is_some(), expected.contains(&address));
    }
}

#[test]
fn permission_and_reserved_bits() {
    assert_eq!(OtpProg::DESCRIPTOR.write_mask, 0);
    assert_eq!(GstatClear::new(true, false).write_bits(), 1);
    assert_eq!(GstatClear::new(false, true).write_bits(), 2);
    assert_eq!(GstatClear::new(true, true).write_bits(), 3);
    assert_eq!(Nodeconf::from_write(0x200).unwrap().senddelay(), 2);
    assert!(Nodeconf::from_write(1).is_err());
    assert!(Gconf::from_write(0x200).is_err());
    assert!(Chopconf::from_write(0x09000000).is_err());
    assert!(Pwmconf::from_write(0).is_err());
}

#[test]
fn signed_fields() {
    for value in [-8388607, -1, 0, 1, 8388607] {
        let register = Vactual::from_write(0)
            .unwrap()
            .with_velocity(value)
            .unwrap();
        assert_eq!(register.velocity(), value);
    }
    assert!(Vactual::from_write(0x800000).is_err());
    assert_eq!(Mscuract::from_observed(0x010101ff).cur_a(), -255);
    assert_eq!(Mscuract::from_observed(0x010101ff).cur_b(), -1);
    assert_eq!(PwmScale::from_observed(0x01ff0000).pwm_scale_auto(), -1);
}

#[test]
fn observation_preserves_bits_and_write_revalidates() {
    let value = Gconf::from_observed(u32::MAX);
    assert_eq!(value.raw(), u32::MAX);
    assert!(value.write_bits().is_err());
    assert_eq!(DrvStatus::from_observed(0xc01f0fff).cs_actual(), 31);
}

#[test]
fn chopconf_combinations() {
    for toff in 0..16 {
        for tbl in 0..4 {
            for hend in 0..16 {
                for hstrt in 0..8 {
                    let raw = toff | (tbl << 15) | (hend << 7) | (hstrt << 4);
                    let valid = (toff != 1 || tbl >= 2) && hend + hstrt <= 18;
                    assert_eq!(Chopconf::from_write(raw).is_ok(), valid);
                    assert_eq!(Chopconf::from_observed(raw).write_bits().is_ok(), valid);
                }
            }
        }
    }
}

#[test]
fn otp_and_reset_evidence() {
    let otp = OtpRead::from_observed(0x100);
    assert!(matches!(
        otp.mode(),
        OtpMode::StealthChop { pwm_grad: 1, .. }
    ));
    assert_eq!(otp.reset_evidence(0x70).unwrap().value & 0xff00, 0x1000);
    let otp = OtpRead::from_observed(0x800100);
    assert!(matches!(
        otp.mode(),
        OtpMode::SpreadCycle {
            chopconf_3_0: 1,
            ..
        }
    ));
    assert_eq!(otp.reset_evidence(0x6c).unwrap().value & 15, 1);
    assert_eq!(otp.reset_evidence(0x00).unwrap().value, 0x105);
    assert_eq!(otp.reset_evidence(0x10).unwrap().value, 0x11f10);
    assert_eq!(otp.reset_evidence(0x01).unwrap().known_mask, 1);
    assert_eq!(otp.reset_evidence(0x01).unwrap().value, 1);
}

#[test]
fn stallguard_observation_domain() {
    for raw in 0..1024 {
        let result = SgResult::from_observed(raw);
        assert_eq!(result.raw(), raw);
        assert_eq!(result.is_physical(), raw <= 510 && raw % 2 == 0);
    }
}

#[test]
fn tmc23_factory_trim_expert_encoded_fields() {
    // Datasheet p. 25: independent register mask 0x31f.
    for clock in 0..32 {
        for thermal in 0..4 {
            let word = clock | (thermal << 8);
            let reg = FactoryConf::from_write(word).unwrap();
            assert_eq!(reg.fclktrim(), clock);
            assert_eq!(reg.ottrim(), thermal);
            assert_eq!(reg.write_bits(), Ok(word));
        }
    }
    assert!(FactoryConf::from_write(0x20).is_err());
    assert!(FactoryConf::from_write(0x400).is_err());
}
