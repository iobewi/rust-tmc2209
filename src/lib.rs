//! Hardware-agnostic TMC2209 protocol primitives.
//!
//! No device transactions are implemented yet.

#![no_std]
#![forbid(unsafe_code)]

pub mod address;
pub mod crc;
pub mod datagram;
pub mod decoder;

pub mod transport;
