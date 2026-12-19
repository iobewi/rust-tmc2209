#![no_std]
#![no_main]
#![forbid(unsafe_code)]

// TMC-22 C4: qualification-only, no motion path.
use core::{fmt::Debug, panic::PanicInfo};
use esp_hal::{
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    time::Instant,
};
use esp_println::println;
use rust_tmc2209::{
    adapter::esp::{
        qualification::{Histogram, Telemetry},
        Bounds, EspError, EspPort, EspUart,
    },
    address::Address,
    bus::{Budget, Bus, BusError, State, WriteFailure},
    crc::crc8,
    datagram::{read_request, RegisterAddress},
    registers::{Ifcnt, Ioin, Vactual},
    transport::{Echo, Error, Limit, Transport},
};

#[allow(dead_code)]
#[path = "../uart_profile.rs"]
mod uart_profile;

esp_bootloader_esp_idf::esp_app_desc!();

const PROFILE: uart_profile::Profile = uart_profile::RATE_230400;
const BOUNDS: Bounds = Bounds {
    timing: PROFILE.timing,
    master_bit_min: PROFILE.master_bit_min,
    slave_bit_min: PROFILE.slave_bit_min,
    tx_guard: PROFILE.tx_guard,
    snapshot: PROFILE.snapshot,
    gpio_guard: PROFILE.gpio_guard,
};

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    halt()
}

fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

fn must<T, E: Debug>(label: &str, result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => {
            println!("FAIL {}: {:?}", label, error);
            halt()
        }
    }
}

fn require(label: &str, condition: bool) {
    if !condition {
        println!("FAIL {}", label);
        halt();
    }
}

fn now() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

fn budget() -> Budget {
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

fn recover(transport: &mut Transport<EspUart<'_>>) {
    let b = budget();
    let end = must("cancel", transport.cancel(limit(b)));
    let anchor = end.max(must("now", transport.now()));
    let (from, idle, delivery) = window(anchor);
    must("idle", transport.idle(from, idle, limit(b)));
    must("drain", transport.drain(delivery, limit(b)));
}

fn raw_read(transport: &mut Transport<EspUart<'_>>, node: Address, register: u8) -> u32 {
    let frame = read_request(node, must("register", RegisterAddress::new(register)));
    let b = budget();
    must("arm", transport.arm_rx(limit(b)));
    must("write request", transport.write_all(&frame, limit(b)));
    let end = must("complete", transport.tx_complete(limit(b)));
    let (from, idle, delivery) = window(end);
    let mut reply = [0; 8];
    must(
        "transcript",
        transport.transcript(&frame, &mut reply, from, idle, delivery, limit(b)),
    );
    require(
        "reply syntax/crc",
        reply[0] == 5 && reply[1] == 0xff && reply[2] == register && crc8(&reply[..7]) == reply[7],
    );
    u32::from_be_bytes([reply[3], reply[4], reply[5], reply[6]])
}

fn raw_counters(transport: &mut Transport<EspUart<'_>>, addresses: [Address; 2]) -> [u32; 2] {
    addresses.map(|a| {
        let pins = raw_read(transport, a, 6);
        require(
            "raw IOIN inhibited/address",
            pins >> 24 == 0x21
                && pins & 1 == 1
                && pins & 0x180 == 0
                && (pins >> 2) & 3 == u32::from(a.get()),
        );
        let counter = raw_read(transport, a, 2);
        require("IFCNT word", counter <= 255);
        println!("RAW node={} IOIN={:08x} IFCNT={}", a.get(), pins, counter);
        counter
    })
}

fn check_pins(ioin: Ioin, address: Address) {
    require(
        "IOIN",
        ioin.version() == 0x21
            && ioin.enn() == 1
            && ioin.step() == 0
            && ioin.spread_en() == 0
            && (ioin.ms1() | (ioin.ms2() << 1)) == u32::from(address.get()),
    );
}

fn counters(bus: &mut Bus<EspUart<'_>>, addresses: [Address; 2]) -> [u32; 2] {
    addresses.map(|a| must("IFCNT", bus.read::<Ifcnt>(a, budget())).count())
}

fn histogram(label: &str, size: usize, h: &Histogram) {
    println!(
        "HIST context={} len={} total={} max={} crossings={} invalid={}",
        label, size, h.total, h.max, h.crossings, h.invalid
    );
    for (tick, n) in h.bins.iter().enumerate() {
        if *n != 0 {
            println!(
                "BIN context={} len={} tick={} count={}",
                label, size, tick, n
            );
        }
    }
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    // Independent inhibition required through reset/flash. No enable path.
    let _enn0 = Output::new(p.GPIO7, Level::High, OutputConfig::default());
    let _enn1 = Output::new(p.GPIO13, Level::High, OutputConfig::default());
    let _step0 = Output::new(p.GPIO16, Level::Low, OutputConfig::default());
    let _step1 = Output::new(p.GPIO21, Level::Low, OutputConfig::default());
    let _dir0 = Output::new(p.GPIO15, Level::Low, OutputConfig::default());
    let _dir1 = Output::new(p.GPIO14, Level::Low, OutputConfig::default());

    let telemetry = Telemetry::new();
    let console = must(
        "console",
        EspPort::new(p.UART0, 115_200, p.GPIO43, p.GPIO44),
    );
    let uart = must(
        "uart",
        EspPort::new(p.UART1, PROFILE.baud, p.GPIO9, p.GPIO8),
    );
    println!("C4_BEGIN baud=230400 ENN=high STEP=low");
    let config0 = console.qualification_readback();
    let config1 = uart.qualification_readback();
    println!("CONFIG UART0 {:?}", config0);
    println!("CONFIG UART1 {:?}", config1);
    println!("BOOT_RAW {:?}", uart.qualification_rx());
    require("fixed configuration", config0.fixed && config1.fixed);
    let monitor = Input::new(p.GPIO17, InputConfig::default().with_pull(Pull::None));
    let mut adapter = must(
        "adapter",
        EspUart::new_with_transcript(uart, monitor, BOUNDS),
    );
    must("attach", adapter.attach_qualification(&telemetry));
    println!(
        "BOOT_RX {:?}",
        must("initialize RX", adapter.initialize_rx(budget()))
    );
    let addresses = [
        must("left", Address::new(0)),
        must("right", Address::new(1)),
    ];
    let mut transport = Transport::new(adapter);

    // Node 2 must be confirmed absent in the authorization.
    let absent = read_request(
        must("node2", Address::new(2)),
        must("IOIN", RegisterAddress::new(6)),
    );
    let baseline = raw_counters(&mut transport, addresses);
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
    recover(&mut transport);
    require(
        "absent IFCNT",
        raw_counters(&mut transport, addresses) == baseline,
    );
    println!("T04_ABSENT PASS");

    // Exclusive injector after validated, clean raw read epochs.
    let mut adapter = transport.into_inner();
    let (count, faults) = must(
        "overflow injection",
        adapter.qualification_overflow(budget()),
    );
    println!(
        "T06_INJECTED batches=17 bytes=136 count={} faults={:?}",
        count, faults
    );
    require("real overflow latch", faults.overflow);
    let mut transport = Transport::new(adapter);
    recover(&mut transport);
    let adapter = transport.into_inner();
    let (count, after) = adapter.qualification_rx();
    println!(
        "T06_DRAIN count={} flags={:?} recorded={:?}",
        count,
        after,
        adapter.recovery_faults()
    );
    require(
        "drain clean",
        count == 0 && !after.any() && adapter.recovery_faults().is_some_and(|f| f.overflow),
    );
    let mut transport = Transport::new(adapter);
    require(
        "overflow IFCNT unchanged",
        raw_counters(&mut transport, addresses) == baseline,
    );
    println!("T06 PASS");

    let mut bus = must(
        "bus",
        Bus::new(transport, &addresses, PROFILE.timing, Echo::Transcript),
    );
    must("bootstrap", bus.initialize(budget()));
    println!(
        "BOOTSTRAP IFCNT={:?} initial_reset={:?}/{:?}",
        counters(&mut bus, addresses),
        bus.initial_reset(addresses[0]),
        bus.initial_reset(addresses[1])
    );
    let zero = must("zero", Vactual::from_write(0));
    let mut expected = counters(&mut bus, addresses);
    let _ = telemetry.take();
    for context in ["quiet", "logging"] {
        let nominal = (|| -> Result<(), BusError<EspError>> {
            for round in 0..250 {
                for (node, address) in addresses.into_iter().enumerate() {
                    let ioin = bus.read::<Ioin>(address, budget())?;
                    check_pins(ioin, address);
                    bus.write(address, zero, budget())?;
                    expected[node] = (expected[node] + 1) & 0xff;
                    let actual = [
                        bus.read::<Ifcnt>(addresses[0], budget())?.count(),
                        bus.read::<Ifcnt>(addresses[1], budget())?.count(),
                    ];
                    require("IFCNT delta/peer", actual == expected);
                    if context == "logging" {
                        println!(
                            "T02 context={} round={} node={} counters={:?}",
                            context, round, node, expected
                        );
                    }
                }
            }
            Ok(())
        })();
        let report = telemetry.take();
        histogram(context, 4, &report.reads);
        histogram(context, 8, &report.writes);
        println!(
            "T03 context={} last_done={:?} last_poll={:?}",
            context, report.nominal_first_done, report.nominal_last
        );
        println!(
            "T03_EVENTS count={} previous_done={} cleared={} nominal={}",
            report.preflight_count,
            report.preflight_previous_done,
            report.preflight_clean,
            report.nominal_completions
        );
        // Report both histogram sizes and the actual failure before halting.
        must("nominal context", nominal);
        require(
            "nominal bracket",
            report.reads.crossings == 0
                && report.reads.invalid == 0
                && report.writes.crossings == 0
                && report.writes.invalid == 0,
        );
        require(
            "preflight and nominal ledger",
            report.preflight_count == report.reads.total + report.writes.total
                && report.preflight_clean == report.preflight_count
                && report.nominal_completions == report.preflight_count,
        );
        require(
            "write attempts",
            report.writes.total == 500 && report.target_calls == 250,
        );
    }
    println!("T02_T03 PASS");

    // Deliberate software failure, separate from actual missing reply.
    let result = bus.read::<Ioin>(
        addresses[0],
        Budget {
            total_polls: 0,
            ..budget()
        },
    );
    require(
        "budget failure",
        matches!(result, Err(BusError::Transport(Error::PollBudget)))
            && bus.state() == State::Recovering,
    );
    must("budget recovery", bus.recover(budget()));
    require("uninitialized", bus.state() == State::Uninitialized);
    must("rebootstrap", bus.initialize(budget()));
    require("ready", bus.state() == State::Ready);
    println!("T04_BUDGET PASS IFCNT={:?}", counters(&mut bus, addresses));

    let before = counters(&mut bus, addresses);
    let _ = telemetry.take();
    require("arm delay", telemetry.arm_delayed_zero());
    let result = bus.write(addresses[0], zero, budget());
    println!("T05_WRITE {:?}", result);
    require(
        "uncertain write",
        matches!(
            result,
            Err(BusError::UncertainWrite(WriteFailure::Transport(
                Error::Adapter(EspError::TxUnproven)
            )))
        ) && bus.state() == State::Recovering,
    );
    must("late recovery", bus.recover(budget()));
    require("uninitialized", bus.state() == State::Uninitialized);
    let r = telemetry.take();
    let delayed = must("delayed record", r.delayed.ok_or("missing"));
    let first = must("first cancel", r.cancel_first.ok_or("missing"));
    let last = must("last cancel", r.cancel_last.ok_or("missing"));
    println!(
        "T05_TRACE delayed={:?} first={:?} last={:?} polls={} calls={}",
        delayed, first, last, r.cancel_polls, r.target_calls
    );
    let bound = must("D", delayed.finish.checked_add(411).ok_or("overflow"));
    require("one shot only", !telemetry.arm_delayed_zero());
    require(
        "uncertain count/bound",
        r.writes.total == 1
            && r.bootstrap_calls == [0, 0]
            && r.other_writes == 0
            && delayed.accepted == Some(8)
            && delayed
                .finish
                .checked_sub(delayed.start)
                .is_some_and(|d| d >= 39)
            && r.target_calls == 1
            && last.before >= bound
            && last.idle
            && last.complete == Some(last.after)
            && (first.before >= bound || first.complete.is_none()),
    );
    must("late bootstrap", bus.initialize(budget()));
    require(
        "no unexpected reset",
        addresses
            .iter()
            .all(|&a| bus.initial_reset(a) == Some(false)),
    );
    let after = counters(&mut bus, addresses);
    // Bootstrap writes SLAVECONF twice per node; no reset/GSTAT write allowed here.
    let bootstrap = telemetry.take();
    require(
        "bootstrap ledger/no replay",
        bootstrap.target_calls == 0
            && bootstrap.bootstrap_calls == [2, 2]
            && bootstrap.other_writes == 0,
    );
    require(
        "IFCNT target once + bootstrap",
        after == [(before[0] + 3) & 0xff, (before[1] + 2) & 0xff],
    );
    for address in addresses {
        check_pins(
            must("final IOIN", bus.read::<Ioin>(address, budget())),
            address,
        );
    }
    println!("T05 PASS before={:?} after={:?} D={}", before, after, bound);
    println!("C4_UART1_FINISHED motors inhibited");
    halt()
}
