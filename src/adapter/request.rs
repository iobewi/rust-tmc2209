//! Request classification from the outbound datagram, never from RX bytes.
use crate::{
    crc::crc8,
    transport::{Tick, Timing},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Request {
    Read,
    Write,
}

impl Request {
    pub(super) fn parse(frame: &[u8]) -> Option<Self> {
        let kind = match frame {
            [0x05, 0..=3, 0..=0x7f, _] => Self::Read,
            [0x05, 0..=3, 0x80..=0xff, _, _, _, _, _] => Self::Write,
            _ => return None,
        };
        let (checksum, payload) = frame.split_last()?;
        (*checksum == crc8(payload)).then_some(kind)
    }

    /// Reads must preserve the earliest reply even after a slave reset.
    /// Intact writes elicit no reply in the exclusive-master envelope.
    /// For writes the existing wire window is only a finite local capture
    /// deadline, not a reply prediction or a relaxation of the bus guard.
    pub(super) fn cutoff(
        self,
        start: Tick,
        timing: Timing,
        master_bit_min: Tick,
        slave_bit_min: Tick,
    ) -> Option<Tick> {
        let window = match self {
            Self::Read => master_bit_min
                .checked_mul(40)?
                .checked_add(slave_bit_min.checked_mul(8)?)?,
            Self::Write => timing.wire_window()?,
        };
        start.checked_add(window)
    }
}
