#![no_std]
#![no_main]
#![forbid(unsafe_code)]

// TMC-12B experimental integration, not physical qualification.
use core::{
    fmt::{Debug, Write as _},
    panic::PanicInfo,
};
use esp_hal::{
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    time::Instant,
    uart::{Config, Uart},
};
use iobewi_console::{write_record, LineBuf};
use log::{error, info};
use rust_tmc2209::{
    adapter::esp::{Bounds, EspUart},
    address::Address,
    bus::{Budget, Bus},
    registers::{Ifcnt, Ioin},
    transport::{Echo, Transport},
};

esp_bootloader_esp_idf::esp_app_desc!();

const _: () = assert!(iobewi_console::PRIMARY.same(iobewi_console::ConsoleBackend::Uart(0)));

#[path = "../uart_profile.rs"]
mod uart_profile;

use uart_profile::{
    read_echo_headroom_us, BASELINE, FAST, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US, RATE_230400,
    RATE_460800, TURBO,
};

const PROFILE: uart_profile::Profile = if cfg!(feature = "uart-460800") {
    RATE_460800
} else if cfg!(feature = "uart-230400") {
    RATE_230400
} else if cfg!(feature = "uart-115200") {
    TURBO
} else if cfg!(feature = "uart-57600") {
    FAST
} else {
    BASELINE
};
const TRANSCRIPT: bool = PROFILE.baud >= TURBO.baud;
const BOUNDS: Bounds = Bounds {
    timing: PROFILE.timing,
    master_bit_min: PROFILE.master_bit_min,
    slave_bit_min: PROFILE.slave_bit_min,
    tx_guard: PROFILE.tx_guard,
    snapshot: PROFILE.snapshot,
    gpio_guard: PROFILE.gpio_guard,
};

// One complete formatted line, sent over the existing UART0 backend.
// No competing global logger and no output inside timed transport calls.
fn write_line(mut line: LineBuf<256>) {
    line.finish();
    esp_println::Printer::write_bytes(line.as_bytes());
}

fn console_print(record: &log::Record<'_>) {
    let mut line = LineBuf::<256>::new();
    let _ = write_record(&mut line, record);
    write_line(line);
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    // The panic path must also work before the global logger is installed.
    let mut line = LineBuf::<256>::new();
    let _ = write!(line, "PANIC: {}", info);
    write_line(line);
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
            error!("FAIL {}: {:?}", label, error);
            halt();
        }
    }
}

fn budget() -> Budget {
    let now = Instant::now().duration_since_epoch().as_micros();
    let deadline = match now.checked_add(5_000_000) {
        Some(deadline) => deadline,
        None => halt(),
    };
    Budget {
        deadline,
        stage_polls: 200_000,
        total_polls: 100_000_000,
    }
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    // Independent external inhibition and motor disconnection required,
    // including reset/boot. Never enable the drivers in this firmware.
    let _enn_left = Output::new(p.GPIO7, Level::High, OutputConfig::default());
    let _enn_right = Output::new(p.GPIO13, Level::High, OutputConfig::default());
    let _step_left = Output::new(p.GPIO16, Level::Low, OutputConfig::default());
    let _step_right = Output::new(p.GPIO21, Level::Low, OutputConfig::default());
    let _dir_left = Output::new(p.GPIO15, Level::Low, OutputConfig::default());
    let _dir_right = Output::new(p.GPIO14, Level::Low, OutputConfig::default());

    iobewi_log::install(console_print, module_path!());
    core::hint::black_box(&iobewi_console::STAMP);
    // ESP32-S3 UARTs share FIFO memory. esp-hal 1.1.1 resets it on the
    // first UART initialization, so create the bus UART before logging.
    let uart = must(
        "uart",
        Uart::new(p.UART1, Config::default().with_baudrate(PROFILE.baud)),
    )
    .with_tx(p.GPIO9)
    .with_rx(p.GPIO8);
    info!("TMC-12B EXPERIMENTAL: motors inhibited, timing bounds unqualified");
    #[cfg(feature = "uart-bench")]
    info!("RATE_PROFILE baud={} bit_max={} gaps={} margin={} delivery={} master_min={} slave_min={} tx_guard={} snapshot={} gpio_guard={}",
        PROFILE.baud, PROFILE.timing.bit, PROFILE.timing.gaps, PROFILE.timing.margin,
        PROFILE.timing.delivery, PROFILE.master_bit_min, PROFILE.slave_bit_min,
        PROFILE.tx_guard, PROFILE.snapshot, PROFILE.gpio_guard);
    if TRANSCRIPT {
        let recovery = must(
            "transcript recovery window",
            PROFILE.timing.recovery_window().ok_or("no window"),
        );
        info!("RATE_MODEL mode=transcript read_bytes=12 write_bytes=8 recovery_us={}; hypothetical, not measured", recovery);
    } else if cfg!(feature = "uart-57600") {
        let read = must(
            "read echo model",
            read_echo_headroom_us(FAST, FAST_MASTER_BIT_MAX_NS, FAST_OVERHEAD_US)
                .ok_or("no window"),
        );
        let write = must(
            "write capture limit",
            FAST.timing.wire_window().ok_or("no window"),
        );
        info!(
            "RATE_MODEL read_slack_us={} write_capture_limit_us={}; hypothetical, not measured",
            read, write
        );
    }
    let monitor = Input::new(p.GPIO17, InputConfig::default().with_pull(Pull::None));
    let adapter = must(
        "adapter",
        if TRANSCRIPT {
            EspUart::new_with_transcript(uart, monitor, BOUNDS)
        } else {
            EspUart::new(uart, monitor, BOUNDS)
        },
    );
    let timing = adapter.timing();
    let addresses = [
        must("left", Address::new(0)),
        must("right", Address::new(1)),
    ];
    let mut bus = must(
        "bus",
        Bus::new(
            Transport::new(adapter),
            &addresses,
            timing,
            if TRANSCRIPT {
                Echo::Transcript
            } else {
                Echo::Present
            },
        ),
    );

    must("initialize", bus.initialize(budget()));
    info!("BUS state={:?}", bus.state());

    for address in addresses {
        let ioin = must("IOIN", bus.read::<Ioin>(address, budget()));
        let ifcnt = must("IFCNT", bus.read::<Ifcnt>(address, budget()));
        info!("NODE address={} IOIN={:08x}", address.get(), ioin.raw());
        info!("NODE address={} IFCNT={}", address.get(), ifcnt.count());
        if ioin.version() != 0x21
            || ioin.enn() != 1
            || ioin.step() != 0
            || ioin.dir() != 0
            || (ioin.ms1() | (ioin.ms2() << 1)) != u32::from(address.get())
        {
            error!("FAIL IOIN preconditions or identity");
            halt();
        }
        let diagnostics = must("diagnostics", bus.diagnostics(address, budget()));
        let node = address.get();
        let raw = diagnostics.raw();
        info!(
            "DIAG address={} epoch={} sequence={}",
            node,
            diagnostics.epoch(),
            diagnostics.sequence()
        );
        info!(
            "DIAG address={} GSTAT_BEFORE={:08x} GSTAT_AFTER={:08x}",
            node,
            raw.gstat_before.raw(),
            raw.gstat_after.raw()
        );
        info!(
            "DIAG address={} DRV_STATUS={:08x} IOIN={:08x}",
            node,
            raw.driver.raw(),
            raw.pins.raw()
        );
        info!(
            "DIAG address={} SG_RESULT={:08x} TSTEP={:08x}",
            node,
            raw.stall.raw(),
            raw.step.raw()
        );
        info!(
            "DIAG address={} MSCNT={:08x} MSCURACT={:08x}",
            node,
            raw.position.raw(),
            raw.phase_targets.raw()
        );
        info!(
            "DIAG address={} PWM_SCALE={:08x} PWM_AUTO={:08x}",
            node,
            raw.pwm_scale.raw(),
            raw.pwm_auto.raw()
        );
    }

    #[cfg(feature = "uart-bench")]
    benchmark(&mut bus, addresses);

    info!("INTEGRATION_FINISHED; motors remain inhibited; physical bounds unqualified");
    halt()
}

#[cfg(feature = "uart-bench")]
fn benchmark(bus: &mut Bus<EspUart<'_>>, addresses: [Address; 2]) {
    use rust_tmc2209::registers::Vactual;

    fn now() -> u64 {
        Instant::now().duration_since_epoch().as_micros()
    }

    fn elapsed(start: u64, end: u64) -> u64 {
        must(
            "benchmark clock",
            end.checked_sub(start).ok_or("clock regression"),
        )
    }

    fn counters(bus: &mut Bus<EspUart<'_>>, addresses: [Address; 2]) -> [u32; 2] {
        addresses
            .map(|address| must("benchmark IFCNT", bus.read::<Ifcnt>(address, budget())).count())
    }

    fn verify_counts(bus: &mut Bus<EspUart<'_>>, addresses: [Address; 2], expected: [u32; 2]) {
        let actual = counters(bus, addresses);
        if actual != expected {
            error!(
                "FAIL benchmark IFCNT expected={:?} actual={:?}",
                expected, actual
            );
            halt();
        }
    }

    fn check_pins(ioin: Ioin, address: Address) {
        if ioin.version() != 0x21
            || ioin.enn() != 1
            || ioin.step() != 0
            || ioin.dir() != 0
            || ioin.spread_en() != 0
            || (ioin.ms1() | (ioin.ms2() << 1)) != u32::from(address.get())
        {
            error!(
                "FAIL benchmark IOIN node={} raw={:08x}",
                address.get(),
                ioin.raw()
            );
            halt();
        }
    }

    const ROUNDS: usize = 100;
    const PAIRS: usize = 20;
    // Typed zero, no movement and no other register configuration.
    let zero = must("benchmark VACTUAL zero", Vactual::from_write(0));
    let mut expected = counters(bus, addresses);
    info!(
        "RATE_BEGIN rounds={} pairs={} left={} right={}",
        ROUNDS, PAIRS, expected[0], expected[1]
    );
    for round in 0..ROUNDS {
        for (node, address) in addresses.into_iter().enumerate() {
            let start = now();
            let ioin = must("benchmark IOIN", bus.read::<Ioin>(address, budget()));
            let end = now();
            check_pins(ioin, address);
            let write_start = now();
            must("benchmark write zero", bus.write(address, zero, budget()));
            let write_end = now();
            expected[node] = (expected[node] + 1) & 0xff;
            verify_counts(bus, addresses, expected);
            info!(
                "RATE_SAMPLE round={} node={} IOIN={:08x} read_us={} write_us={} left={} right={}",
                round,
                node,
                ioin.raw(),
                elapsed(start, end),
                elapsed(write_start, write_end),
                expected[0],
                expected[1]
            );
        }
    }

    // No extra reads/logs between the two verified writes; separate pair
    // measurements from the individual peer-isolation measurements.
    for round in 0..PAIRS {
        for address in addresses {
            check_pins(
                must("pair IOIN", bus.read::<Ioin>(address, budget())),
                address,
            );
        }
        let first = round % 2;
        let second = 1 - first;
        let first_start = now();
        must(
            "pair first zero",
            bus.write(addresses[first], zero, budget()),
        );
        let first_end = now();
        let second_start = now();
        must(
            "pair second zero",
            bus.write(addresses[second], zero, budget()),
        );
        let second_end = now();
        expected = expected.map(|count| (count + 1) & 0xff);
        verify_counts(bus, addresses, expected);
        info!("RATE_PAIR round={} first={} first_us={} gap_us={} second_us={} start_skew_us={} confirm_skew_us={} pair_us={} left={} right={}",
            round, first, elapsed(first_start, first_end), elapsed(first_end, second_start),
            elapsed(second_start, second_end), elapsed(first_start, second_start),
            elapsed(first_end, second_end), elapsed(first_start, second_end), expected[0], expected[1]);
    }

    for address in addresses {
        let report = must(
            "benchmark final diagnostics",
            bus.diagnostics(address, budget()),
        );
        let raw = report.raw();
        check_pins(raw.pins, address);
        let before = raw.global_before();
        let after = raw.global_after();
        let driver = raw.driver_status();
        if driver.fault_indicated()
            || driver.overtemperature_warning
            || before.reset
            || before.driver_error
            || before.charge_pump_undervoltage
            || after.reset
            || after.driver_error
            || after.charge_pump_undervoltage
        {
            error!("FAIL benchmark diagnostic node={}", address.get());
            halt();
        }
        info!(
            "RATE_FINAL node={} IOIN={:08x} GSTAT={:08x}/{:08x} DRV_STATUS={:08x}",
            address.get(),
            raw.pins.raw(),
            raw.gstat_before.raw(),
            raw.gstat_after.raw(),
            raw.driver.raw()
        );
    }
    info!(
        "RATE_FINISHED rounds={} pairs={} left={} right={}; motors inhibited",
        ROUNDS, PAIRS, expected[0], expected[1]
    );
}
