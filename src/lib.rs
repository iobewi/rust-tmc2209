//! Hardware-agnostic TMC2209 protocol primitives.
//!
//! Initialization-only bus; ordinary device transactions remain unavailable.

#![no_std]
#![forbid(unsafe_code)]

pub mod address;
pub mod bus;
pub mod crc;
pub mod datagram;
pub mod decoder;
pub mod registers;

pub mod transport;
