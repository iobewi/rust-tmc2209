//! Shared inhibited UART qualification helpers (not a binary).
use core::fmt::Debug;
use esp_hal::time::Instant;
use esp_println::println;
use rust_tmc2209::{
    adapter::esp::{qualification::Telemetry, Bounds, EspUart},
    address::Address,
    bus::Budget,
    crc::crc8,
    datagram::{read_request, RegisterAddress},
    transport::{Error, Limit, Transport},
};

#[allow(dead_code)]
#[path = "uart_profile.rs"]
mod uart_profile;

pub const PROFILE: uart_profile::Profile = uart_profile::RATE_230400;
pub const BOUNDS: Bounds = Bounds {
    timing: PROFILE.timing,
    master_bit_min: PROFILE.master_bit_min,
    slave_bit_min: PROFILE.slave_bit_min,
    tx_guard: PROFILE.tx_guard,
    snapshot: PROFILE.snapshot,
    gpio_guard: PROFILE.gpio_guard,
};

pub fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

pub fn must<T, E: Debug>(label: &str, result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => {
            println!("FAIL {}: {:?}", label, error);
            halt()
        }
    }
}

pub fn require(label: &str, condition: bool) {
    if !condition {
        println!("FAIL {}", label);
        halt();
    }
}

fn now() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

pub fn budget() -> Budget {
    Budget {
        deadline: must("deadline", now().checked_add(5_000_000).ok_or("overflow")),
        stage_polls: 200_000,
        total_polls: 100_000_000,
    }
}

fn limit(b: Budget) -> Limit {
    Limit {
        deadline: b.deadline,
        polls: b.stage_polls,
    }
}

fn window(end: u64) -> (u64, u64, u64) {
    let wire = must("wire", PROFILE.timing.wire_window().ok_or("overflow"));
    let recovery = must("guard", PROFILE.timing.recovery_window().ok_or("overflow"));
    let from = must("from", end.checked_add(wire).ok_or("overflow"));
    let delivery = must("delivery", end.checked_add(recovery).ok_or("overflow"));
    (from, delivery - PROFILE.timing.delivery, delivery)
}

pub fn recover(transport: &mut Transport<EspUart<'_>>, trace: Option<&Telemetry>) {
    let b = budget();
    let end = must("cancel", transport.cancel(limit(b)));
    let anchor = end.max(must("now", transport.now()));
    let (from, idle, delivery) = window(anchor);
    must("idle", transport.idle(from, idle, limit(b)));
    let result = transport.drain(delivery, limit(b));
    if let Some(q) = trace {
        println!("T06_RX_TRACE {:?}", q.overflow_trace());
    }
    must("drain", result);
}

fn raw_read(
    transport: &mut Transport<EspUart<'_>>,
    node: Address,
    register: u8,
    trace: Option<&Telemetry>,
) -> u32 {
    if let Some(q) = trace {
        q.clear_transcript_trace();
    }
    let frame = read_request(node, must("register", RegisterAddress::new(register)));
    let b = budget();
    must("arm", transport.arm_rx(limit(b)));
    must("write request", transport.write_all(&frame, limit(b)));
    let end = must("complete", transport.tx_complete(limit(b)));
    let (from, idle, delivery) = window(end);
    let mut reply = [0; 8];
    let result = transport.transcript(&frame, &mut reply, from, idle, delivery, limit(b));
    if let Some(q) = trace {
        println!(
            "T06_TRANSCRIPT request={:?} received={:?} result={:?}",
            frame,
            q.overflow_trace().and_then(|t| t.transcript),
            result
        );
    }
    must("transcript", result);
    require(
        "reply syntax/crc",
        reply[0] == 5 && reply[1] == 0xff && reply[2] == register && crc8(&reply[..7]) == reply[7],
    );
    u32::from_be_bytes([reply[3], reply[4], reply[5], reply[6]])
}

pub fn raw_counters(
    transport: &mut Transport<EspUart<'_>>,
    addresses: [Address; 2],
    trace: Option<&Telemetry>,
) -> [u32; 2] {
    addresses.map(|a| {
        let pins = raw_read(transport, a, 6, trace);
        require(
            "raw IOIN inhibited/address",
            pins >> 24 == 0x21
                && pins & 1 == 1
                && pins & 0x180 == 0
                && (pins >> 2) & 3 == u32::from(a.get()),
        );
        let counter = raw_read(transport, a, 2, trace);
        require("IFCNT word", counter <= 255);
        println!("RAW node={} IOIN={:08x} IFCNT={}", a.get(), pins, counter);
        counter
    })
}

pub fn check_absent(transport: &mut Transport<EspUart<'_>>, addresses: [Address; 2]) -> [u32; 2] {
    // Node 2 must be confirmed absent in the authorization.
    let absent = read_request(
        must("node2", Address::new(2)),
        must("IOIN", RegisterAddress::new(6)),
    );
    let baseline = raw_counters(transport, addresses, None);
    let b = budget();
    must("absent arm", transport.arm_rx(limit(b)));
    must("absent write", transport.write_all(&absent, limit(b)));
    let end = must("absent TX", transport.tx_complete(limit(b)));
    let (from, idle, delivery) = window(end);
    let result = transport.transcript(&absent, &mut [0; 8], from, idle, delivery, limit(b));
    require(
        "absent echo only",
        matches!(
            result,
            Err(Error::TranscriptLength {
                expected: 12,
                received: 4
            })
        ),
    );
    recover(transport, None);
    require(
        "absent IFCNT",
        raw_counters(transport, addresses, None) == baseline,
    );
    println!("T04_ABSENT PASS");

    baseline
}
