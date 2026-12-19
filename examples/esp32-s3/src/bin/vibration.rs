#![no_std]
#![no_main]
#![forbid(unsafe_code)]

// TMC-15/16/17/18 experimental chassis vibration bench; no production safety claim.
use core::{
    fmt::{Debug, Write as _},
    panic::PanicInfo,
};
use esp_hal::{
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    i2c::master::{Config as I2cConfig, I2c, SoftwareTimeout},
    rng::Rng,
    time::{Duration, Instant, Rate},
    Blocking,
};
use iobewi_console::{write_record, LineBuf};
use log::{error, info};
use rust_tmc2209::{
    adapter::esp::{Bounds, EspError, EspPort, EspUart},
    address::Address,
    bus::{Budget, Bus, BusError, State},
    config::PreparedConfig,
    registers::{Chopconf, Gconf, Ifcnt, Ioin, Pwmconf, Tstep, Vactual},
    transport::{Echo, Transport},
};

// Shared profile module also contains the integration-only profiles.
#[allow(dead_code)]
#[path = "../uart_profile.rs"]
mod uart_profile;

#[path = "../console_abort.rs"]
mod console_abort;
#[path = "../console_order.rs"]
mod console_order;
#[path = "../session_trace.rs"]
mod session_trace;
#[path = "../vibration_plan.rs"]
mod vibration_plan;
use lsm6ds33::{
    AccelerometerOutput, AccelerometerScale, GyroscopeFullScale, GyroscopeOutput, Lsm6ds33,
};
use session_trace::{crc32_update, Trace, TraceBuffer, TraceEvent, BLOCK_FRAMES};
use vibration_plan::{
    AcousticProfile, Command, CommandGate, CompareOrder, DualOrder, GatePoll, OperatingPoint,
    SessionMode, Window, ACOUSTIC_POINT, COMPARE_COUNT, DUAL_RPM, DUAL_SAMPLES, DYNAMIC_RPM,
    DYNAMIC_WRITE_BUDGET_US, RAMP_HOLD_US, RAMP_PERIOD_US, RAMP_RPM, REVERSE_RPM, SAMPLE_COUNT,
    SESSION_HIGH_US, SESSION_PULSES, SESSION_RELEASE_SAMPLE, SESSION_SWITCH_SAMPLE,
};

static SESSION_TRACE: TraceBuffer = TraceBuffer::new();

esp_bootloader_esp_idf::esp_app_desc!();

const _: () = assert!(iobewi_console::PRIMARY.same(iobewi_console::ConsoleBackend::Uart(0)));

// Hypotheses for this experimental bench only. NOT measured/qualified bounds.
const PRODUCTION_MOTION: bool = cfg!(feature = "uart-production-motion");
const PROFILE: uart_profile::Profile = if PRODUCTION_MOTION {
    uart_profile::RATE_230400
} else {
    uart_profile::BASELINE
};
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
        console_abort::inhibit(&mut self.enn, &mut self.step, &mut self.dir);
    }
}

struct DrivePins<'d> {
    left: MotorPins<'d>,
    right: MotorPins<'d>,
}

impl<'d> DrivePins<'d> {
    fn inhibit(&mut self) {
        self.left.inhibit();
        self.right.inhibit();
    }

    fn motor(&mut self, node: usize) -> &mut MotorPins<'d> {
        if node == 0 {
            &mut self.left
        } else {
            &mut self.right
        }
    }

    fn enable(&mut self, node: usize) {
        if node == 0 {
            self.left.enn.set_low();
        } else if node == 1 {
            self.right.enn.set_low();
        }
    }
}

#[derive(Debug)]
enum MotionError {
    Abort,
    Clock,
    PollBudget,
    Imu,
    SampleTiming,
    Clipping,
    PinState,
    Schedule,
    Console,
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

type Console<'d> = EspPort<'d>;

// Any RX activity once armed requests abort (send STOP followed by LF).
// Non-consuming bounded status; RX fault also aborts. No TX from this port.
fn check_abort(console: &mut Console<'_>) -> Result<(), MotionError> {
    match console_abort::check_abort(console) {
        Ok(()) => Ok(()),
        Err(console_abort::AbortSignal::Activity) => Err(MotionError::Abort),
        Err(console_abort::AbortSignal::Fault(error)) => {
            let _ = error;
            Err(MotionError::Console)
        }
    }
}

fn wait_interruptible(console: &mut Console<'_>, milliseconds: u32) -> Result<(), MotionError> {
    for _ in 0..milliseconds {
        check_abort(console)?;
        wait_us(1_000)?;
    }
    check_abort(console)
}

fn wait_for_command(console: &mut Console<'_>) -> Result<GatePoll, MotionError> {
    // Drop stale bytes before publishing a new challenge; never accept an
    // old queued command. A continuously flooded console fails closed.
    // Without an independent RX-wire idle monitor, never clear sticky faults.
    // A console fault requires explicit reinitialization while inhibited.
    let (challenge, mut gate) = console_order::prepare_gate(
        |discard| console.read_clean_snapshot(discard),
        || {
            let challenge = Rng::new().random();
            (challenge, CommandGate::new(challenge))
        },
    )
    .map_err(|_| MotionError::Console)?;
    info!(
        "COMMAND_WAIT nonce={:08x}; BASE/SWEEP nonce | RUN nonce node microsteps rpm [mode mA] | COMPARE nonce node fwd/rev | LISTEN nonce node rpm profile; LF",
        challenge
    );
    for _ in 0..120_000 {
        let outcome = gate.poll(|| {
            let mut byte = [0];
            match console.read_clean_snapshot(&mut byte) {
                Ok(0) => Ok(None),
                Ok(_) => Ok(Some(byte[0])),
                Err(_) => Err(MotionError::Console),
            }
        })?;
        if outcome != GatePoll::Pending {
            return Ok(outcome);
        }
        wait_us(1_000)?;
    }
    Ok(GatePoll::Pending)
}

// The previously selected no_std driver uses embedded-hal 0.2. The
// adapter is local to this example; no legacy traits enter the TMC crate.
struct LegacyI2c<'d>(I2c<'d, Blocking>);

impl embedded_hal_02::blocking::i2c::Write for LegacyI2c<'_> {
    type Error = esp_hal::i2c::master::Error;

    fn write(&mut self, address: u8, bytes: &[u8]) -> Result<(), Self::Error> {
        self.0.write(address, bytes)
    }
}

impl embedded_hal_02::blocking::i2c::WriteRead for LegacyI2c<'_> {
    type Error = esp_hal::i2c::master::Error;

    fn write_read(
        &mut self,
        address: u8,
        bytes: &[u8],
        buffer: &mut [u8],
    ) -> Result<(), Self::Error> {
        self.0.write_read(address, bytes, buffer)
    }
}

const IMU_ADDR: u8 = 0x6b;
const MAX_SAMPLE_GAP_US: u64 = 4_000;

fn read_imu<const N: usize>(i2c: &mut I2c<'_, Blocking>, reg: u8) -> Result<[u8; N], MotionError> {
    let mut buffer = [0; N];
    i2c.write_read(IMU_ADDR, &[reg], &mut buffer)
        .map_err(|_| MotionError::Imu)?;
    Ok(buffer)
}

fn init_imu(mut i2c: I2c<'_, Blocking>) -> I2c<'_, Blocking> {
    must("IMU reset", i2c.write(IMU_ADDR, &[0x12, 0x01]));
    must("IMU reset wait", wait_us(10_000));
    let mut imu = must(
        "LSM6DS33 identity",
        Lsm6ds33::new(LegacyI2c(i2c), IMU_ADDR).map_err(|(_, e)| e),
    );
    must("IMU high performance", imu.set_low_power_mode(false));
    must(
        "IMU accelerometer range",
        imu.set_accelerometer_scale(AccelerometerScale::G02),
    );
    must(
        "IMU gyro range",
        imu.set_gyroscope_scale(GyroscopeFullScale::Dps245),
    );
    must(
        "IMU accel ODR",
        imu.set_accelerometer_output(AccelerometerOutput::Rate416),
    );
    must(
        "IMU gyro ODR",
        imu.set_gyroscope_output(GyroscopeOutput::Rate416),
    );
    // The crate exposes converted floats only; use the released bus for
    // raw coherent burst reads and explicit block-data-update configuration.
    let mut i2c = imu.release().0;
    must("IMU BDU", i2c.write(IMU_ADDR, &[0x12, 0x44]));
    let identity = must("IMU WHO_AM_I", read_imu::<1>(&mut i2c, 0x0f))[0];
    let ctrl = must("IMU readback", read_imu::<3>(&mut i2c, 0x10));
    require(
        "IMU settings",
        identity == 0x69 && ctrl == [0x60, 0x60, 0x44],
    );
    info!("IMU_READY addr=6b WHO_AM_I=69 CTRL=60/60/44 ODR=416 accel=2g gyro=245dps");
    i2c
}

struct Capture {
    first_us: u64,
    window: Window,
    duration_us: u64,
    min_gap_us: u64,
    max_gap_us: u64,
}

fn sample(
    i2c: &mut I2c<'_, Blocking>,
    console: &mut Console<'_>,
) -> Result<([i16; 6], u64), MotionError> {
    let start = now_us();
    for _ in 0..64 {
        check_abort(console)?;
        let status = read_imu::<1>(i2c, 0x1e)?[0];
        let now = now_us();
        if now.checked_sub(start).ok_or(MotionError::Clock)? > 6_000 {
            return Err(MotionError::SampleTiming);
        }
        if status & 3 == 3 {
            let raw = read_imu::<12>(i2c, 0x22)?;
            let stamp = now_us();
            check_abort(console)?;
            if stamp.checked_sub(start).ok_or(MotionError::Clock)? > 6_000 {
                return Err(MotionError::SampleTiming);
            }
            // OUTX_L_G through OUTZ_H_XL: gyro XYZ, then accel XYZ.
            let mut values = [0; 6];
            for (dst, bytes) in values.iter_mut().zip(raw.as_chunks::<2>().0) {
                *dst = i16::from_le_bytes(*bytes);
            }
            return Ok((values, stamp));
        }
        wait_us(100)?;
    }
    Err(MotionError::SampleTiming)
}

fn capture(
    i2c: &mut I2c<'_, Blocking>,
    console: &mut Console<'_>,
    count: u32,
) -> Result<Capture, MotionError> {
    capture_inner(i2c, console, count, None)
}

fn capture_inner(
    i2c: &mut I2c<'_, Blocking>,
    console: &mut Console<'_>,
    count: u32,
    mut session: Option<(&mut Trace<'_>, &mut MotorPins<'_>, SessionMode)>,
) -> Result<Capture, MotionError> {
    // Drop any pending pre-window pair, then consume data-ready pairs only.
    let _ = sample(i2c, console)?;
    let mut window = if session.is_none() && (2..SAMPLE_COUNT).contains(&count) {
        Window::new()
    } else {
        Window::with_limit(count).ok_or(MotionError::SampleTiming)?
    };
    let mut first = 0;
    let mut previous = 0;
    let mut min_gap = u64::MAX;
    let mut max_gap = 0;
    for index in 0..count {
        check_abort(console)?;
        if let Some((trace, motor, mode)) = session.as_mut() {
            if index == SESSION_RELEASE_SAMPLE || index == SESSION_SWITCH_SAMPLE {
                let releasing = index == SESSION_RELEASE_SAMPLE;
                let release_mode = *mode == SessionMode::Release;
                let before_us = now_us();
                if release_mode {
                    if releasing {
                        motor.enn.set_high();
                    } else {
                        motor.enn.set_low();
                    }
                }
                let after_us = now_us();
                if !trace.record_event(TraceEvent {
                    index,
                    before_us,
                    after_us,
                    enn_before: release_mode && !releasing,
                    enn_after: release_mode && releasing,
                }) {
                    return Err(MotionError::SampleTiming);
                }
            }
        }
        let (values, time) = sample(i2c, console)?;
        if index == 0 {
            first = time;
        } else {
            let gap = time.checked_sub(previous).ok_or(MotionError::Clock)?;
            if !(1_000..=MAX_SAMPLE_GAP_US).contains(&gap) {
                return Err(MotionError::SampleTiming);
            }
            min_gap = min_gap.min(gap);
            max_gap = max_gap.max(gap);
        }
        previous = time;
        if !window.push(values) {
            return Err(MotionError::Clipping);
        }
        if let Some((trace, _, _)) = session.as_mut() {
            if !trace.push(time, values) {
                return Err(MotionError::SampleTiming);
            }
        }
    }
    Ok(Capture {
        first_us: first,
        window,
        duration_us: previous.checked_sub(first).ok_or(MotionError::Clock)?,
        min_gap_us: min_gap,
        max_gap_us: max_gap,
    })
}

fn session_leg(motor: &mut MotorPins<'_>, console: &mut Console<'_>) -> Result<(), MotionError> {
    for index in 0..SESSION_PULSES {
        check_abort(console)?;
        motor.step.set_high();
        let high = wait_us(SESSION_HIGH_US);
        motor.step.set_low();
        high?;
        check_abort(console)?;
        wait_us(vibration_plan::session_period_us(index) - SESSION_HIGH_US)?;
    }
    check_abort(console)
}

fn report(stage: usize, capture: Capture) {
    info!(
        "WINDOW stage={} samples={} elapsed_us={} min_gap={} max_gap={}",
        stage, capture.window.count, capture.duration_us, capture.min_gap_us, capture.max_gap_us
    );
    for (axis, stats) in capture.window.axes.into_iter().enumerate() {
        let rms = stats.rms_milli_lsb(capture.window.count);
        match rms {
            Some(rms) => info!(
                "VIB stage={} axis={} sum={} sum_sq={} min={} max={} rms_milli_lsb={}",
                stage, axis, stats.sum, stats.sum_sq, stats.min, stats.max, rms
            ),
            None => {
                error!("FAIL statistics stage={}", stage);
                halt();
            }
        }
    }
}

// Called only after both drivers have been inhibited and checked.
// Each record fits in LineBuf<256>; hex encodes four 16-byte frames.
fn report_trace(trace: &Trace<'_>, node: usize, mode: SessionMode) {
    require("complete session trace", trace.complete());
    info!(
        "TRACE_BEGIN v=1 node={} mode={:?} count={} origin_us={} odr=416",
        node,
        mode,
        trace.count(),
        trace.origin_us()
    );
    for event in trace.events().into_iter().flatten() {
        info!(
            "TRACE_EVENT index={} before_us={} after_us={} enn_before={} enn_after={}",
            event.index,
            event.before_us,
            event.after_us,
            u8::from(event.enn_before),
            u8::from(event.enn_after)
        );
    }
    let mut total_crc = !0;
    for start in (0..trace.count()).step_by(BLOCK_FRAMES as usize) {
        let count = BLOCK_FRAMES.min(trace.count() - start);
        let mut block_crc = !0;
        let mut line = LineBuf::<256>::new();
        must(
            "trace header",
            write!(line, "TRACE_BLOCK start={} count={} data=", start, count),
        );
        for index in start..start + count {
            let frame = must(
                "trace frame",
                trace.frame(index).ok_or(MotionError::SampleTiming),
            );
            block_crc = crc32_update(block_crc, &frame);
            total_crc = crc32_update(total_crc, &frame);
            for byte in frame {
                must("trace hex", write!(line, "{:02x}", byte));
            }
        }
        must("trace CRC", write!(line, " crc32={:08x}", !block_crc));
        write_line(line);
    }
    info!("TRACE_END count={} crc32={:08x}", trace.count(), !total_crc);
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

fn finish_capture(stage: usize, result: Result<Capture, MotionError>) -> bool {
    match result {
        Ok(capture) => {
            report(stage, capture);
            true
        }
        Err(MotionError::Abort) => {
            info!("STOPPED stage={}; drivers inhibited", stage);
            false
        }
        Err(error) => {
            error!(
                "FAIL sample stage={} cause={:?}; drivers inhibited",
                stage, error
            );
            halt();
        }
    }
}

fn write_velocity(bus: &mut Bus<EspUart<'_>>, address: Address, code: i32) {
    let initial = must("VACTUAL word", Vactual::from_write(0));
    let command = must("velocity encoding", initial.with_velocity(code));
    must("VACTUAL write", bus.write(address, command, budget()));
    info!("VELOCITY node={} code={} confirmed", address.get(), code);
}

#[derive(Debug)]
enum DynamicError {
    Motion(MotionError),
    Bus(BusError<EspError>),
}

impl From<MotionError> for DynamicError {
    fn from(error: MotionError) -> Self {
        Self::Motion(error)
    }
}

struct DynamicRecord {
    start_us: u64,
    confirmed_us: u64,
    capture: Capture,
    ioin: u32,
    tstep: u32,
}

// A compact record avoids keeping 31 full Capture structures on the stack.
// RMS is calculated by the same integer oracle as WINDOW/VIB; peak-to-peak
// retains the short-window excursion. These are summaries, not raw traces.
struct RampRecord {
    start_us: u64,
    confirmed_us: u64,
    first_us: u64,
    duration_us: u32,
    min_gap_us: u16,
    max_gap_us: u16,
    rms: [u32; 6],
    peak_to_peak: [u16; 6],
}

impl RampRecord {
    fn new(start_us: u64, confirmed_us: u64, capture: Capture) -> Result<Self, MotionError> {
        let mut rms = [0; 6];
        let mut peak_to_peak = [0; 6];
        for ((rms, peak), axis) in rms
            .iter_mut()
            .zip(&mut peak_to_peak)
            .zip(capture.window.axes)
        {
            *rms = axis
                .rms_milli_lsb(capture.window.count)
                .and_then(|value| u32::try_from(value).ok())
                .ok_or(MotionError::SampleTiming)?;
            *peak = u16::try_from(i32::from(axis.max) - i32::from(axis.min))
                .map_err(|_| MotionError::SampleTiming)?;
        }
        Ok(Self {
            start_us,
            confirmed_us,
            first_us: capture.first_us,
            duration_us: u32::try_from(capture.duration_us).map_err(|_| MotionError::Clock)?,
            min_gap_us: u16::try_from(capture.min_gap_us).map_err(|_| MotionError::Clock)?,
            max_gap_us: u16::try_from(capture.max_gap_us).map_err(|_| MotionError::Clock)?,
            rms,
            peak_to_peak,
        })
    }
}

#[derive(Clone, Copy)]
struct DualWriteStamp {
    start_us: u64,
    confirmed_us: u64,
}

// Bounded, STOP-aware monotonic wait with no skipped/catch-up steps.
fn ramp_wait(console: &mut Console<'_>, target: u64) -> Result<(), MotionError> {
    let mut previous = now_us();
    for _ in 0..30_000 {
        check_abort(console)?;
        let now = now_us();
        if now < previous {
            return Err(MotionError::Clock);
        }
        if now >= target {
            return if vibration_plan::ramp_start_ok(target, now) {
                Ok(())
            } else {
                Err(MotionError::Schedule)
            };
        }
        previous = now;
        wait_us(100)?;
    }
    Err(MotionError::PollBudget)
}

fn ramp_observe(
    bus: &mut Bus<EspUart<'_>>,
    console: &mut Console<'_>,
    address: Address,
) -> Result<(u32, u32), DynamicError> {
    check_abort(console)?;
    let ioin = bus
        .read::<Ioin>(address, dynamic_budget(now_us())?)
        .map_err(DynamicError::Bus)?;
    if ioin.enn() != 0
        || ioin.step() != 0
        || ioin.dir() != 0
        || ioin.version() != 0x21
        || ioin.spread_en() != 0
        || (ioin.ms1() | (ioin.ms2() << 1)) != u32::from(address.get())
    {
        return Err(MotionError::PinState.into());
    }
    check_abort(console)?;
    let tstep = bus
        .read::<Tstep>(address, dynamic_budget(now_us())?)
        .map_err(DynamicError::Bus)?;
    check_abort(console)?;
    Ok((ioin.raw(), tstep.raw()))
}

fn dynamic_budget(start_us: u64) -> Result<Budget, MotionError> {
    Ok(Budget {
        deadline: start_us
            .checked_add(DYNAMIC_WRITE_BUDGET_US)
            .ok_or(MotionError::Clock)?,
        stage_polls: 200_000,
        total_polls: 20_000_000,
    })
}

// No logging, panicking or retrying inside the energized path. The whole
// verified transaction has one cumulative absolute deadline/poll budget.
// STOP is polled before/after this blocking operation, not within it.
fn dynamic_write(
    bus: &mut Bus<EspUart<'_>>,
    address: Address,
    command: Vactual,
    start_us: u64,
) -> Result<(), DynamicError> {
    bus.write(address, command, dynamic_budget(start_us)?)
        .map_err(DynamicError::Bus)
}

enum Measurement {
    Legacy,
    Point(OperatingPoint),
    Acoustic(AcousticProfile),
}

struct Bench<'d> {
    pins: DrivePins<'d>,
    console: Console<'d>,
    bus: Bus<EspUart<'d>>,
    i2c: I2c<'d, Blocking>,
    addresses: [Address; 2],
}

impl Bench<'_> {
    fn baseline(&mut self, stage: usize) -> bool {
        self.pins.inhibit();
        info!("BASELINE stage={}; drivers inhibited", stage);
        finish_capture(
            stage,
            capture(&mut self.i2c, &mut self.console, SAMPLE_COUNT),
        )
    }

    fn measure(
        &mut self,
        stage: usize,
        node: usize,
        microsteps: u16,
        milli_rpm: i64,
        measurement: Measurement,
    ) -> bool {
        self.pins.inhibit();
        if let Err(error) = check_abort(&mut self.console) {
            return finish_capture(stage, Err(error));
        }
        check_nodes(&mut self.bus, self.addresses, stage);
        let address = self.addresses[node];
        let (profile, point, acoustic) = match measurement {
            Measurement::Point(point) => (
                must("profile", vibration_plan::prepare_point(microsteps, point)),
                Some(point),
                None,
            ),
            Measurement::Legacy => (
                must("profile", vibration_plan::prepare(microsteps)),
                None,
                None,
            ),
            Measurement::Acoustic(acoustic) => (
                must(
                    "acoustic profile",
                    vibration_plan::prepare_acoustic(acoustic),
                ),
                Some(ACOUSTIC_POINT),
                Some(acoustic),
            ),
        };
        let count = if let Some(acoustic) = acoustic {
            must(
                "acoustic sample count",
                vibration_plan::acoustic_sample_count(milli_rpm, acoustic)
                    .ok_or(MotionError::SampleTiming),
            )
        } else if point.is_some() {
            must(
                "sample count",
                vibration_plan::compare_sample_count(milli_rpm).ok_or(MotionError::SampleTiming),
            )
        } else {
            SAMPLE_COUNT
        };
        configure(&mut self.bus, address, profile);
        if let Some(acoustic) = acoustic {
            let raw = profile.chopconf().raw();
            info!(
                "ACOUSTIC stage={} node={} profile={:?} CHOPCONF={:08x} TOFF={} HSTRT={} HEND={}",
                stage,
                address.get(),
                acoustic,
                raw,
                raw & 15,
                (raw >> 4) & 7,
                (raw >> 7) & 15
            );
        }
        if let Some(point) = point {
            info!(
                "POINT stage={} node={} mode={:?} requested_ma={} IRUN={} IHOLD={} run_upper_ua={} hold_upper_ua={} samples={}",
                stage,
                address.get(),
                point.regulation,
                point.current.milliamps(),
                profile.run().code,
                profile.hold().code,
                profile.run().estimate.rms_upper_microamps.ceil(),
                profile.hold().estimate.rms_upper_microamps.ceil(),
                count
            );
        }
        let code = must("velocity", vibration_plan::velocity(microsteps, milli_rpm)).code();
        info!(
            "TRIAL stage={} node={} microsteps={} nominal_milli_rpm={} code={}",
            stage,
            address.get(),
            microsteps,
            milli_rpm,
            code
        );
        // Stationary tuning interval with confirmed VACTUAL=0.
        // Never log or access the TMC bus with ENN low.
        if let Err(error) = check_abort(&mut self.console) {
            return finish_capture(stage, Err(error));
        }
        self.pins.enable(node);
        let stationary = wait_interruptible(&mut self.console, 500);
        let stationary = console_order::inhibit_then(|| self.pins.inhibit(), || stationary);
        if let Err(error) = stationary {
            return finish_capture(stage, Err(error));
        }
        write_velocity(&mut self.bus, address, code);
        let result = (|| {
            check_abort(&mut self.console)?;
            self.pins.enable(node);
            wait_interruptible(&mut self.console, 500)?;
            capture(&mut self.i2c, &mut self.console, count)
        })();
        // Local inhibition FIRST, including on STOP and sample failure.
        let completed = console_order::inhibit_then(
            || self.pins.inhibit(),
            || {
                write_velocity(&mut self.bus, address, 0);
                finish_capture(stage, result)
            },
        );
        check_nodes(&mut self.bus, self.addresses, stage);
        if completed {
            if let Err(error) = wait_interruptible(&mut self.console, 500) {
                return finish_capture(stage, Err(error));
            }
        }
        completed
    }

    fn session(&mut self, node: usize, mode: SessionMode) -> bool {
        self.pins.inhibit();
        if let Err(error) = check_abort(&mut self.console) {
            return finish_capture(1, Err(error));
        }
        check_nodes(&mut self.bus, self.addresses, 0);
        let address = self.addresses[node];
        configure(
            &mut self.bus,
            address,
            must("session profile", vibration_plan::prepare_session()),
        );
        check_nodes(&mut self.bus, self.addresses, 1);
        info!(
            "SESSION_BEGIN node={} mode={:?} pulses_per_leg={} release_sample={} switch_sample={}",
            node, mode, SESSION_PULSES, SESSION_RELEASE_SAMPLE, SESSION_SWITCH_SAMPLE
        );
        let mut trace = must(
            "session trace lease",
            SESSION_TRACE
                .begin(now_us())
                .ok_or(MotionError::SampleTiming),
        );
        // Both cases have exactly the same pulse and sampling plan. No
        // configuration, logging or UART motor traffic while enabled.
        let result = (|| {
            check_abort(&mut self.console)?;
            self.pins.enable(node);
            wait_interruptible(&mut self.console, 500)?;
            session_leg(self.pins.motor(node), &mut self.console)?;
            // Let the interpolator settle before the pause intervention.
            wait_interruptible(&mut self.console, 500)?;
            let motor = self.pins.motor(node);
            let capture = capture_inner(
                &mut self.i2c,
                &mut self.console,
                SAMPLE_COUNT,
                Some((&mut trace, &mut *motor, mode)),
            )?;
            wait_interruptible(&mut self.console, 200)?;
            session_leg(motor, &mut self.console)?;
            wait_interruptible(&mut self.console, 500)?;
            Ok(capture)
        })();
        // On every exit, also when a pulse wait or IMU read fails.
        let completed = console_order::inhibit_then(
            || self.pins.inhibit(),
            || finish_capture(2, result),
        );
        check_nodes(&mut self.bus, self.addresses, 3);
        if completed {
            report_trace(&trace, node, mode);
            info!(
                "SESSION_DONE node={} mode={:?} legs=2 pulses={} drivers inhibited",
                node,
                mode,
                2 * SESSION_PULSES
            );
        }
        completed
    }

    fn dynamic(&mut self, node: usize) -> bool {
        self.pins.inhibit();
        if let Err(error) = check_abort(&mut self.console) {
            return finish_capture(1, Err(error));
        }
        check_nodes(&mut self.bus, self.addresses, 0);
        let address = self.addresses[node];
        let peer = self.addresses[1 - node];
        configure(
            &mut self.bus,
            address,
            must("dynamic profile", vibration_plan::prepare_dynamic()),
        );
        check_nodes(&mut self.bus, self.addresses, 1);
        let before = must("dynamic IFCNT", self.bus.read::<Ifcnt>(address, budget())).count();
        let peer_before = must("peer IFCNT", self.bus.read::<Ifcnt>(peer, budget())).count();
        // Precompute all words while inhibited. No arbitrary serial velocity.
        let codes = DYNAMIC_RPM
            .map(|rpm| must("dynamic speed", vibration_plan::velocity(16, rpm * 1000)).code());
        let words = codes.map(|code| {
            must(
                "dynamic word",
                Vactual::from_write(0).and_then(|v| v.with_velocity(code)),
            )
        });
        let zero = words[0];
        let mut records: [Option<DynamicRecord>; DYNAMIC_RPM.len()] =
            core::array::from_fn(|_| None);
        let mut confirmed = 0u32;
        info!(
            "DYNAMIC_BEGIN node={} writes={} samples_per_step={} deadline_us={}",
            node,
            DYNAMIC_RPM.len(),
            SAMPLE_COUNT,
            DYNAMIC_WRITE_BUDGET_US
        );
        // Unlike SESSION, this one experiment deliberately uses the motor
        // UART while enabled. ENN never changes within the nominal sequence.
        let result: Result<(), DynamicError> = (|| {
            check_abort(&mut self.console)?;
            self.pins.enable(node);
            wait_interruptible(&mut self.console, 500)?;
            for (record, word) in records.iter_mut().zip(words) {
                check_abort(&mut self.console)?;
                let start_us = now_us();
                dynamic_write(&mut self.bus, address, word, start_us)?;
                confirmed += 1;
                let confirmed_us = now_us();
                if confirmed_us
                    .checked_sub(start_us)
                    .is_none_or(|elapsed| elapsed > DYNAMIC_WRITE_BUDGET_US)
                {
                    return Err(MotionError::Clock.into());
                }
                check_abort(&mut self.console)?;
                // Sampling is not concurrent with the verified bus write.
                // Discard pending data, then report a strictly timed window.
                let capture = capture(&mut self.i2c, &mut self.console, SAMPLE_COUNT)?;
                if capture.first_us < confirmed_us {
                    return Err(MotionError::Clock.into());
                }
                // Confirm ENN is still low using the driver's own input
                // observation. Keep TSTEP as a raw sequencer indication.
                check_abort(&mut self.console)?;
                let ioin = self
                    .bus
                    .read::<Ioin>(address, dynamic_budget(now_us())?)
                    .map_err(DynamicError::Bus)?;
                if ioin.enn() != 0
                    || ioin.step() != 0
                    || ioin.dir() != 0
                    || ioin.version() != 0x21
                    || ioin.spread_en() != 0
                    || (ioin.ms1() | (ioin.ms2() << 1)) != u32::from(address.get())
                {
                    return Err(MotionError::PinState.into());
                }
                check_abort(&mut self.console)?;
                let tstep = self
                    .bus
                    .read::<Tstep>(address, dynamic_budget(now_us())?)
                    .map_err(DynamicError::Bus)?;
                check_abort(&mut self.console)?;
                *record = Some(DynamicRecord {
                    start_us,
                    confirmed_us,
                    capture,
                    ioin: ioin.raw(),
                    tstep: tstep.raw(),
                });
            }
            check_abort(&mut self.console)?;
            Ok(())
        })();
        // Inhibit FIRST on every exit. A failed/uncertain write is never
        // retried. Even a confirmed zero is not an emergency stop.
        let completed = console_order::inhibit_then(
            || self.pins.inhibit(),
            || match result {
                Ok(()) => true,
                Err(DynamicError::Bus(error)) => {
                    error!(
                        "FAIL dynamic bus node={} confirmed={} cause={:?}; drivers inhibited",
                        node, confirmed, error
                    );
                    halt();
                }
                Err(DynamicError::Motion(error)) => {
                    // A known healthy bus can receive an explicit zero only
                    // after inhibition. No recovery or replay of an unsure word.
                    if self.bus.state() != State::Ready {
                        error!("FAIL dynamic state; drivers inhibited");
                        halt();
                    }
                    must(
                        "dynamic cleanup zero",
                        dynamic_write(&mut self.bus, address, zero, now_us()),
                    );
                    confirmed += 1;
                    info!(
                        "DYNAMIC_CLEANUP node={} code=0 confirmed; drivers inhibited",
                        node
                    );
                    match error {
                        MotionError::Abort => {
                            info!("STOPPED stage=1; drivers inhibited");
                            false
                        }
                        other => {
                            error!("FAIL dynamic cause={:?}; drivers inhibited", other);
                            halt();
                        }
                    }
                }
            },
        );
        let after = must("dynamic IFCNT", self.bus.read::<Ifcnt>(address, budget())).count();
        let peer_after = must("peer IFCNT", self.bus.read::<Ifcnt>(peer, budget())).count();
        info!(
            "DYNAMIC_IFCNT node={} target={}->{} peer={}->{} confirmed={}",
            node, before, after, peer_before, peer_after, confirmed
        );
        require(
            "dynamic write isolation",
            (after.wrapping_sub(before) & 0xff) == confirmed && peer_before == peer_after,
        );
        check_nodes(&mut self.bus, self.addresses, 2);
        if completed {
            require("dynamic writes", confirmed == DYNAMIC_RPM.len() as u32);
            for (index, record) in records.into_iter().enumerate() {
                let record = must("dynamic capture", record.ok_or(MotionError::SampleTiming));
                info!(
                    "DYNAMIC_STEP index={} rpm={} code={} start_us={} confirmed_us={} first_sample_us={} IOIN={:08x} TSTEP={:08x}",
                    index, DYNAMIC_RPM[index], codes[index], record.start_us, record.confirmed_us, record.capture.first_us, record.ioin, record.tstep
                );
                report(index + 1, record.capture);
            }
            info!(
                "DYNAMIC_DONE node={} writes={} final_code=0; drivers inhibited",
                node, confirmed
            );
        }
        completed
    }

    fn ramp<const N: usize>(
        &mut self,
        node: usize,
        label: &str,
        speeds: [i64; N],
        step: impl Fn(usize) -> Option<(u64, u32)>,
    ) -> bool {
        self.pins.inhibit();
        if let Err(error) = check_abort(&mut self.console) {
            return finish_capture(1, Err(error));
        }
        check_nodes(&mut self.bus, self.addresses, 0);
        let address = self.addresses[node];
        let peer = self.addresses[1 - node];
        configure(
            &mut self.bus,
            address,
            must("ramp profile", vibration_plan::prepare_dynamic()),
        );
        check_nodes(&mut self.bus, self.addresses, 1);
        let before = must("ramp IFCNT", self.bus.read::<Ifcnt>(address, budget())).count();
        let peer_before = must("ramp peer IFCNT", self.bus.read::<Ifcnt>(peer, budget())).count();
        let codes =
            speeds.map(|rpm| must("ramp speed", vibration_plan::velocity(16, rpm * 1000)).code());
        let words = codes.map(|code| {
            must(
                "ramp word",
                Vactual::from_write(0).and_then(|v| v.with_velocity(code)),
            )
        });
        let zero = words[0];
        let mut records: [Option<RampRecord>; N] = core::array::from_fn(|_| None);
        let mut observations = [(0u32, 0u32); 5];
        let mut observation_count = 1;
        let mut confirmed = 0u32;
        let mut end_us = 0;
        info!(
            "{}_BEGIN node={} writes={} period_us={} hold_us={}",
            label, node, N, RAMP_PERIOD_US, RAMP_HOLD_US
        );
        let result: Result<(), DynamicError> = (|| {
            check_abort(&mut self.console)?;
            self.pins.enable(node);
            wait_interruptible(&mut self.console, 500)?;
            observations[0] = ramp_observe(&mut self.bus, &mut self.console, address)?;
            let mut next_start = None;
            for (index, (record, word)) in records.iter_mut().zip(words).enumerate() {
                let (dwell_us, count) = step(index).ok_or(MotionError::Schedule)?;
                check_abort(&mut self.console)?;
                let start_us = now_us();
                if let Some(target) = next_start {
                    if !vibration_plan::ramp_start_ok(target, start_us) {
                        return Err(MotionError::Schedule.into());
                    }
                }
                dynamic_write(&mut self.bus, address, word, start_us)?;
                confirmed += 1;
                let confirmed_us = now_us();
                if confirmed_us
                    .checked_sub(start_us)
                    .is_none_or(|elapsed| elapsed > DYNAMIC_WRITE_BUDGET_US)
                {
                    return Err(MotionError::Clock.into());
                }
                check_abort(&mut self.console)?;
                let capture = capture(&mut self.i2c, &mut self.console, count)?;
                if capture.first_us < confirmed_us {
                    return Err(MotionError::Clock.into());
                }
                *record = Some(RampRecord::new(start_us, confirmed_us, capture)?);
                if dwell_us == RAMP_HOLD_US {
                    let slot = observations
                        .get_mut(observation_count)
                        .ok_or(MotionError::Schedule)?;
                    *slot = ramp_observe(&mut self.bus, &mut self.console, address)?;
                    observation_count += 1;
                }
                let target = start_us.checked_add(dwell_us).ok_or(MotionError::Clock)?;
                ramp_wait(&mut self.console, target)?;
                next_start = Some(target);
            }
            end_us = now_us();
            let target = next_start.ok_or(MotionError::Schedule)?;
            if !vibration_plan::ramp_start_ok(target, end_us) {
                return Err(MotionError::Schedule.into());
            }
            check_abort(&mut self.console)?;
            Ok(())
        })();
        // Always inhibit before cleanup, logging, or any diagnostic call.
        let completed = console_order::inhibit_then(
            || self.pins.inhibit(),
            || match result {
                Ok(()) => true,
                Err(DynamicError::Bus(error)) => {
                    error!(
                        "FAIL ramp bus node={} confirmed={} cause={:?}; drivers inhibited",
                        node, confirmed, error
                    );
                    halt();
                }
                Err(DynamicError::Motion(error)) => {
                    if self.bus.state() != State::Ready {
                        error!("FAIL ramp state; drivers inhibited");
                        halt();
                    }
                    must(
                        "ramp cleanup zero",
                        dynamic_write(&mut self.bus, address, zero, now_us()),
                    );
                    confirmed += 1;
                    info!(
                        "{}_CLEANUP node={} code=0 confirmed; drivers inhibited",
                        label, node
                    );
                    match error {
                        MotionError::Abort => {
                            info!("STOPPED stage=1; drivers inhibited");
                            false
                        }
                        other => {
                            error!("FAIL ramp cause={:?}; drivers inhibited", other);
                            halt();
                        }
                    }
                }
            },
        );
        let after = must("ramp IFCNT", self.bus.read::<Ifcnt>(address, budget())).count();
        let peer_after = must("ramp peer IFCNT", self.bus.read::<Ifcnt>(peer, budget())).count();
        info!(
            "{}_IFCNT node={} target={}->{} peer={}->{} confirmed={}",
            label, node, before, after, peer_before, peer_after, confirmed
        );
        require(
            "ramp write isolation",
            (after.wrapping_sub(before) & 0xff) == confirmed && peer_before == peer_after,
        );
        check_nodes(&mut self.bus, self.addresses, 2);
        if completed {
            require("ramp writes", confirmed == N as u32);
            for (index, record) in records.into_iter().enumerate() {
                let record = must("ramp record", record.ok_or(MotionError::SampleTiming));
                let (_, count) = must("ramp step", step(index).ok_or(MotionError::Schedule));
                info!("{}_STEP index={} rpm={} code={} start_us={} confirmed_us={} first_us={} duration_us={} samples={} min_gap={} max_gap={}",
                    label, index, speeds[index], codes[index], record.start_us, record.confirmed_us, record.first_us,
                    record.duration_us, count, record.min_gap_us, record.max_gap_us);
                for (axis, (rms, peak)) in
                    record.rms.into_iter().zip(record.peak_to_peak).enumerate()
                {
                    info!(
                        "{}_VIB index={} axis={} rms_milli_lsb={} peak_to_peak={}",
                        label, index, axis, rms, peak
                    );
                }
            }
            for (index, (ioin, tstep)) in
                observations.into_iter().take(observation_count).enumerate()
            {
                info!(
                    "{}_OBS point={} IOIN={:08x} TSTEP={:08x}",
                    label, index, ioin, tstep
                );
            }
            info!(
                "{}_DONE node={} writes={} final_code=0 end_us={}; drivers inhibited",
                label, node, confirmed, end_us
            );
        }
        completed
    }

    fn dual(&mut self, order: DualOrder) -> bool {
        self.pins.inhibit();
        if let Err(error) = check_abort(&mut self.console) {
            return finish_capture(1, Err(error));
        }
        check_nodes(&mut self.bus, self.addresses, 0);
        let addresses = self.addresses;
        for address in addresses {
            configure(
                &mut self.bus,
                address,
                must("dual profile", vibration_plan::prepare_dynamic()),
            );
        }
        check_nodes(&mut self.bus, addresses, 1);
        let before = addresses
            .map(|address| must("dual IFCNT", self.bus.read::<Ifcnt>(address, budget())).count());
        let codes = DUAL_RPM.map(|pair| {
            pair.map(|rpm| must("dual speed", vibration_plan::velocity(16, rpm * 1000)).code())
        });
        let words = codes.map(|pair| {
            pair.map(|code| {
                must(
                    "dual word",
                    Vactual::from_write(0).and_then(|v| v.with_velocity(code)),
                )
            })
        });
        let zero = words[0][0];
        let mut stamps = [[None::<DualWriteStamp>; 2]; DUAL_RPM.len()];
        let mut records: [Option<RampRecord>; DUAL_RPM.len()] = core::array::from_fn(|_| None);
        let mut observations = [[(0u32, 0u32); 2]; DUAL_RPM.len()];
        let mut confirmed = [0u32; 2];
        let mut end_us = 0;
        info!(
            "DUAL_BEGIN order={:?} pairs={} dwell_us={} samples={}",
            order,
            DUAL_RPM.len(),
            RAMP_HOLD_US,
            DUAL_SAMPLES
        );
        let result: Result<(), DynamicError> = (|| {
            check_abort(&mut self.console)?;
            self.pins.enable(0);
            check_abort(&mut self.console)?;
            self.pins.enable(1);
            wait_interruptible(&mut self.console, 500)?;
            let mut next_start = None;
            for (index, pair) in words.into_iter().enumerate() {
                let mut pair_start = 0;
                let mut pair_confirmed = 0;
                for (slot, node) in order.nodes().into_iter().enumerate() {
                    check_abort(&mut self.console)?;
                    let start_us = now_us();
                    if slot == 0 {
                        pair_start = start_us;
                        if let Some(target) = next_start {
                            if !vibration_plan::ramp_start_ok(target, start_us) {
                                return Err(MotionError::Schedule.into());
                            }
                        }
                    } else if !vibration_plan::ramp_start_ok(pair_confirmed, start_us) {
                        return Err(MotionError::Schedule.into());
                    }
                    dynamic_write(&mut self.bus, addresses[node], pair[node], start_us)?;
                    confirmed[node] += 1;
                    let confirmed_us = now_us();
                    stamps[index][node] = Some(DualWriteStamp {
                        start_us,
                        confirmed_us,
                    });
                    if confirmed_us
                        .checked_sub(start_us)
                        .is_none_or(|elapsed| elapsed > DYNAMIC_WRITE_BUDGET_US)
                    {
                        return Err(MotionError::Clock.into());
                    }
                    pair_confirmed = confirmed_us;
                    check_abort(&mut self.console)?;
                }
                let capture = capture(&mut self.i2c, &mut self.console, DUAL_SAMPLES)?;
                if capture.first_us < pair_confirmed {
                    return Err(MotionError::Clock.into());
                }
                records[index] = Some(RampRecord::new(pair_start, pair_confirmed, capture)?);
                for (node, address) in addresses.into_iter().enumerate() {
                    observations[index][node] =
                        ramp_observe(&mut self.bus, &mut self.console, address)?;
                }
                let target = pair_start
                    .checked_add(RAMP_HOLD_US)
                    .ok_or(MotionError::Clock)?;
                ramp_wait(&mut self.console, target)?;
                next_start = Some(target);
            }
            end_us = now_us();
            let target = next_start.ok_or(MotionError::Schedule)?;
            if !vibration_plan::ramp_start_ok(target, end_us) {
                return Err(MotionError::Schedule.into());
            }
            check_abort(&mut self.console)?;
            Ok(())
        })();
        // Both bridges are inhibited before any logging or cleanup call.
        let completed = console_order::inhibit_then(
            || self.pins.inhibit(),
            || match result {
                Ok(()) => true,
                Err(DynamicError::Bus(error)) => {
                    error!(
                        "FAIL dual bus confirmed={:?} cause={:?}; drivers inhibited",
                        confirmed, error
                    );
                    halt();
                }
                Err(DynamicError::Motion(error)) => {
                    if self.bus.state() != State::Ready {
                        error!("FAIL dual state; drivers inhibited");
                        halt();
                    }
                    // A failed cleanup halts: both bridges are already inhibited.
                    for node in order.nodes() {
                        must(
                            "dual cleanup zero",
                            dynamic_write(&mut self.bus, addresses[node], zero, now_us()),
                        );
                        confirmed[node] += 1;
                        info!(
                            "DUAL_CLEANUP node={} code=0 confirmed; drivers inhibited",
                            node
                        );
                    }
                    match error {
                        MotionError::Abort => {
                            info!("STOPPED stage=1; drivers inhibited");
                            false
                        }
                        other => {
                            error!("FAIL dual cause={:?}; drivers inhibited", other);
                            halt();
                        }
                    }
                }
            },
        );
        for (node, address) in addresses.into_iter().enumerate() {
            let after = must("dual IFCNT", self.bus.read::<Ifcnt>(address, budget())).count();
            info!(
                "DUAL_IFCNT node={} before={} after={} confirmed={}",
                node, before[node], after, confirmed[node]
            );
            require(
                "dual write count",
                (after.wrapping_sub(before[node]) & 0xff) == confirmed[node],
            );
        }
        check_nodes(&mut self.bus, addresses, 2);
        // Keep confirmed write timestamps even for an interrupted pair.
        // On STOP the cleanup writes are counted separately, not replayed.
        for (index, pair) in stamps.into_iter().enumerate() {
            for node in order.nodes() {
                if let Some(stamp) = pair[node] {
                    info!(
                        "DUAL_WRITE index={} node={} rpm={} code={} start_us={} confirmed_us={}",
                        index,
                        node,
                        DUAL_RPM[index][node],
                        codes[index][node],
                        stamp.start_us,
                        stamp.confirmed_us
                    );
                }
            }
        }
        if completed {
            require("dual writes", confirmed == [DUAL_RPM.len() as u32; 2]);
            for (index, record) in records.into_iter().enumerate() {
                let record = must("dual record", record.ok_or(MotionError::SampleTiming));
                info!("DUAL_PAIR index={} start_us={} confirmed_us={} first_us={} duration_us={} samples={} min_gap={} max_gap={}",
                    index, record.start_us, record.confirmed_us, record.first_us,
                    record.duration_us, DUAL_SAMPLES, record.min_gap_us, record.max_gap_us);
                for (axis, (rms, peak)) in
                    record.rms.into_iter().zip(record.peak_to_peak).enumerate()
                {
                    info!(
                        "DUAL_VIB index={} axis={} rms_milli_lsb={} peak_to_peak={}",
                        index, axis, rms, peak
                    );
                }
                for (node, (ioin, tstep)) in observations[index].into_iter().enumerate() {
                    info!(
                        "DUAL_OBS index={} node={} IOIN={:08x} TSTEP={:08x}",
                        index, node, ioin, tstep
                    );
                }
            }
            info!(
                "DUAL_DONE pairs={} final_code=0/0 end_us={}; drivers inhibited",
                DUAL_RPM.len(),
                end_us
            );
        }
        completed
    }

    fn sweep(&mut self) -> bool {
        if !self.baseline(0) {
            return false;
        }
        for index in 0..20 {
            let trial = must(
                "trial",
                vibration_plan::trial(index).ok_or(MotionError::Clock),
            );
            info!("REPEAT stage={} repeat={}", index + 1, trial.repeat);
            if !self.measure(
                index + 1,
                trial.node,
                trial.microsteps,
                vibration_plan::RPM_MILLI,
                Measurement::Legacy,
            ) {
                return false;
            }
        }
        self.baseline(21)
    }

    fn compare(&mut self, node: usize, order: CompareOrder) -> bool {
        info!(
            "COMPARE_BEGIN node={} order={:?} trials={}",
            node, order, COMPARE_COUNT
        );
        if !self.baseline(0) {
            return false;
        }
        for index in 0..COMPARE_COUNT {
            let trial = must(
                "compare trial",
                vibration_plan::compare_trial(index, order).ok_or(MotionError::Clock),
            );
            if !self.measure(
                index + 1,
                node,
                16,
                trial.milli_rpm,
                Measurement::Point(trial.point),
            ) {
                return false;
            }
        }
        self.baseline(COMPARE_COUNT + 1)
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
    iobewi_log::install(console_print, module_path!());
    core::hint::black_box(&iobewi_console::STAMP);
    // Initialize BOTH UARTs before normal UART0 logging: shared FIFO memory.
    // Uart::new reconfigures UART0: keep this before normal esp-println output.
    let console = must(
        "console UART0",
        EspPort::new(p.UART0, 115_200, p.GPIO43, p.GPIO44),
    );
    let uart = must(
        "uart",
        EspPort::new(p.UART1, PROFILE.baud, p.GPIO9, p.GPIO8),
    );
    info!("TMC-18 EXPERIMENTAL: VACTUAL and STEP/DIR, explicit serial commands");
    let monitor = Input::new(p.GPIO17, InputConfig::default().with_pull(Pull::None));
    if PRODUCTION_MOTION {
        info!("PROD_MOTION baud=230400 mode=transcript; experimental");
    }
    let mut adapter = must(
        "adapter",
        if PRODUCTION_MOTION {
            EspUart::new_with_transcript(uart, monitor, BOUNDS)
        } else {
            EspUart::new(uart, monitor, BOUNDS)
        },
    );
    let boot_faults = must("RX initialization", adapter.initialize_rx(budget()));
    info!("BOOT_RX faults={:?}", boot_faults);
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
            if PRODUCTION_MOTION {
                Echo::Transcript
            } else {
                Echo::Present
            },
        ),
    );

    let i2c = must(
        "I2C",
        I2c::new(
            p.I2C0,
            I2cConfig::default()
                .with_frequency(Rate::from_khz(400))
                .with_software_timeout(SoftwareTimeout::Transaction(Duration::from_millis(5))),
        ),
    )
    .with_sda(p.GPIO1)
    .with_scl(p.GPIO2);
    let i2c = init_imu(i2c);
    must("initialize", bus.initialize(budget()));
    check_nodes(&mut bus, addresses, 0);
    for address in addresses {
        configure(
            &mut bus,
            address,
            must("profile", vibration_plan::prepare(16)),
        );
    }
    check_nodes(&mut bus, addresses, 0);
    let mut bench = Bench {
        pins,
        console,
        bus,
        i2c,
        addresses,
    };
    loop {
        bench.pins.inhibit();
        match must("command wait", wait_for_command(&mut bench.console)) {
            GatePoll::Ready(command) => {
                let completed = match command {
                    Command::Baseline => bench.baseline(0),
                    Command::Dual { order } => bench.dual(order),
                    Command::Dynamic { node } => bench.dynamic(node),
                    Command::Ramp { node } => {
                        bench.ramp(node, "RAMP", RAMP_RPM, vibration_plan::ramp_step)
                    }
                    Command::Reverse { node } => {
                        bench.ramp(node, "REVERSE", REVERSE_RPM, vibration_plan::reverse_step)
                    }
                    Command::Session { node, mode } => bench.session(node, mode),
                    Command::Sweep => bench.sweep(),
                    Command::Compare { node, order } => bench.compare(node, order),
                    Command::Listen {
                        node,
                        milli_rpm,
                        profile,
                    } => bench.measure(1, node, 16, milli_rpm, Measurement::Acoustic(profile)),
                    Command::RunPoint {
                        node,
                        microsteps,
                        milli_rpm,
                        point,
                    } => bench.measure(1, node, microsteps, milli_rpm, Measurement::Point(point)),
                    Command::Run {
                        node,
                        microsteps,
                        milli_rpm,
                    } => bench.measure(1, node, microsteps, milli_rpm, Measurement::Legacy),
                };
                bench.pins.inhibit();
                if completed {
                    info!("VIBRATION_FINISHED; drivers inhibited");
                } else {
                    info!("COMMAND_ABORTED; drivers inhibited");
                }
            }
            GatePoll::TrailingInput => {
                info!("COMMAND_REJECTED trailing input; drivers inhibited; new command required");
            }
            GatePoll::Pending => info!("ARM_TIMEOUT; drivers inhibited; new command required"),
        }
    }
}
