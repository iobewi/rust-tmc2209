//! CRC-8 for the TMC2209 UART protocol (datasheet section 4.2).

/// Compute CRC with polynomial 0x07, initial value zero, processing
/// each input byte least-significant bit first. Exclude the CRC byte.
pub fn crc8(bytes: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &byte in bytes {
        for bit in 0..8 {
            let feedback = (crc >> 7) ^ ((byte >> bit) & 1);
            crc <<= 1;
            if feedback != 0 {
                crc ^= 0x07;
            }
        }
    }
    crc
}
