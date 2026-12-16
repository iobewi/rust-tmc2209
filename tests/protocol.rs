use rust_tmc2209::{
    address::Address,
    crc::crc8,
    datagram::{read_request, write_request, EncodeError, RegisterAddress},
    decoder::{DecodeError, Decoder, Event, Reply},
};

// Independent polynomial division: append eight zero bits to the input
// bit stream, then reduce using the full degree-eight polynomial.
fn oracle(bytes: &[u8]) -> u8 {
    let mut remainder = 0u16;
    for byte in bytes.iter().map(|b| b.reverse_bits()).chain([0]) {
        for i in (0..8).rev() {
            remainder = (remainder << 1) | u16::from((byte >> i) & 1);
            if remainder & 0x100 != 0 {
                remainder ^= 0x107;
            }
        }
    }
    u8::try_from(remainder).unwrap()
}

fn reg(value: u8) -> RegisterAddress {
    RegisterAddress::new(value).unwrap()
}

fn reply(register: u8, value: u32) -> [u8; 8] {
    let [a, b, c, d] = value.to_be_bytes();
    let mut frame = [5, 255, register, a, b, c, d, 0];
    frame[7] = oracle(&frame[..7]);
    frame
}

#[test]
fn crc_exhaustive_single_and_double_bytes() {
    assert_eq!(crc8(&[]), 0);
    for a in 0..=u8::MAX {
        assert_eq!(crc8(&[a]), oracle(&[a]));
        for b in 0..=u8::MAX {
            assert_eq!(crc8(&[a, b]), oracle(&[a, b]));
        }
    }
    for bytes in [[0; 7], [255; 7], [5, 0, 0x90, 1, 2, 3, 4]] {
        assert_eq!(crc8(&bytes), oracle(&bytes));
    }
}

#[test]
fn address_and_register_domains() {
    for v in 0..=u8::MAX {
        assert_eq!(Address::new(v).map(Address::get).ok(), (v < 4).then_some(v));
        assert_eq!(
            RegisterAddress::new(v).map(RegisterAddress::get).ok(),
            (v < 128).then_some(v)
        );
    }
}

#[test]
fn exact_requests_and_otp_exclusion() {
    for slave in 0..4 {
        let address = Address::new(slave).unwrap();
        for r in 0..128 {
            let mut expected = [5, slave, r, 0];
            expected[3] = oracle(&expected[..3]);
            assert_eq!(read_request(address, reg(r)), expected);
            for value in [0u32, 1, 0x01234567, 0x80000000, u32::MAX] {
                if r == 4 {
                    assert_eq!(
                        write_request(address, reg(r), value),
                        Err(EncodeError::OtpProgrammingExcluded)
                    );
                } else {
                    let [a, b, c, d] = value.to_be_bytes();
                    let mut expected = [5, slave, r + 128, a, b, c, d, 0];
                    expected[7] = oracle(&expected[..7]);
                    assert_eq!(write_request(address, reg(r), value), Ok(expected));
                }
            }
        }
    }
}

#[test]
fn every_fragmentation_partition() {
    let frame = reply(0x10, 0x0500ff05);
    let expected = Event::Reply(Reply {
        register: reg(0x10),
        value: 0x0500ff05,
    });
    for mask in 0..128u8 {
        let mut decoder = Decoder::new(reg(0x10));
        let mut start = 0;
        for end in 1..=8 {
            if end == 8 || mask & (1 << (end - 1)) != 0 {
                for (i, &byte) in frame[start..end].iter().enumerate() {
                    let event = decoder.push(byte);
                    assert_eq!(
                        event,
                        if start + i == 7 {
                            expected
                        } else {
                            Event::Pending
                        }
                    );
                }
                start = end;
            }
        }
        assert_eq!(decoder.pending_len(), 0);
    }
}

#[test]
fn malformed_frames_and_recovery() {
    let good = reply(0x10, 0x12345678);
    for (index, bad) in [(0, 0x15), (1, 0), (2, 0x90), (2, 0x11), (7, good[7] ^ 1)] {
        let mut frame = good;
        frame[index] = bad;
        if index != 7 {
            frame[7] = oracle(&frame[..7]);
        }
        let mut decoder = Decoder::new(reg(0x10));
        let mut rejected = false;
        for byte in frame {
            match decoder.push(byte) {
                Event::Rejected(_) => rejected = true,
                Event::Pending => {}
                Event::Reply(_) => panic!("malformed reply accepted"),
            }
        }
        assert!(rejected);
        for (i, byte) in good.into_iter().enumerate() {
            let event = decoder.push(byte);
            if i == 7 {
                assert!(matches!(event, Event::Reply(_)));
            } else {
                assert!(!matches!(event, Event::Reply(_)));
            }
        }
    }
}

#[test]
fn truncated_reset_and_consecutive_frames() {
    let good = reply(0x10, 0x12345678);
    for n in 0..8 {
        let mut decoder = Decoder::new(reg(0x10));
        for &byte in &good[..n] {
            assert_eq!(decoder.push(byte), Event::Pending);
        }
        assert_eq!(decoder.pending_len(), n);
        decoder.reset();
        assert_eq!(decoder.pending_len(), 0);
        for _ in 0..2 {
            for (i, byte) in good.into_iter().enumerate() {
                let event = decoder.push(byte);
                assert_eq!(matches!(event, Event::Reply(_)), i == 7);
            }
        }
    }
}

#[test]
fn overlapping_sync_and_noise() {
    let good = reply(0x10, 0x12345678);
    let mut decoder = Decoder::new(reg(0x10));
    assert_eq!(decoder.push(0xaa), Event::Rejected(DecodeError::Sync(0xaa)));
    assert_eq!(decoder.push(5), Event::Pending);
    for (i, byte) in good.into_iter().enumerate() {
        let event = decoder.push(byte);
        assert!(decoder.pending_len() <= 7);
        if i == 6 {
            assert_eq!(event, Event::Rejected(DecodeError::MasterAddress(5)));
        } else if i == 7 {
            assert!(matches!(event, Event::Reply(_)));
        } else {
            assert_eq!(event, Event::Pending);
        }
    }
}
