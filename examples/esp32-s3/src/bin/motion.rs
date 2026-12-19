#![no_std]
#![no_main]
#![forbid(unsafe_code)]

// TMC-14 experimental motor bench; no production motion safety claim.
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
    registers::{Chopconf, Gconf, Ifcnt, Pwmconf},
    transport::{Echo, Timing, Transport},
};

#[path = "../motion_plan.rs"]
mod motion_plan;
use motion_plan::{ArmGate, Axis, Leg, LEGS, PULSES, STEP_HIGH_US};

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

fn require(label: &str, pass: bool) {
    if !pass {
        error!("FAIL {}", label);
        halt();
    }
}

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

struct MotorPins<'d> {
    enn: Output<'d>,
    dir: Output<'d>,
    step: Output<'d>,
}

impl MotorPins<'_> {
    fn inhibit(&mut self) {
        self.enn.set_high();
        self.step.set_low();
        self.dir.set_low();
    }
}

struct DrivePins<'d> {
    left: MotorPins<'d>,
    right: MotorPins<'d>,
}

impl DrivePins<'_> {
    fn inhibit(&mut self) {
        self.left.inhibit();
        self.right.inhibit();
    }

    fn direction(&mut self, leg: Leg) {
        let level = if leg.high_dir {
            Level::High
        } else {
            Level::Low
        };
        if leg.axis != Axis::Right {
            self.left.dir.set_level(level);
        }
        if leg.axis != Axis::Left {
            self.right.dir.set_level(level);
        }
    }

    fn enable(&mut self, axis: Axis) {
        if axis != Axis::Right {
            self.left.enn.set_low();
        }
        if axis != Axis::Left {
            self.right.enn.set_low();
        }
    }

    fn step(&mut self, axis: Axis, level: Level) {
        if axis != Axis::Right {
            self.left.step.set_level(level);
        }
        if axis != Axis::Left {
            self.right.step.set_level(level);
        }
    }
}

#[derive(Debug)]
enum MotionError {
    Abort,
    Clock,
    PollBudget,
}

fn now_us() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

// Bounded polling even if the monotonic timer stalls. These are software
// delays, not independently measured STEP waveforms or hard real-time bounds.
fn wait_us(us: u32) -> Result<(), MotionError> {
    let mut last = now_us();
    let deadline = last.checked_add(u64::from(us)).ok_or(MotionError::Clock)?;
    for _ in 0..1_000_000 {
        let now = now_us();
        if now < last {
            return Err(MotionError::Clock);
        }
        if now >= deadline {
            return Ok(());
        }
        last = now;
    }
    Err(MotionError::PollBudget)
}

fn check_abort(button: &Input<'_>) -> Result<(), MotionError> {
    if button.is_low() {
        Err(MotionError::Abort)
    } else {
        Ok(())
    }
}

fn wait_interruptible(button: &Input<'_>, milliseconds: u32) -> Result<(), MotionError> {
    for _ in 0..milliseconds {
        check_abort(button)?;
        wait_us(1_000)?;
    }
    check_abort(button)
}

fn wait_for_arm(button: &Input<'_>) -> Result<bool, MotionError> {
    let mut gate = ArmGate::new();
    // Finite attempt budget, roughly two minutes at one millisecond per sample.
    for _ in 0..120_000 {
        if gate.sample(button.is_low()) {
            return Ok(true);
        }
        wait_us(1_000)?;
    }
    Ok(false)
}

// No UART or logging while a motor is enabled. The caller always inhibits
// both motors before publishing the result or handling any failure.
fn run_enabled(pins: &mut DrivePins<'_>, button: &Input<'_>, leg: Leg) -> Result<u64, MotionError> {
    check_abort(button)?;
    pins.direction(leg);
    wait_us(10)?;
    check_abort(button)?;
    pins.enable(leg.axis);
    // Initial stationary settling interval. Not an AT#1/AT#2 qualification.
    wait_interruptible(button, 500)?;

    let started = now_us();
    for index in 0..PULSES {
        check_abort(button)?;
        pins.step(leg.axis, Level::High);
        let high = wait_us(STEP_HIGH_US);
        pins.step(leg.axis, Level::Low);
        high?;
        wait_us(motion_plan::period_us(index) - STEP_HIGH_US)?;
    }
    check_abort(button)?;
    now_us().checked_sub(started).ok_or(MotionError::Clock)
}

fn configure(bus: &mut Bus<EspUart<'_>>, address: Address, profile: PreparedConfig) {
    let before = must("IFCNT before", bus.read::<Ifcnt>(address, budget())).count();
    let applied = must(
        "apply_config",
        bus.apply_config(address, &profile, config_budget()),
    );
    let after = must("IFCNT after", bus.read::<Ifcnt>(address, budget())).count();
    let gconf = must("GCONF", bus.read::<Gconf>(address, budget())).raw();
    let chopconf = must("CHOPCONF", bus.read::<Chopconf>(address, budget())).raw();
    let pwmconf = must("PWMCONF", bus.read::<Pwmconf>(address, budget())).raw();
    info!(
        "CONFIG node={} writes={} IFCNT={}->{} GCONF={:08x} CHOPCONF={:08x} PWMCONF={:08x}",
        address.get(),
        applied.confirmed_writes,
        before,
        after,
        gconf,
        chopconf,
        pwmconf
    );
    require(
        "configuration writes",
        applied.confirmed_writes == 13 && (after.wrapping_sub(before) & 0xff) == 13,
    );
    require(
        "configuration readback",
        gconf & Gconf::DESCRIPTOR.write_mask == profile.gconf().raw()
            && chopconf & Chopconf::DESCRIPTOR.write_mask == profile.chopconf().raw()
            && pwmconf & Pwmconf::DESCRIPTOR.write_mask == profile.pwmconf().raw(),
    );
}

fn check_nodes(bus: &mut Bus<EspUart<'_>>, addresses: [Address; 2], stage: usize) {
    require("bus ready", bus.state() == State::Ready);
    for address in addresses {
        let sample = must("diagnostics", bus.diagnostics(address, budget()));
        let raw = sample.raw();
        let driver = raw.driver_status();
        let before = raw.global_before();
        let after = raw.global_after();
        info!(
            "DIAG stage={} node={} IOIN={:08x} GSTAT={:08x}/{:08x} DRV_STATUS={:08x}",
            stage,
            address.get(),
            raw.pins.raw(),
            raw.gstat_before.raw(),
            raw.gstat_after.raw(),
            raw.driver.raw()
        );
        info!(
            "SEQ stage={} node={} MSCNT={:08x} MSCURACT={:08x} TSTEP={:08x}",
            stage,
            address.get(),
            raw.position.raw(),
            raw.phase_targets.raw(),
            raw.step.raw()
        );
        require(
            "inhibited IOIN identity",
            raw.pins.version() == 0x21
                && raw.pins.enn() == 1
                && raw.pins.step() == 0
                && raw.pins.dir() == 0
                && raw.pins.spread_en() == 0
                && (raw.pins.ms1() | (raw.pins.ms2() << 1)) == u32::from(address.get()),
        );
        require(
            "diagnostic fault",
            !driver.fault_indicated()
                && !driver.overtemperature_warning
                && !before.reset
                && !before.driver_error
                && !before.charge_pump_undervoltage
                && !after.reset
                && !after.driver_error
                && !after.charge_pump_undervoltage,
        );
    }
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    // Hardware must prevent motion during reset/boot; this application is
    // not an emergency stop. Establish independent power isolation.
    let mut pins = DrivePins {
        left: MotorPins {
            enn: Output::new(p.GPIO7, Level::High, OutputConfig::default()),
            dir: Output::new(p.GPIO15, Level::Low, OutputConfig::default()),
            step: Output::new(p.GPIO16, Level::Low, OutputConfig::default()),
        },
        right: MotorPins {
            enn: Output::new(p.GPIO13, Level::High, OutputConfig::default()),
            dir: Output::new(p.GPIO14, Level::Low, OutputConfig::default()),
            step: Output::new(p.GPIO21, Level::Low, OutputConfig::default()),
        },
    };
    pins.inhibit();
    // Active-low BOOT button; never arm from a button held across reset.
    let button = Input::new(p.GPIO0, InputConfig::default().with_pull(Pull::Up));
    iobewi_log::install(console_print, module_path!());
    core::hint::black_box(&iobewi_console::STAMP);
    // Initialize UART before normal UART0 logging.
    let uart = must("uart", EspPort::new(p.UART1, 19_200, p.GPIO9, p.GPIO8));
    info!("TMC-14 EXPERIMENTAL: motion requires explicit BOOT press and release");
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

    let profile = must("profile", motion_plan::prepare());
    must("initialize", bus.initialize(budget()));
    check_nodes(&mut bus, addresses, 0);
    for address in addresses {
        configure(&mut bus, address, profile);
    }
    check_nodes(&mut bus, addresses, 1);
    info!("ARM_WAIT: release BOOT, then press and release; drivers inhibited");
    if !must("arm wait", wait_for_arm(&button)) {
        info!("ARM_TIMEOUT; drivers remain inhibited");
        halt();
    }
    info!("ARMED: single sequence; press BOOT to request stop");

    for (index, leg) in LEGS.into_iter().enumerate() {
        let stage = index + 2;
        // A fresh inhibition, reset and diagnostic check before each leg.
        pins.inhibit();
        check_nodes(&mut bus, addresses, stage);
        info!(
            "MOVE stage={} axis={:?} dir_high={} requested_pulses={}",
            stage, leg.axis, leg.high_dir, PULSES
        );
        let result = run_enabled(&mut pins, &button, leg);
        pins.inhibit();
        let elapsed = match result {
            Ok(elapsed) => elapsed,
            Err(error) => {
                error!(
                    "MOTION_STOP stage={} cause={:?}; drivers inhibited",
                    stage, error
                );
                halt();
            }
        };
        info!(
            "MOVE_DONE stage={} axis={:?} dir_high={} pulses={} elapsed_us={}",
            stage, leg.axis, leg.high_dir, PULSES, elapsed
        );
        check_nodes(&mut bus, addresses, stage);
        if let Err(error) = wait_interruptible(&button, 500) {
            error!(
                "MOTION_STOP stage={} cause={:?}; drivers inhibited",
                stage, error
            );
            halt();
        }
    }

    pins.inhibit();
    info!("MOTION_FINISHED; drivers inhibited; no automatic replay");
    halt()
}
