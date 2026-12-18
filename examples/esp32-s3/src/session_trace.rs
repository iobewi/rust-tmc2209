//! Fixed-capacity session capture. No allocation, no large stack buffer.
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::vibration_plan::{SAMPLE_COUNT, SESSION_RELEASE_SAMPLE, SESSION_SWITCH_SAMPLE};

pub const FRAME_BYTES: usize = 16;
pub const BLOCK_FRAMES: u32 = 4;
const WORDS: usize = FRAME_BYTES / 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TraceEvent {
    pub index: u32,
    pub before_us: u64,
    pub after_us: u64,
    pub enn_before: bool,
    pub enn_after: bool,
}

pub struct TraceBuffer {
    occupied: AtomicBool,
    words: [AtomicU32; SAMPLE_COUNT as usize * WORDS],
}

impl TraceBuffer {
    pub const fn new() -> Self {
        Self {
            occupied: AtomicBool::new(false),
            words: [const { AtomicU32::new(0) }; SAMPLE_COUNT as usize * WORDS],
        }
    }

    pub fn begin(&self, origin_us: u64) -> Option<Trace<'_>> {
        self.occupied
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()?;
        Some(Trace {
            buffer: self,
            origin_us,
            count: 0,
            last_us: None,
            events: [None; 2],
        })
    }
}

/// One exclusive logical recorder. The atomic words are only accessed
/// through this lease; no per-sample interrupt masking or large stack copy.
pub struct Trace<'a> {
    buffer: &'a TraceBuffer,
    origin_us: u64,
    count: u32,
    last_us: Option<u64>,
    events: [Option<TraceEvent>; 2],
}

impl Drop for Trace<'_> {
    fn drop(&mut self) {
        self.buffer.occupied.store(false, Ordering::Release);
    }
}

impl Trace<'_> {
    pub fn origin_us(&self) -> u64 {
        self.origin_us
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn events(&self) -> [Option<TraceEvent>; 2] {
        self.events
    }

    pub fn record_event(&mut self, event: TraceEvent) -> bool {
        let slot = match event.index {
            SESSION_RELEASE_SAMPLE => 0,
            SESSION_SWITCH_SAMPLE => 1,
            _ => return false,
        };
        if event.index != self.count
            || self.events[slot].is_some()
            || self.last_us.is_none_or(|last| event.before_us < last)
            || event.after_us < event.before_us
            || event
                .after_us
                .checked_sub(self.origin_us)
                .is_none_or(|t| t > u64::from(u32::MAX))
        {
            return false;
        }
        self.events[slot] = Some(event);
        true
    }

    pub fn push(&mut self, stamp_us: u64, values: [i16; 6]) -> bool {
        let Some(delta) = stamp_us
            .checked_sub(self.origin_us)
            .and_then(|d| u32::try_from(d).ok())
        else {
            return false;
        };
        if self.count >= SAMPLE_COUNT || self.last_us.is_some_and(|last| stamp_us <= last) {
            return false;
        }
        let event = match self.count {
            SESSION_RELEASE_SAMPLE => Some(self.events[0]),
            SESSION_SWITCH_SAMPLE => Some(self.events[1]),
            _ => None,
        };
        if event.is_some_and(|e| e.is_none_or(|e| stamp_us < e.after_us)) {
            return false;
        }
        let mut frame = [0; FRAME_BYTES];
        frame[..4].copy_from_slice(&delta.to_le_bytes());
        for (pair, value) in frame[4..].as_chunks_mut::<2>().0.iter_mut().zip(values) {
            pair.copy_from_slice(&value.to_le_bytes());
        }
        let base = self.count as usize * WORDS;
        for (offset, chunk) in frame.as_chunks::<4>().0.iter().enumerate() {
            self.buffer.words[base + offset].store(u32::from_le_bytes(*chunk), Ordering::Relaxed);
        }
        self.count += 1;
        self.last_us = Some(stamp_us);
        true
    }

    pub fn complete(&self) -> bool {
        self.count == SAMPLE_COUNT && self.events.iter().all(Option::is_some)
    }

    pub fn frame(&self, index: u32) -> Option<[u8; FRAME_BYTES]> {
        if index >= self.count {
            return None;
        }
        let base = index as usize * WORDS;
        let mut frame = [0; FRAME_BYTES];
        for (offset, chunk) in frame.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            chunk.copy_from_slice(
                &self.buffer.words[base + offset]
                    .load(Ordering::Relaxed)
                    .to_le_bytes(),
            );
        }
        Some(frame)
    }
}

/// Streaming CRC-32/ISO-HDLC: initial !0, final bitwise complement.
/// Operates on the canonical little-endian frame bytes, not hex text.
pub fn crc32_update(mut state: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        state ^= u32::from(byte);
        for _ in 0..8 {
            state = (state >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(state & 1));
        }
    }
    state
}
