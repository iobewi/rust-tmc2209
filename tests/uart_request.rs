use rust_tmc2209::{
    address::Address,
    crc,
    datagram::{read_request, write_request, RegisterAddress},
    transport,
};

// This test exercises request parsing only, independent of bench profiles.
#[allow(dead_code)]
#[path = "../src/adapter/request.rs"]
mod request;
use request::Request;

#[test]
fn request_kind_is_decided_by_valid_outbound_datagram() {
    for node in 0..4 {
        let address = Address::new(node).unwrap();
        for reg in 0..=0x7f {
            let register = RegisterAddress::new(reg).unwrap();
            let read = read_request(address, register);
            assert_eq!(Request::parse(&read), Some(Request::Read));
            if reg != 4 {
                let write = write_request(address, register, 0x0500066f).unwrap();
                assert_eq!(Request::parse(&write), Some(Request::Write));
                let mut invalid = write;
                invalid[7] ^= 1;
                assert_eq!(Request::parse(&invalid), None);
            }
        }
    }
}

#[test]
fn malformed_request_cannot_select_write_window() {
    let mut bad = [5, 0, 3, 0, 0, 2, 0, 0];
    bad[7] = crc::crc8(&bad[..7]);
    assert_eq!(Request::parse(&bad), None);
    bad[2] |= 0x80;
    bad[1] = 4;
    bad[7] = crc::crc8(&bad[..7]);
    assert_eq!(Request::parse(&bad), None);
    bad[1] = 0;
    bad[0] = 0x55;
    bad[7] = crc::crc8(&bad[..7]);
    assert_eq!(Request::parse(&bad), None);
    let mut short = [5, 0, 0x83, 0];
    short[3] = crc::crc8(&short[..3]);
    assert_eq!(Request::parse(&short), None);
    assert_eq!(Request::parse(&[]), None);
    assert_eq!(Request::parse(&[5, 0, 3]), None);
}
