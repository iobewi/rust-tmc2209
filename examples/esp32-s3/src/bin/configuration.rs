#![no_std]
#![no_main]
#![forbid(unsafe_code)]

// TMC-13 inhibited configuration bench, not motor or timing qualification.
use core::{
    fmt::{Debug, Write as _},
    panic::PanicInfo,
};
use esp_hal::{
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    time::Instant,
};
use iobewi_console::{write_record, LineBuf};
use log::{error, info};
use rust_tmc2209::{
    adapter::esp::{Bounds, EspPort, EspUart},
    address::Address,
    bus::{Budget, Bus, State},
    config::PreparedConfig,
    registers::{Chopconf, Gconf, Ifcnt, Ioin, Pwmconf},
    transport::{Echo, Timing, Transport},
};

#[path = "../configuration_profiles.rs"]
mod configuration_profiles;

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

// 13 writes, guarded reads and readbacks use one cumulative allowance.
// Reserve a larger session than the ordinary short read operation.
fn config_budget() -> Budget {
    let now = Instant::now().duration_since_epoch().as_micros();
    let deadline = match now.checked_add(10_000_000) {
        Some(deadline) => deadline,
        None => halt(),
    };
    Budget {
        deadline,
        stage_polls: 200_000,
        total_polls: 300_000_000,
    }
}

fn require(label: &str, pass: bool) {
    if !pass {
        error!("FAIL {}", label);
        halt();
    }
}

#[derive(Clone, Copy)]
struct Snapshot {
    counter: u32,
    gconf: u32,
    chopconf: u32,
    pwmconf: u32,
}

impl Snapshot {
    fn registers(self) -> [u32; 3] {
        [
            self.gconf & Gconf::DESCRIPTOR.write_mask,
            self.chopconf & Chopconf::DESCRIPTOR.write_mask,
            self.pwmconf & Pwmconf::DESCRIPTOR.write_mask,
        ]
    }
}

fn snapshot(bus: &mut Bus<EspUart<'_>>, address: Address, step: usize) -> Snapshot {
    let pins = must("IOIN", bus.read::<Ioin>(address, budget()));
    let result = Snapshot {
        counter: must("IFCNT", bus.read::<Ifcnt>(address, budget())).count(),
        gconf: must("GCONF", bus.read::<Gconf>(address, budget())).raw(),
        chopconf: must("CHOPCONF", bus.read::<Chopconf>(address, budget())).raw(),
        pwmconf: must("PWMCONF", bus.read::<Pwmconf>(address, budget())).raw(),
    };
    info!(
        "READ step={} node={} IOIN={:08x} IFCNT={}",
        step,
        address.get(),
        pins.raw(),
        result.counter
    );
    info!(
        "READ step={} node={} GCONF={:08x} CHOPCONF={:08x} PWMCONF={:08x}",
        step,
        address.get(),
        result.gconf,
        result.chopconf,
        result.pwmconf
    );
    require(
        "IOIN identity or inhibition",
        pins.version() == 0x21
            && pins.enn() == 1
            && pins.step() == 0
            && pins.dir() == 0
            && pins.spread_en() == 0
            && (pins.ms1() | (pins.ms2() << 1)) == u32::from(address.get()),
    );
    result
}

fn verify_accepted(bus: &Bus<EspUart<'_>>, address: Address, config: PreparedConfig, step: usize) {
    // All persistent configuration words, plus the zero VACTUAL command.
    // These are write-only: acceptance is not a hardware readback.
    for (register, expected) in [
        (0x10, config.current().raw()),
        (0x11, config.powerdown().raw()),
        (0x13, config.tpwmthrs().raw()),
        (0x14, config.tcoolthrs().raw()),
        (0x22, 0),
        (0x40, config.sgthrs().raw()),
        (0x42, config.coolconf().raw()),
    ] {
        let Some(shadow) = bus.shadow(address, register) else {
            error!("FAIL shadow missing");
            halt();
        };
        let Some(accepted) = shadow.accepted else {
            error!("FAIL accepted sample missing");
            halt();
        };
        info!(
            "ACCEPT step={} node={} reg={:02x} word={:08x} epoch={} sequence={}",
            step,
            address.get(),
            register,
            accepted.value,
            accepted.epoch,
            accepted.sequence
        );
        require(
            "write-only evidence",
            shadow.requested == Some(expected)
                && accepted.value == expected
                && shadow.observed.is_none(),
        );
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
    let uart = must("uart", EspPort::new(p.UART1, 19_200, p.GPIO9, p.GPIO8));
    info!("TMC-13 EXPERIMENTAL: motors inhibited, configuration only");
    let monitor = Input::new(p.GPIO17, InputConfig::default().with_pull(Pull::None));
    let mut adapter = must("adapter", EspUart::new(uart, monitor, BOUNDS));
    let boot_faults = must("RX initialization", adapter.initialize_rx(budget()));
    info!("BOOT_RX faults={:?}", boot_faults);
    let timing = adapter.timing();
    let addresses = [
        must("left", Address::new(0)),
        must("right", Address::new(1)),
    ];
    let mut bus = must(
        "bus",
        Bus::new(Transport::new(adapter), &addresses, timing, Echo::Present),
    );

    // Prepare both complete profiles before any UART traffic.
    let profiles = must("profiles", configuration_profiles::prepare());
    must("initialize", bus.initialize(budget()));
    require("bus ready", bus.state() == State::Ready);
    info!("BUS state={:?}", bus.state());

    let mut baseline = [
        snapshot(&mut bus, addresses[0], 0),
        snapshot(&mut bus, addresses[1], 0),
    ];

    // Swap profiles after the first pair to exercise real changes on each
    // device on every run, even if the TMCs retained previous settings.
    for (index, (target, profile)) in [(0, 0), (1, 1), (0, 1), (1, 0)].into_iter().enumerate() {
        let step = index + 1;
        let config = profiles[profile];
        let peer = 1 - target;
        info!(
            "APPLY step={} node={} profile={} GCONF={:08x} CHOPCONF={:08x} PWMCONF={:08x}",
            step,
            addresses[target].get(),
            profile,
            config.gconf().raw(),
            config.chopconf().raw(),
            config.pwmconf().raw()
        );
        let applied = must(
            "apply_config",
            bus.apply_config(addresses[target], &config, config_budget()),
        );
        require("13 confirmed writes", applied.confirmed_writes == 13);

        let observed = [
            snapshot(&mut bus, addresses[0], step),
            snapshot(&mut bus, addresses[1], step),
        ];
        require(
            "target IFCNT delta",
            (observed[target]
                .counter
                .wrapping_sub(baseline[target].counter)
                & 0xff)
                == 13,
        );
        require(
            "target readback",
            observed[target].registers()
                == [
                    config.gconf().raw(),
                    config.chopconf().raw(),
                    config.pwmconf().raw(),
                ],
        );
        require(
            "peer unchanged",
            observed[peer].counter == baseline[peer].counter
                && observed[peer].registers() == baseline[peer].registers(),
        );
        verify_accepted(&bus, addresses[target], config, step);
        require("bus ready after configuration", bus.state() == State::Ready);
        info!(
            "PASS step={} node={} writes={} peer={} unchanged",
            step,
            addresses[target].get(),
            applied.confirmed_writes,
            addresses[peer].get()
        );
        baseline = observed;
    }

    info!("CONFIGURATION_FINISHED; motors remain inhibited; physical bounds unqualified");
    halt()
}
