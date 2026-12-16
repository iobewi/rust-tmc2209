//! Bounded incremental read-response parser.
//!
//! Syntax and CRC validation do not establish freshness or slave identity.
//! The caller owns echo removal, deadlines and transaction recovery.

use crate::{crc::crc8, datagram::RegisterAddress};

/// A syntactically valid reply to the expected register.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reply {
    pub register: RegisterAddress,
    pub value: u32,
}

/// A rejected byte or complete candidate frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeError {
    Sync(u8),
    MasterAddress(u8),
    Register(u8),
    Crc { expected: u8, received: u8 },
}

/// Exactly one event for each supplied byte.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    Pending,
    Rejected(DecodeError),
    Reply(Reply),
}

/// Incremental parser for one expected register, using eight bytes of storage.
pub struct Decoder {
    expected: RegisterAddress,
    buffer: [u8; 8],
    len: usize,
}

impl Decoder {
    pub const fn new(expected: RegisterAddress) -> Self {
        Self {
            expected,
            buffer: [0; 8],
            len: 0,
        }
    }

    /// Number of bytes held in the current incomplete candidate.
    pub const fn pending_len(&self) -> usize {
        self.len
    }

    /// Discard incomplete input. The transport must establish quiescence
    /// independently before starting another transaction.
    pub fn reset(&mut self) {
        self.len = 0;
    }

    /// Consume exactly one byte; callers must inspect every event.
    /// On rejection, retain the earliest possible overlapping sync suffix.
    /// A later syntactic success does not erase any earlier error.
    pub fn push(&mut self, byte: u8) -> Event {
        if self.len == 0 && byte != 0x05 {
            return Event::Rejected(DecodeError::Sync(byte));
        }
        self.buffer[self.len] = byte;
        self.len += 1;
        if self.len < 8 {
            return Event::Pending;
        }

        let event = self.validate();
        if matches!(event, Event::Reply(_)) {
            self.len = 0;
        } else if let Some(offset) = self.buffer[1..].iter().position(|&b| b == 0x05) {
            let start = offset + 1;
            self.buffer.copy_within(start..8, 0);
            self.len = 8 - start;
        } else {
            self.len = 0;
        }
        event
    }

    fn validate(&self) -> Event {
        let b = &self.buffer;
        if b[1] != 0xff {
            return Event::Rejected(DecodeError::MasterAddress(b[1]));
        }
        if b[2] != self.expected.get() {
            return Event::Rejected(DecodeError::Register(b[2]));
        }
        let expected = crc8(&b[..7]);
        if b[7] != expected {
            return Event::Rejected(DecodeError::Crc {
                expected,
                received: b[7],
            });
        }
        Event::Reply(Reply {
            register: self.expected,
            value: u32::from_be_bytes([b[3], b[4], b[5], b[6]]),
        })
    }
}
