#!/usr/bin/env python3
"""Independent derivation of fixed tests/tmc24_datasheet.rs vectors.
TMC2209 Rev 1.09 section 4.2 (CRC-8-ATM) and chapter 9 (external Rsense).
No import of the driver, no shared constants/code at Rust test runtime.
"""
from decimal import Decimal as D, ROUND_CEILING, getcontext

getcontext().prec = 60
frames = [
    [5, 0, 0], [5, 3, 6], [5, 1, 0x90, 0, 1, 0x1f, 0x10],
    [5, 255, 6, 0x21, 0, 0, 0x0c], [5, 0, 0xa2, 0, 0, 0, 0],
]
for frame in frames:
    # Polynomial long division with zero padding, LSB-first byte input.
    stream = ''.join(f'{byte:08b}'[::-1] for byte in frame) + '0' * 8
    remainder = int(stream, 2)
    while remainder.bit_length() > 8:
        remainder ^= 0x107 << (remainder.bit_length() - 9)
    print(bytes(frame).hex(), f'{remainder:02x}')

for resistance, sense, vref, code in [
    ('0.11', '0.325', '2.5', 0), ('0.12', '0.180', '2.5', 7),
    ('0.15', '0.325', '1.25', 15), ('0.22', '0.180', '2.0', 31),
]:
    peak = D(code + 1) / 32 * D(sense) / (D(resistance) + D('0.02')) * D(vref) / D('2.5') * 1_000_000
    rms = peak / D(2).sqrt()
    print(resistance, sense, vref, code, int(peak), int(rms), int(rms.to_integral_value(rounding=ROUND_CEILING)))
