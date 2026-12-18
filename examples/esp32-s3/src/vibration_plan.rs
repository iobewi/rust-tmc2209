//! Host-testable TMC-15/16/17/18 comparison plans and integer vibration statistics.
use rust_tmc2209::{
    config::{ChopperMode, ConfigError, MotionMode, MotorConfig, PreparedConfig},
    helpers::{
        current::{Reference, Vsense},
        velocity::{self, VelocitySetting},
        ConversionError,
    },
    registers::{Chopconf, Pwmconf},
};

pub const RESOLUTIONS: [u16; 5] = [16, 32, 64, 128, 256];
pub const SAMPLE_COUNT: u32 = 1024;
pub const RPM_MILLI: i64 = 30_000;
pub const MAX_SAMPLE_COUNT: u32 = 6_000;
pub const COMPARE_COUNT: usize = 24;

// Fixed positive-speed plateaus, including a stationary hold and restart.
// Deliberate discrete updates, not a continuous acceleration ramp.
pub const DYNAMIC_RPM: [i64; 12] = [0, 5, 10, 20, 30, 20, 10, 5, 0, 5, 10, 0];
pub const DYNAMIC_WRITE_BUDGET_US: u64 = 200_000;

// 31 bounded commands; no reverse, no catch-up writes.
pub const RAMP_RPM: [i64; 31] = [
    0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30, 28, 26, 24, 22, 20, 18, 16, 14, 12,
    10, 8, 6, 4, 2, 0,
];
// Both signs are exercised with an explicit stationary hold between them.
pub const REVERSE_RPM: [i64; 21] = [
    0, 2, 4, 6, 8, 10, 8, 6, 4, 2, 0, -2, -4, -6, -8, -10, -8, -6, -4, -2, 0,
];
pub const RAMP_PERIOD_US: u64 = 200_000;
pub const RAMP_HOLD_US: u64 = 2_000_000;
pub const RAMP_JITTER_US: u64 = 1_000;

pub fn ramp_start_ok(target: u64, now: u64) -> bool {
    now.checked_sub(target)
        .is_some_and(|late| late <= RAMP_JITTER_US)
}

pub fn ramp_step(index: usize) -> Option<(u64, u32)> {
    RAMP_RPM.get(index)?;
    // Long holds allow more IMU samples and live diagnostic reads.
    if index == 15 || index == RAMP_RPM.len() - 1 {
        Some((RAMP_HOLD_US, 512))
    } else {
        Some((RAMP_PERIOD_US, 24))
    }
}

pub fn reverse_step(index: usize) -> Option<(u64, u32)> {
    REVERSE_RPM.get(index)?;
    if matches!(index, 5 | 10 | 15 | 20) {
        Some((RAMP_HOLD_US, 512))
    } else {
        Some((RAMP_PERIOD_US, 24))
    }
}

// Fixed differential commands, with a full zero plateau before sign changes.
pub const DUAL_RPM: [[i64; 2]; 9] = [
    [0, 0],
    [10, 10],
    [10, 5],
    [5, 10],
    [0, 0],
    [10, -10],
    [0, 0],
    [-10, 10],
    [0, 0],
];
pub const DUAL_SAMPLES: u32 = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DualOrder {
    LeftFirst,
    RightFirst,
}

impl DualOrder {
    pub const fn nodes(self) -> [usize; 2] {
        match self {
            Self::LeftFirst => [0, 1],
            Self::RightFirst => [1, 0],
        }
    }
}

pub fn prepare_dynamic() -> Result<PreparedConfig, ConfigError> {
    prepare_point(
        16,
        OperatingPoint {
            regulation: Regulation::Stealth,
            current: RunCurrent::Ma300,
        },
    )
}

// Non-integral electrical cycle: the rotor stops at an arbitrary microstep.
pub const SESSION_PULSES: u32 = 803;
pub const SESSION_HIGH_US: u32 = 5;
// Keep 512 sample intervals between interventions, with 256 samples
// before release and 256 from re-enable onward.
pub const SESSION_RELEASE_SAMPLE: u32 = SAMPLE_COUNT / 4;
pub const SESSION_SWITCH_SAMPLE: u32 = 3 * SAMPLE_COUNT / 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionMode {
    Hold,
    Release,
}

pub fn session_period_us(index: u32) -> u32 {
    if index >= SESSION_PULSES {
        return 3_750;
    }
    let distance = index.min(SESSION_PULSES - 1 - index).min(128);
    3_750 - 1_875 * distance / 128
}

pub fn prepare_session() -> Result<PreparedConfig, ConfigError> {
    prepare_with_chopconf(
        16,
        OperatingPoint {
            regulation: Regulation::Stealth,
            current: RunCurrent::Ma300,
        },
        AcousticProfile::Reference.chopconf(),
        MotionMode::StepDir {
            double_edge: false,
            filter: true,
        },
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Trial {
    pub node: usize,
    pub microsteps: u16,
    pub repeat: usize,
}

// Forward and reverse resolution ordering; alternate the motor order.
pub fn trial(index: usize) -> Option<Trial> {
    if index >= 20 {
        return None;
    }
    let repeat = index / 10;
    let pair = (index % 10) / 2;
    let resolution = if repeat == 0 { pair } else { 4 - pair };
    Some(Trial {
        node: (index + repeat) % 2,
        microsteps: RESOLUTIONS[resolution],
        repeat,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Regulation {
    Stealth,
    Spread,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunCurrent {
    Ma200,
    Ma300,
    Ma400,
}

impl RunCurrent {
    pub const fn milliamps(self) -> u32 {
        match self {
            Self::Ma200 => 200,
            Self::Ma300 => 300,
            Self::Ma400 => 400,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperatingPoint {
    pub regulation: Regulation,
    pub current: RunCurrent,
}

pub const DEFAULT_POINT: OperatingPoint = OperatingPoint {
    regulation: Regulation::Stealth,
    current: RunCurrent::Ma400,
};

pub const ACOUSTIC_POINT: OperatingPoint = OperatingPoint {
    regulation: Regulation::Spread,
    current: RunCurrent::Ma300,
};

/// Raw field codes, one field changed from the TMC-16 reference per profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcousticProfile {
    Reference,
    Toff2,
    Toff4,
    Hstrt3,
    Hstrt7,
    Hend2,
}

impl AcousticProfile {
    const fn chopconf(self) -> u32 {
        match self {
            Self::Reference => 0x10010053,
            Self::Toff2 => 0x10010052,
            Self::Toff4 => 0x10010054,
            Self::Hstrt3 => 0x10010033,
            Self::Hstrt7 => 0x10010073,
            Self::Hend2 => 0x10010153,
        }
    }
}

/// Phase C extends only the reference acoustic trial, not RUN or COMPARE.
pub fn acoustic_sample_count(milli_rpm: i64, profile: AcousticProfile) -> Option<u32> {
    match milli_rpm {
        10_000 | 30_000 => compare_sample_count(milli_rpm),
        40_000 | 50_000 | 60_000 if profile == AcousticProfile::Reference => Some(SAMPLE_COUNT),
        _ => None,
    }
}

pub fn prepare_acoustic(profile: AcousticProfile) -> Result<PreparedConfig, ConfigError> {
    prepare_with_chopconf(
        16,
        ACOUSTIC_POINT,
        profile.chopconf(),
        MotionMode::InternalVelocity,
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompareOrder {
    Forward,
    Reverse,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CompareTrial {
    pub milli_rpm: i64,
    pub point: OperatingPoint,
}

/// One full factorial pass for one motor, at 1/16 with interpolation.
/// Reverse reverses the complete order, not the physical direction.
pub fn compare_trial(index: usize, order: CompareOrder) -> Option<CompareTrial> {
    if index >= COMPARE_COUNT {
        return None;
    }
    let index = match order {
        CompareOrder::Forward => index,
        CompareOrder::Reverse => COMPARE_COUNT - 1 - index,
    };
    let speeds = [5_000, 10_000, 20_000, 30_000];
    let currents = [RunCurrent::Ma200, RunCurrent::Ma300, RunCurrent::Ma400];
    let modes = [Regulation::Stealth, Regulation::Spread];
    Some(CompareTrial {
        milli_rpm: speeds[index / 6],
        point: OperatingPoint {
            current: currents[(index / 2) % 3],
            regulation: modes[index % 2],
        },
    })
}

/// At least the historic 1024 pairs; otherwise 1.2 nominal revolutions
/// at 416 Hz. Actual mechanical rotation and sensor clock are unmeasured.
pub fn compare_sample_count(milli_rpm: i64) -> Option<u32> {
    let magnitude = milli_rpm.unsigned_abs();
    if !(5_000..=30_000).contains(&magnitude) {
        return None;
    }
    let count = (416_u64 * 72_000).div_ceil(magnitude) + 1;
    let count = u32::try_from(count).ok()?.max(SAMPLE_COUNT);
    (count <= MAX_SAMPLE_COUNT).then_some(count)
}

pub fn prepare(microsteps: u16) -> Result<PreparedConfig, ConfigError> {
    prepare_point(microsteps, DEFAULT_POINT)
}

pub fn prepare_point(
    microsteps: u16,
    point: OperatingPoint,
) -> Result<PreparedConfig, ConfigError> {
    prepare_with_chopconf(
        microsteps,
        point,
        AcousticProfile::Reference.chopconf(),
        MotionMode::InternalVelocity,
    )
}

fn prepare_with_chopconf(
    microsteps: u16,
    point: OperatingPoint,
    chopconf: u32,
    motion: MotionMode,
) -> Result<PreparedConfig, ConfigError> {
    let requested = point.current.milliamps() * 1_000;
    MotorConfig {
        sense_microohms: 110_000,
        vsense: Vsense::Low,
        reference: Reference::Internal,
        clock_hz: 12_000_000,
        run_rms_microamps: requested,
        hold_rms_microamps: requested / 2,
        microsteps,
        interpolate: true,
        reverse: false,
        chopper: match point.regulation {
            Regulation::Stealth => ChopperMode::StealthChop {
                upper_step_millihz: None,
            },
            Regulation::Spread => ChopperMode::SpreadCycle,
        },
        motion,
        powerdown_min_microseconds: 50_000,
        hold_delay_min_microseconds: 25_000,
        chopconf: Chopconf::from_write(chopconf)?,
        pwmconf: Pwmconf::from_write(0xc10d0024)?,
        stall: None,
    }
    .prepare()
}

pub fn velocity(microsteps: u16, milli_rpm: i64) -> Result<VelocitySetting, ConversionError> {
    velocity::from_milli_rpm(milli_rpm, 12_000_000, 200, microsteps)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AxisStats {
    pub sum: i64,
    pub sum_sq: u64,
    pub min: i16,
    pub max: i16,
}

impl AxisStats {
    const EMPTY: Self = Self {
        sum: 0,
        sum_sq: 0,
        min: i16::MAX,
        max: i16::MIN,
    };

    // Mean-removed population RMS, rounded down, in thousandths of raw LSB.
    pub fn rms_milli_lsb(self, count: u32) -> Option<u64> {
        if count == 0 || count > MAX_SAMPLE_COUNT {
            return None;
        }
        let n = u128::from(count);
        let variance = n
            .checked_mul(u128::from(self.sum_sq))?
            .checked_sub(u128::from(self.sum.unsigned_abs()).pow(2))?;
        let scaled = variance.checked_mul(1_000_000)? / (n * n);
        u64::try_from(scaled.isqrt()).ok()
    }
}

#[derive(Debug)]
pub struct Window {
    pub axes: [AxisStats; 6],
    pub count: u32,
    limit: u32,
}

impl Window {
    pub const fn new() -> Self {
        Self {
            axes: [AxisStats::EMPTY; 6],
            count: 0,
            limit: SAMPLE_COUNT,
        }
    }

    pub fn with_limit(limit: u32) -> Option<Self> {
        if !(SAMPLE_COUNT..=MAX_SAMPLE_COUNT).contains(&limit) {
            return None;
        }
        let mut window = Self::new();
        window.limit = limit;
        Some(window)
    }

    /// Reject clipping and excess samples without changing previous statistics.
    pub fn push(&mut self, values: [i16; 6]) -> bool {
        if self.count >= self.limit || values.iter().any(|v| v.unsigned_abs() >= 32_760) {
            return false;
        }
        for (axis, sample) in self.axes.iter_mut().zip(values) {
            let v = i64::from(sample);
            axis.sum += v;
            axis.sum_sq += v.unsigned_abs().pow(2);
            axis.min = axis.min.min(sample);
            axis.max = axis.max.max(sample);
        }
        self.count += 1;
        true
    }
}

/// Commands are deliberately limited to the experimental envelope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Baseline,
    Dual {
        order: DualOrder,
    },
    Ramp {
        node: usize,
    },
    Reverse {
        node: usize,
    },
    Dynamic {
        node: usize,
    },
    Session {
        node: usize,
        mode: SessionMode,
    },
    Sweep,
    Compare {
        node: usize,
        order: CompareOrder,
    },
    Listen {
        node: usize,
        milli_rpm: i64,
        profile: AcousticProfile,
    },
    RunPoint {
        node: usize,
        microsteps: u16,
        milli_rpm: i64,
        point: OperatingPoint,
    },
    Run {
        node: usize,
        microsteps: u16,
        milli_rpm: i64,
    },
}

pub fn parse_command(line: &[u8], challenge: u32) -> Option<Command> {
    let line = core::str::from_utf8(line).ok()?;
    let mut fields = line.split_ascii_whitespace();
    let action = fields.next()?;
    let nonce = fields.next()?;
    if nonce.len() != 8
        || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
        || u32::from_str_radix(nonce, 16).ok()? != challenge
    {
        return None;
    }
    let command = match action {
        "BASE" => Command::Baseline,
        "SWEEP" => Command::Sweep,
        "DUAL" => Command::Dual {
            order: match fields.next()? {
                "lr" => DualOrder::LeftFirst,
                "rl" => DualOrder::RightFirst,
                _ => return None,
            },
        },
        "RAMP" | "REVERSE" => {
            let node = match fields.next()? {
                "0" => 0,
                "1" => 1,
                _ => return None,
            };
            if action == "RAMP" {
                Command::Ramp { node }
            } else {
                Command::Reverse { node }
            }
        }
        "DYNAMIC" => {
            let node = match fields.next()? {
                "0" => 0,
                "1" => 1,
                _ => return None,
            };
            Command::Dynamic { node }
        }
        "SESSION" => {
            let node = match fields.next()? {
                "0" => 0,
                "1" => 1,
                _ => return None,
            };
            let mode = match fields.next()? {
                "hold" => SessionMode::Hold,
                "release" => SessionMode::Release,
                _ => return None,
            };
            Command::Session { node, mode }
        }
        "COMPARE" => {
            let node = fields.next()?.parse::<usize>().ok()?;
            if node > 1 {
                return None;
            }
            let order = match fields.next()? {
                "fwd" => CompareOrder::Forward,
                "rev" => CompareOrder::Reverse,
                _ => return None,
            };
            Command::Compare { node, order }
        }
        "LISTEN" => {
            let node = match fields.next()? {
                "0" => 0,
                "1" => 1,
                _ => return None,
            };
            let milli_rpm = match fields.next()? {
                "10" => 10_000,
                "30" => 30_000,
                "40" => 40_000,
                "50" => 50_000,
                "60" => 60_000,
                _ => return None,
            };
            let profile = match fields.next()? {
                "ref" => AcousticProfile::Reference,
                "toff2" => AcousticProfile::Toff2,
                "toff4" => AcousticProfile::Toff4,
                "hstrt3" => AcousticProfile::Hstrt3,
                "hstrt7" => AcousticProfile::Hstrt7,
                "hend2" => AcousticProfile::Hend2,
                _ => return None,
            };
            if milli_rpm > 30_000 && node != 0 {
                return None;
            }
            acoustic_sample_count(milli_rpm, profile)?;
            Command::Listen {
                node,
                milli_rpm,
                profile,
            }
        }
        "RUN" => {
            let node = fields.next()?.parse::<usize>().ok()?;
            let microsteps = fields.next()?.parse::<u16>().ok()?;
            let rpm = fields.next()?.parse::<i64>().ok()?;
            if node > 1
                || !RESOLUTIONS.contains(&microsteps)
                || !(5..=30).contains(&rpm.unsigned_abs())
            {
                return None;
            }
            match fields.next() {
                None => Command::Run {
                    node,
                    microsteps,
                    milli_rpm: rpm * 1000,
                },
                Some(mode) => {
                    let regulation = match mode {
                        "stealth" => Regulation::Stealth,
                        "spread" => Regulation::Spread,
                        _ => return None,
                    };
                    let current = match fields.next()? {
                        "200" => RunCurrent::Ma200,
                        "300" => RunCurrent::Ma300,
                        "400" => RunCurrent::Ma400,
                        _ => return None,
                    };
                    Command::RunPoint {
                        node,
                        microsteps,
                        milli_rpm: rpm * 1000,
                        point: OperatingPoint {
                            regulation,
                            current,
                        },
                    }
                }
            }
        }
        _ => return None,
    };
    if fields.next().is_some() {
        return None;
    }
    Some(command)
}

/// Outcome of a bounded poll of the console's RX queue.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GatePoll {
    Pending,
    Ready(Command),
    TrailingInput,
}

// One bounded line, one command, no automatic replay.
pub struct CommandGate {
    challenge: u32,
    buffer: [u8; 64],
    len: usize,
    overflow: bool,
    consumed: bool,
}

impl CommandGate {
    pub const fn new(challenge: u32) -> Self {
        Self {
            challenge,
            buffer: [0; 64],
            len: 0,
            overflow: false,
            consumed: false,
        }
    }

    /// Poll at most 32 bytes, plus one final queue check after a valid line.
    /// A trailing byte cancels the command; the consumed gate must be replaced
    /// with a fresh challenge. Real RX errors propagate unchanged.
    pub fn poll<E>(
        &mut self,
        mut read: impl FnMut() -> Result<Option<u8>, E>,
    ) -> Result<GatePoll, E> {
        for _ in 0..32 {
            let Some(byte) = read()? else {
                return Ok(GatePoll::Pending);
            };
            if let Some(command) = self.push(byte) {
                return Ok(if read()?.is_some() {
                    GatePoll::TrailingInput
                } else {
                    GatePoll::Ready(command)
                });
            }
        }
        Ok(GatePoll::Pending)
    }

    pub fn push(&mut self, byte: u8) -> Option<Command> {
        if self.consumed {
            return None;
        }
        if byte == b'\n' {
            let result = if self.overflow {
                None
            } else {
                parse_command(&self.buffer[..self.len], self.challenge)
            };
            self.consumed = result.is_some();
            self.len = 0;
            self.overflow = false;
            return result;
        }
        if let Some(slot) = self.buffer.get_mut(self.len) {
            *slot = byte;
            self.len += 1;
        } else {
            self.overflow = true;
        }
        None
    }
}
