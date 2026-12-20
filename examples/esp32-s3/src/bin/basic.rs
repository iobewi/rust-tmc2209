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
#[path = "../basic_session.rs"]
mod basic_session;
#[allow(dead_code)]
#[path = "../motion_plan.rs"]
mod motion_plan;
use basic_session::Action;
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
            // Keep CS at IRUN during the stationary AT1 opportunity.
            hold_rms_microamps: 300_000,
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
    // AT1/AT2 autoscaling prerequisites, checked before enabling.
    if config.run().code < 8
        || config.hold().code != config.run().code
        || config.pwmconf().pwm_autoscale() != 1
        || config.pwmconf().pwm_autograd() != 1
    {
        halt();
    }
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
        if button.is_low() {
            halt();
        }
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

    // 5. After fresh BOOT authorization, enable with STEP low and VACTUAL=0.
    // Give AT1 a stationary opportunity at IRUN, then require compatible
    // electrical diagnostic indications before any nonzero velocity command.
    // Keep diagnostics/logging distinct: no console output while enabled.
    let mut stationary = [None; 2];
    let result: Result<bool, BusError<EspError>> = basic_session::execute(armed, |action| {
        match action {
            Action::Continue => return Ok(!button.is_low()),
            Action::Enable => {
                left_enable.set_low();
                right_enable.set_low();
            }
            Action::WaitMillisecond => return Ok(wait_ms()),
            Action::CheckStationary(index) => {
                let raw = bus.diagnostics(addresses[index], budget(200_000))?.raw();
                stationary[index] = Some(raw);
                return Ok(basic_session::stationary_indications(
                    raw,
                    addresses[index],
                    config.run().code,
                ));
            }
            Action::Run(index) => bus.write(addresses[index], run, budget(200_000))?,
            Action::Inhibit => {
                left_enable.set_high();
                right_enable.set_high();
            }
            Action::Clear(index) => bus.write(addresses[index], zero, budget(200_000))?,
        }
        Ok(true)
    });

    // The dwell and sequential register indications are not proof of AT1,
    // AT2, or rotor position. At 5 rpm AT2 is not established.
    for (index, sample) in stationary.iter().enumerate() {
        if let Some(raw) = sample {
            let pwm = raw.pwm_status();
            println!("AT1 opportunity node={} PWM_OFS_AUTO={} PWM_GRAD_AUTO={} PWM_SCALE_SUM={} PWM_SCALE_AUTO={}",
                index, pwm.offset_auto, pwm.gradient_auto, pwm.scale_sum, pwm.scale_auto);
        }
    }
    match result {
        Err(error) => println!("Session error: {:?}", error),
        Ok(completed) => println!("Stopped; completed={}", completed),
    }
    halt()
}
