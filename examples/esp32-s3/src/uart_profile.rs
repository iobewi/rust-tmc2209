//! Example-only timing hypotheses; not qualified physical bounds.
use rust_tmc2209::transport::Timing;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Profile {
    pub baud: u32,
    pub timing: Timing,
    pub master_bit_min: u64,
    pub slave_bit_min: u64,
    pub rx_visibility_min: u64,
    pub tx_guard: u64,
    pub snapshot: u64,
    pub gpio_guard: u64,
}

pub const BASELINE: Profile = Profile {
    baud: 19_200,
    timing: Timing {
        bit: 60,
        gaps: 2_000,
        margin: 500,
        delivery: 40,
    },
    master_bit_min: 50,
    slave_bit_min: 45,
    rx_visibility_min: 0,
    tx_guard: 5,
    snapshot: 50,
    gpio_guard: 10,
};

// Candidate assumptions, NOT wire measurements. Keep the existing absolute
// gap, margin, delivery, TxDone and GPIO guards; enforce a shorter snapshot
// in the adapter. Read reset turnaround remains eight slave bits.
pub const FAST: Profile = Profile {
    baud: 57_600,
    timing: Timing {
        bit: 20,
        gaps: 2_000,
        margin: 500,
        delivery: 40,
    },
    master_bit_min: 17,
    slave_bit_min: 15,
    rx_visibility_min: 0,
    tx_guard: 5,
    snapshot: 20,
    gpio_guard: 10,
};

// TMC-19B-R1 uses full transcript collection, not FIFO visibility.
// Fixed timing guards stay unchanged.
pub const TURBO: Profile = Profile {
    baud: 115_200,
    timing: Timing {
        bit: 10,
        gaps: 2_000,
        margin: 500,
        delivery: 40,
    },
    master_bit_min: 8,
    slave_bit_min: 7,
    rx_visibility_min: 0,
    tx_guard: 5,
    snapshot: 20,
    gpio_guard: 10,
};

// TMC-19C: conservative integer-microsecond hypotheses, not wire
// measurements. Only the bit-time terms change; transcript mode does
// not use the minimum-bit or snapshot fields for echo classification.
pub const RATE_230400: Profile = Profile {
    baud: 230_400,
    timing: Timing {
        bit: 5,
        ..TURBO.timing
    },
    master_bit_min: 4,
    slave_bit_min: 3,
    ..TURBO
};

pub const RATE_460800: Profile = Profile {
    baud: 460_800,
    timing: Timing {
        bit: 3,
        ..TURBO.timing
    },
    master_bit_min: 2,
    slave_bit_min: 1,
    ..TURBO
};

// Extra assumptions for feasibility arithmetic only: master bit <=17.5 us,
// combined submission, TxDone observation, scheduling and rounding <=12 us.
// They have NOT been established physically. Adapter still rejects actual
// late or overlong snapshots. Never use this model as a wire measurement.
pub const FAST_MASTER_BIT_MAX_NS: u64 = 17_500;
pub const FAST_OVERHEAD_US: u64 = 12;

/// Positive modelled slack before earliest readable reply.
/// Checked arithmetic and strict cutoff; zero is unavailable.
pub fn read_echo_headroom_us(
    profile: Profile,
    master_max_ns: u64,
    overhead_us: u64,
) -> Option<u64> {
    if master_max_ns == 0 {
        return None;
    }
    let bits = 40_u64;
    let earliest = bits
        .checked_mul(profile.master_bit_min)?
        .checked_add(profile.slave_bit_min.checked_mul(8)?)?
        .checked_add(profile.rx_visibility_min)?;
    let latest = bits
        .checked_mul(master_max_ns)?
        .div_ceil(1000)
        .checked_add(overhead_us)?
        .checked_add(profile.tx_guard)?
        .checked_add(profile.timing.delivery)?
        .checked_add(profile.snapshot)?;
    earliest.checked_sub(latest).filter(|slack| *slack > 0)
}
