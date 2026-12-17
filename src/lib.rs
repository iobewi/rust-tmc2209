//! Hardware-agnostic TMC2209 protocol primitives.
//!
//! Verified initialization and typed register transactions.

#![no_std]
#![forbid(unsafe_code)]

#[cfg(feature = "esp32s3")]
pub mod adapter;
pub mod address;
pub mod bus;
pub mod config;
pub mod crc;
pub mod datagram;
pub mod decoder;
pub mod diagnostics;
pub mod driver;
pub mod helpers;
pub mod registers;

pub mod transport;
