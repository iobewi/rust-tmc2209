//! Fixed one-shot motion bench plan; no GPIO or transport dependencies.
use rust_tmc2209::{
    config::{ChopperMode, ConfigError, MotionMode, MotorConfig, PreparedConfig},
    helpers::current::{Reference, Vsense},
    registers::{Chopconf, Pwmconf},
};

pub const PULSES: u32 = 3_200;
pub const STEP_HIGH_US: u32 = 5;
pub const START_PERIOD_US: u32 = 2_500;
pub const CRUISE_PERIOD_US: u32 = 625;
pub const RAMP_PULSES: u32 = 400;
const DEBOUNCE_SAMPLES: u8 = 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Axis {
    Left,
    Right,
    Both,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Leg {
    pub axis: Axis,
    pub high_dir: bool,
}

pub const LEGS: [Leg; 6] = [
    Leg {
        axis: Axis::Left,
        high_dir: false,
    },
    Leg {
        axis: Axis::Left,
        high_dir: true,
    },
    Leg {
        axis: Axis::Right,
        high_dir: false,
    },
    Leg {
        axis: Axis::Right,
        high_dir: true,
    },
    Leg {
        axis: Axis::Both,
        high_dir: false,
    },
    Leg {
        axis: Axis::Both,
        high_dir: true,
    },
];

/// Symmetric period ramp (not constant angular acceleration).
/// Outside the fixed pulse range, return the slowest period.
pub fn period_us(index: u32) -> u32 {
    if index >= PULSES {
        return START_PERIOD_US;
    }
    let distance = index.min(PULSES - 1 - index).min(RAMP_PULSES);
    START_PERIOD_US - (START_PERIOD_US - CRUISE_PERIOD_US) * distance / RAMP_PULSES
}

// Require stable release, then a new stable press and stable release.
// A button held on reset cannot arm. Armed is a one-shot terminal state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GateState {
    InitialRelease,
    Press,
    FinalRelease,
    Armed,
}

pub struct ArmGate {
    state: GateState,
    stable: u8,
}

impl ArmGate {
    pub const fn new() -> Self {
        Self {
            state: GateState::InitialRelease,
            stable: 0,
        }
    }

    /// True exactly once, on the stable final release.
    pub fn sample(&mut self, pressed: bool) -> bool {
        let expected = match self.state {
            GateState::InitialRelease | GateState::FinalRelease => false,
            GateState::Press => true,
            GateState::Armed => return false,
        };
        if pressed != expected {
            self.stable = 0;
            return false;
        }
        self.stable += 1;
        if self.stable < DEBOUNCE_SAMPLES {
            return false;
        }
        self.stable = 0;
        self.state = match self.state {
            GateState::InitialRelease => GateState::Press,
            GateState::Press => GateState::FinalRelease,
            GateState::FinalRelease | GateState::Armed => GateState::Armed,
        };
        self.state == GateState::Armed
    }
}

/// 42SHDC3025-24B, 12 V motor bus, nominal 0.9 A phase rating.
/// Use the low VSENSE range for better resolution at this conservative
/// nominal current; this is not a measured motor-current guarantee.
pub fn prepare() -> Result<PreparedConfig, ConfigError> {
    MotorConfig {
        sense_microohms: 110_000,
        vsense: Vsense::Low,
        reference: Reference::Internal,
        clock_hz: 12_000_000,
        run_rms_microamps: 400_000,
        hold_rms_microamps: 200_000,
        microsteps: 16,
        interpolate: true,
        reverse: false,
        chopper: ChopperMode::StealthChop {
            upper_step_millihz: None,
        },
        motion: MotionMode::StepDir {
            double_edge: false,
            filter: true,
        },
        powerdown_min_microseconds: 50_000,
        hold_delay_min_microseconds: 25_000,
        chopconf: Chopconf::from_write(0x10010053)?,
        pwmconf: Pwmconf::from_write(0xc10d0024)?,
        stall: None,
    }
    .prepare()
}
