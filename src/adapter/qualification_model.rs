//! Fixed-size qualification statistics and one-shot selector (host-testable).
use crate::transport::Tick;

// A single valid IOIN read to the absent node, never an arbitrary byte stream.
pub(crate) const OVERFLOW_FRAME: [u8; 4] = [0x05, 0x02, 0x06, 0x34];
pub(crate) const OVERFLOW_BATCHES: usize = 34;

pub(crate) const BINS: usize = 128;

#[derive(Clone, Copy, Debug)]
pub struct Histogram {
    pub bins: [u32; BINS],
    pub total: u32,
    pub max: Tick,
    pub crossings: u32,
    pub invalid: u32,
}

impl Histogram {
    pub(crate) const fn new() -> Self {
        Self {
            bins: [0; BINS],
            total: 0,
            max: 0,
            crossings: 0,
            invalid: 0,
        }
    }

    pub(crate) fn observe(&mut self, start: Tick, finish: Tick, full: bool) {
        self.total += 1;
        if let Some(elapsed) = finish.checked_sub(start).and_then(|v| v.checked_add(1)) {
            self.max = self.max.max(elapsed);
            self.bins[elapsed.min((BINS - 1) as Tick) as usize] += 1;
            if elapsed >= 40 {
                self.crossings += 1;
            }
        } else {
            self.invalid += 1;
        }
        if !full {
            self.invalid += 1;
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum DelayGate {
    #[default]
    Disarmed,
    Armed,
    Fired,
}

impl DelayGate {
    pub(crate) fn arm(&mut self) -> bool {
        if matches!(self, Self::Disarmed) {
            *self = Self::Armed;
            true
        } else {
            false
        }
    }

    pub(crate) fn target(bytes: &[u8]) -> bool {
        matches!(bytes, [0x05, 0, 0xa2, 0, 0, 0, 0, _])
    }

    pub(crate) fn take(&mut self, bytes: &[u8]) -> bool {
        if matches!(self, Self::Armed) && Self::target(bytes) {
            *self = Self::Fired;
            true
        } else {
            false
        }
    }
}
