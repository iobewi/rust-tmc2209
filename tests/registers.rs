use rust_tmc2209::registers::*;

#[test]
fn complete_addresses() {
    let expected = [
        0, 1, 2, 3, 4, 5, 6, 7, 16, 17, 18, 19, 20, 34, 64, 65, 66, 106, 107, 108, 111,
        112, 113, 114,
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
        let register = Vactual::from_write(0).unwrap().with_velocity(value).unwrap();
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
