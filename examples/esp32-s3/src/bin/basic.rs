#![no_std]
#![no_main]
#![forbid(unsafe_code)]

// Minimal two-motor example for the IOBEWI ESP32-S3 bench.
use core::{fmt::Debug, panic::PanicInfo};
use esp_hal::{
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    time::Instant,
};
use esp_println::println;
use rust_tmc2209::{
    adapter::esp::{Bounds, EspError, EspPort, EspUart},
    address::Address,
    bus::{Budget, Bus, BusError},
    config::{ChopperMode, MotionMode, MotorConfig},
    helpers::{
        current::{Reference, Vsense},
        velocity,
    },
    registers::{Chopconf, Pwmconf, Vactual},
    transport::{Echo, Transport},
};

// Reuse the qualified bench timing hypotheses and one-shot BOOT gate.
#[allow(dead_code)]
#[path = "../motion_plan.rs"]
mod motion_plan;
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
    // Independent hardware cutoff is required even on panic/reset.
    halt()
}

fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

// Use only while both motors are inhibited.
fn checked<T, E: Debug>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => {
            println!("Error: {:?}", error);
            halt()
        }
    }
}

fn now_us() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

fn budget(duration_us: u64) -> Budget {
    Budget {
        deadline: now_us().saturating_add(duration_us),
        stage_polls: 200_000,
        total_polls: 300_000_000,
    }
}

// Bounded polling, including a stalled or regressing timer.
fn wait_ms() -> bool {
    let start = now_us();
    let mut last = start;
    for _ in 0..1_000_000 {
        let now = now_us();
        if now < last {
            return false;
        }
        if now - start >= 1_000 {
            return true;
        }
        last = now;
    }
    false
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());

    // 1. Inhibit both drivers before configuring the shared UART.
    // VM/VIO must be ready before MCU initialization.
    let mut left_enable = Output::new(p.GPIO7, Level::High, OutputConfig::default());
    let mut right_enable = Output::new(p.GPIO13, Level::High, OutputConfig::default());
    let _left_step = Output::new(p.GPIO16, Level::Low, OutputConfig::default());
    let _right_step = Output::new(p.GPIO21, Level::Low, OutputConfig::default());
    let _left_dir = Output::new(p.GPIO15, Level::Low, OutputConfig::default());
    let _right_dir = Output::new(p.GPIO14, Level::Low, OutputConfig::default());
    let button = Input::new(p.GPIO0, InputConfig::default().with_pull(Pull::Up));

    // 2. Open the bus at 230400 baud using full transcript mode.
    let uart = checked(EspPort::new(p.UART1, PROFILE.baud, p.GPIO9, p.GPIO8));
    let monitor = Input::new(p.GPIO17, InputConfig::default().with_pull(Pull::None));
    let mut adapter = checked(EspUart::new_with_transcript(uart, monitor, BOUNDS));
    let boot_faults = checked(adapter.initialize_rx(budget(5_000_000)));
    println!("BOOT_RX faults={:?}", boot_faults);
    let timing = adapter.timing();
    let addresses = [checked(Address::new(0)), checked(Address::new(1))];
    let mut bus = checked(Bus::new(
        Transport::new(adapter),
        &addresses,
        timing,
        Echo::Transcript,
    ));
    checked(bus.initialize(budget(5_000_000)));

    // 3. Apply the previously exercised 300 mA / 1/16 velocity profile.
    let config = checked(
        MotorConfig {
            sense_microohms: 110_000,
            vsense: Vsense::Low,
            reference: Reference::Internal,
            clock_hz: 12_000_000,
            run_rms_microamps: 300_000,
            hold_rms_microamps: 150_000,
            microsteps: 16,
            interpolate: true,
            reverse: false,
            chopper: ChopperMode::StealthChop {
                upper_step_millihz: None,
            },
            motion: MotionMode::InternalVelocity,
            powerdown_min_microseconds: 50_000,
            hold_delay_min_microseconds: 25_000,
            chopconf: checked(Chopconf::from_write(0x10010053)),
            pwmconf: checked(Pwmconf::from_write(0xc10d0024)),
            stall: None,
        }
        .prepare(),
    );
    for address in addresses {
        checked(bus.apply_config(address, &config, budget(10_000_000)));
    }

    let speed = checked(velocity::from_milli_rpm(5_000, 12_000_000, 200, 16));
    let zero = checked(Vactual::from_write(0));
    let run = checked(zero.with_velocity(speed.code()));

    // 4. Explicit one-shot authorization: release, press, release BOOT.
    println!("Ready. With wheels free, press and release BOOT to run once.");
    let mut gate = motion_plan::ArmGate::new();
    let mut armed = false;
    for _ in 0..120_000 {
        if gate.sample(button.is_low()) {
            armed = true;
            break;
        }
        if !wait_ms() {
            halt();
        }
    }
    if !armed || button.is_low() {
        halt();
    }

    // Recheck both nodes while inhibited before activation.
    for address in addresses {
        let sample = checked(bus.diagnostics(address, budget(5_000_000)));
        let raw = sample.raw();
        let driver = raw.driver_status();
        let before = raw.global_before();
        let after = raw.global_after();
        if raw.pins.version() != 0x21
            || raw.pins.enn() != 1
            || raw.pins.step() != 0
            || raw.pins.dir() != 0
            || raw.pins.spread_en() != 0
            || (raw.pins.ms1() | (raw.pins.ms2() << 1)) != u32::from(address.get())
            || driver.fault_indicated()
            || driver.overtemperature_warning
            || before.reset
            || before.driver_error
            || before.charge_pump_undervoltage
            || after.reset
            || after.driver_error
            || after.charge_pump_undervoltage
        {
            println!("Preflight failed");
            halt();
        }
    }
    if button.is_low() {
        halt();
    }

    // 5. Run at 5 rpm, then wait about two seconds after both confirmations.
    // No logging or unchecked error path while enabled.
    left_enable.set_low();
    right_enable.set_low();
    let result: Result<bool, BusError<EspError>> = (|| {
        for address in addresses {
            if button.is_low() {
                return Ok(false);
            }
            bus.write(address, run, budget(200_000))?;
        }
        for _ in 0..2_000 {
            if button.is_low() || !wait_ms() {
                return Ok(false);
            }
        }
        Ok(true)
    })();

    // 6. Always inhibit first, even if a write was uncertain.
    left_enable.set_high();
    right_enable.set_high();
    match result {
        Err(error) => {
            println!("Motion error: {:?}", error);
            // Do not retry or write on a potentially uncertain bus.
            halt();
        }
        Ok(completed) => {
            // Normal stop or local abort: clear the velocity while inhibited.
            for address in addresses {
                checked(bus.write(address, zero, budget(200_000)));
            }
            println!("Stopped; completed={}", completed);
        }
    }
    halt()
}
