use rust_tmc2209::{
    address::Address,
    crc,
    datagram::{read_request, write_request, RegisterAddress},
    transport,
};

#[path = "../src/adapter/echo_capture.rs"]
mod echo_capture;
#[path = "../src/adapter/request.rs"]
mod request;
#[path = "../examples/esp32-s3/src/uart_profile.rs"]
mod uart_profile;

use echo_capture::{snapshot_valid, Capture, Plan};
use request::Request;
use uart_profile::{
    read_echo_headroom_us, BASELINE, FAST, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US,
};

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

#[test]
fn distinct_read_and_write_cutoffs_preserve_reset_bound() {
    for (profile, read_window, write_window) in [(BASELINE, 2360, 14740), (FAST, 800, 6580)] {
        let start = 100;
        for (kind, expected) in [(Request::Read, read_window), (Request::Write, write_window)] {
            assert_eq!(
                kind.cutoff(
                    start,
                    profile.timing,
                    profile.master_bit_min,
                    profile.slave_bit_min
                ),
                Some(start + expected)
            );
            assert_eq!(
                kind.cutoff(
                    u64::MAX,
                    profile.timing,
                    profile.master_bit_min,
                    profile.slave_bit_min
                ),
                None
            );
        }
    }
    assert_eq!(Request::Read.cutoff(0, FAST.timing, u64::MAX, 15), None);
    assert_eq!(Request::Read.cutoff(0, FAST.timing, 17, u64::MAX), None);
    let invalid = transport::Timing {
        bit: u64::MAX,
        ..FAST.timing
    };
    assert_eq!(Request::Write.cutoff(0, invalid, 17, 15), None);
    assert_eq!(
        read_echo_headroom_us(FAST, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US),
        Some(23)
    );
}

#[test]
fn later_write_snapshot_requires_delivery_and_still_enforces_limits() {
    let cutoff = Request::Write.cutoff(0, FAST.timing, 17, 15).unwrap();
    // A final snapshot at 1500 us was beyond the fictitious 1480 us
    // write reply cutoff. It is now permitted only after end + delivery.
    let plan = |now, end, ready| Capture::Collecting.plan(now, end, 40, cutoff, 20, ready);
    assert_eq!(plan(1500, None, false), Some(Plan::Wait));
    assert_eq!(plan(1500, Some(1470), false), Some(Plan::Wait));
    assert_eq!(plan(1500, Some(1470), true), Some(Plan::Collect));
    assert_eq!(plan(1510, Some(1470), false), Some(Plan::Finalize));
    assert_eq!(plan(cutoff - 20, Some(1470), true), Some(Plan::Missed));
    assert!(snapshot_valid(1510, 1530, cutoff, 20));
    assert!(!snapshot_valid(1510, 1531, cutoff, 20));
    assert!(!snapshot_valid(1510, 1509, cutoff, 20));
    assert!(!snapshot_valid(cutoff - 20, cutoff, cutoff, 20));
    assert_eq!(
        Capture::Complete.plan(1510, Some(1470), 40, cutoff, 20, true),
        Some(Plan::Wait)
    );
    assert_eq!(
        Capture::Unavailable.plan(1510, Some(1470), 40, cutoff, 20, true),
        Some(Plan::Wait)
    );
}

#[test]
fn read_boundary_is_never_extended_by_write_policy() {
    let cutoff = Request::Read.cutoff(0, FAST.timing, 17, 15).unwrap();
    assert_eq!(cutoff, 800);
    let plan = |now| Capture::Collecting.plan(now, Some(740), 40, cutoff, 20, true);
    assert_eq!(plan(779), Some(Plan::Collect));
    assert_eq!(plan(780), Some(Plan::Missed));
    assert!(snapshot_valid(779, 799, cutoff, 20));
    assert!(!snapshot_valid(780, 800, cutoff, 20));
}
