//! Independent literal vectors from TMC2209 Rev. 1.09 (verified reference).
//! No expected value is obtained from a register descriptor or helper.
use rust_tmc2209::{
    address::Address,
    crc::crc8,
    datagram::{read_request, write_request, RegisterAddress},
    decoder::{Decoder, Event},
    helpers::{
        current::{CurrentModel, Reference, Vsense},
        timing, velocity, ConversionError,
    },
    registers::{self, Chopconf, Gconf, IholdIrun, Nodeconf, Vactual},
};

#[test]
fn tmc24_literal_uart_vectors() {
    // Chapter 4.1-4.2: manually laid-out frames, CRC values obtained by
    // polynomial division with the input byte bits reversed, not crc8().
    let reg = |value| RegisterAddress::new(value).unwrap();
    let addr = |value| Address::new(value).unwrap();
    assert_eq!(read_request(addr(0), reg(0)), [0x05, 0, 0, 0x48]);
    assert_eq!(read_request(addr(3), reg(6)), [0x05, 3, 6, 0x82]);
    assert_eq!(
        write_request(addr(1), reg(0x10), 0x00011f10).unwrap(),
        [0x05, 1, 0x90, 0, 1, 0x1f, 0x10, 0x33]
    );
    assert_eq!(
        write_request(addr(0), reg(0x22), 0).unwrap(),
        [0x05, 0, 0xa2, 0, 0, 0, 0, 0x0e]
    );
    let frame = [0x05, 0xff, 0x06, 0x21, 0, 0, 0x0c, 0xd1];
    assert_eq!(crc8(&frame[..7]), 0xd1);
    let mut decoder = Decoder::new(reg(6));
    let mut event = Event::Pending;
    for byte in frame {
        event = decoder.push(byte);
    }
    assert!(
        matches!(event, Event::Reply(reply) if reply.value == 0x2100000c && reply.register == reg(6))
    );
}

#[test]
fn tmc24_write_masks_from_register_tables() {
    // Pages 23–37. Policy exceptions: TEST_MODE excluded (GCONF bit 9),
    // GSTAT UV_CP is live, OTP programming excluded entirely. Independently
    // transcribe bit *positions*, including all read-only registers.
    let expected: [(u8, u32); 24] = [
        (0x00, 0x1ff),
        (0x01, 3),
        (0x02, 0),
        (0x03, 0xf00),
        (0x04, 0),
        (0x05, 0),
        (0x06, 0),
        (0x07, 0x31f),
        (0x10, 0xf1f1f),
        (0x11, 0xff),
        (0x12, 0),
        (0x13, 0xfffff),
        (0x14, 0xfffff),
        (0x22, 0xffffff),
        (0x40, 0xff),
        (0x41, 0),
        (0x42, 0xef6f),
        (0x6a, 0),
        (0x6b, 0),
        (0x6c, 0xff0387ff),
        (0x6f, 0),
        (0x70, 0xff3fffff),
        (0x71, 0),
        (0x72, 0),
    ];
    for (address, mask) in expected {
        let descriptor = registers::descriptor(address).unwrap();
        assert_eq!(descriptor.write_mask, mask, "register {address:#04x}");
    }
    // Independent one-hot field placement assertions (not round-tripping
    // getters/setters exclusively, which could share the same shift error).
    assert_eq!(
        Gconf::from_write(0).unwrap().with_shaft(1).unwrap().raw(),
        0x08
    );
    assert_eq!(Gconf::from_observed(0x80).mstep_reg_select(), 1);
    assert_eq!(
        Nodeconf::from_write(0)
            .unwrap()
            .with_senddelay(7)
            .unwrap()
            .raw(),
        0x700
    );
    let current = IholdIrun::from_write(0x000a1307).unwrap();
    assert_eq!(
        (current.ihold(), current.irun(), current.iholddelay()),
        (7, 19, 10)
    );
    let chopper = Chopconf::from_observed(0x25028053);
    assert_eq!(
        (
            chopper.toff(),
            chopper.hstrt(),
            chopper.hend(),
            chopper.vsense(),
            chopper.mres(),
            chopper.dedge()
        ),
        (3, 5, 0, 1, 5, 1)
    );
    assert_eq!(Vactual::from_write(0xfffffe).unwrap().velocity(), -2);
}

#[test]
fn tmc24_physical_vectors_and_rounding_boundaries() {
    // Chapter 9 external-Rsense formula evaluated independently in decimal
    // arithmetic (60 significant digits); peak floor, RMS floor/ceil, uA.
    for (rs, sense, reference, code, peak, rms_floor, rms_ceil) in [
        (
            110_000,
            Vsense::High,
            Reference::Internal,
            0,
            78_125,
            55_242,
            55_243,
        ),
        (
            120_000,
            Vsense::Low,
            Reference::Internal,
            7,
            321_428,
            227_284,
            227_285,
        ),
        (
            150_000,
            Vsense::High,
            Reference::AnalogMicrovolts(1_250_000),
            15,
            477_941,
            337_955,
            337_956,
        ),
        (
            220_000,
            Vsense::Low,
            Reference::AnalogMicrovolts(2_000_000),
            31,
            600_000,
            424_264,
            424_265,
        ),
    ] {
        let actual = CurrentModel::new(rs, sense, reference)
            .unwrap()
            .estimate(code)
            .unwrap();
        assert_eq!(actual.peak_microamps.floor(), peak);
        assert_eq!(actual.rms_lower_microamps.floor(), rms_floor);
        assert_eq!(actual.rms_upper_microamps.ceil(), rms_ceil);
    }
    // Chapter 14: at 8,388,608 Hz each code represents exactly 0.5 µstep/s.
    // Explicit independent tie vectors verify the driver's rounding policy.
    for (speed, code) in [
        (0, 0),
        (250, 1),
        (749, 1),
        (750, 2),
        (751, 2),
        (-250, -1),
        (-749, -1),
        (-750, -2),
    ] {
        assert_eq!(
            velocity::from_milli_microsteps_per_second(speed, 8_388_608)
                .unwrap()
                .code(),
            code
        );
    }
    assert_eq!(
        velocity::from_milli_microsteps_per_second(249, 8_388_608),
        Err(ConversionError::BelowMinimum)
    );
    // Page 28: one 262144-cycle interval is exactly 31,250 us at that clock.
    for (us, code) in [(31_249, 1), (31_250, 1), (31_251, 2)] {
        assert_eq!(
            timing::powerdown_at_least(us, 8_388_608).unwrap().code,
            code
        );
    }
}
