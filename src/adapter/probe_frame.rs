//! Fixed historical probe frames; no arbitrary diagnostic write API.

/// Diagnostic only. Loopback patterns require both TMC nodes disconnected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeFrame {
    Ioin0,
    Ioin1,
    Loopback4,
    Loopback8,
}

impl ProbeFrame {
    pub const fn bytes(self) -> &'static [u8] {
        match self {
            Self::Ioin0 => &[0x05, 0x00, 0x06, 0x6f],
            Self::Ioin1 => &[0x05, 0x01, 0x06, 0xd9],
            Self::Loopback4 => &[0x55, 0xaa, 0x00, 0xff],
            Self::Loopback8 => &[0x55, 0xaa, 0x00, 0xff, 0x81, 0x7e, 0x35, 0xca],
        }
    }
}
