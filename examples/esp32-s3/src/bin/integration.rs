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
    transport::{Echo, Timing, Transport},
};

esp_bootloader_esp_idf::esp_app_desc!();

const _: () = assert!(iobewi_console::PRIMARY.same(iobewi_console::ConsoleBackend::Uart(0)));

// Hypotheses for this inhibited bench only. NOT measured/qualified bounds.
const BOUNDS: Bounds = Bounds {
    timing: Timing {
        bit: 60,
        gaps: 2_000,
        margin: 500,
        delivery: 40,
    },
    master_bit_min: 50,
    slave_bit_min: 45,
    tx_guard: 5,
    snapshot: 50,
    gpio_guard: 10,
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
        Uart::new(p.UART1, Config::default().with_baudrate(19_200)),
    )
    .with_tx(p.GPIO9)
    .with_rx(p.GPIO8);
    info!("TMC-12B EXPERIMENTAL: motors inhibited, timing bounds unqualified");
    let monitor = Input::new(p.GPIO17, InputConfig::default().with_pull(Pull::None));
    let adapter = must("adapter", EspUart::new(uart, monitor, BOUNDS));
    let timing = adapter.timing();
    let addresses = [
        must("left", Address::new(0)),
        must("right", Address::new(1)),
    ];
    let mut bus = must(
        "bus",
        Bus::new(Transport::new(adapter), &addresses, timing, Echo::Present),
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

    info!("INTEGRATION_FINISHED; motors remain inhibited; physical bounds unqualified");
    halt()
}
