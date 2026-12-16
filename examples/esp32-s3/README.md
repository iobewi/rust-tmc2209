# ESP32-S3 UART/GPIO probe (TMC-12A)

Experimental measurement firmware, not the production adapter. No core
dependency or source change. No physical PASS is implied by compilation.

## Setup

Use an ESP32-S3 board with the selected GPIOs exposed and free. Verify the
board schematic before connecting. First test ONLY with the ESP disconnected
from TMC2209 modules: GPIO4 TX through 1 kohm to GPIO5 RX and GPIO6 monitor.
GPIO7 is an analyzer marker. GPIO8 ENN high and GPIO9 STEP low are reserved
for later motor-disabled tests; hold BOTH drivers disabled independently,
including during reset/boot. Never attach a motor for this probe.

After successful loopback, connect one powered BTT V1.3 at address 0 with
common ground, compatible 3.3 V VIO and appropriate supply. TX through
1 kohm; RX and monitor directly on PDN_UART. Set TMC_READ=true and rebuild.
No register write or motion command is generated in TMC mode. Do not send
the loopback patterns to a connected TMC. Check external ENN pull-ups and
STEP inhibition before connecting power. Second slave is not needed yet.

## Build and run

Install the Espressif Rust toolchain using espup, source its export script,
and install espflash. From this directory:

    cargo +esp build --release --locked
    espflash save-image --chip esp32s3 target/xtensa-esp32s3-none-elf/release/tmc2209-s3-probe probe.bin
    cargo +esp run --release --locked

The nested project deliberately isolates Xtensa and HAL dependencies from
the root crate. Record cargo +esp --version, rustc +esp --version --verbose,
resolved Cargo.lock and dependency tree before measurements. The manifest pins esp-hal 1.1.1, esp-println 0.17.0,
esp-bootloader-esp-idf 0.5.0 and esp-rom-sys 0.1.4. The resolved Cargo.lock is committed; use --locked for reproducible
resolution. SHA-256: 0ab87840f346a1aa97252b7fbcea3c8a47ca035426968ef5add67145904041a0.

## Capture

Record serial console and analyzer traces of TX, PDN_UART and GPIO7.
Marker high begins immediately before submission; falling marks observed
TxDone (or capture termination on failure). Later marker pulse brackets
GPIO idle observation. UART logging occurs after each timed capture, not
during it. Compare software observation timestamps with actual wire events;
they are not hardware capture timestamps.

Default 19200 baud, 4/8-byte loopback, read-only IOIN requests in TMC mode.
Repeat with INJECT_DELAY_US and baud changes recorded. Observe missing,
extra or corrupted bytes, framing/overflow, delayed polling and edge latch
retention. The monitor is rearmed before each frame and idle window.
Activity includes a set latch or disabled listening (the default GPIO
handler can disarm detection at the first event). An incomplete idle
window is explicitly reported. For idle test inject a compatible externally driven low pulse
through a safe interface (no push-pull contention), wholly within marker
interval; also test quiet high, stuck low and boundary pulses.
Do not infer continuous idle or echo separation from this probe alone.
Capture duration/poll exhaustion and missing TxDone are not success.
Reset to repeat. No automatic retry or motor activation.

## Remaining work

Build and flash have not yet been verified. This is a measurement tool,
not a Uart implementation. Cancellation, bounded delivery, independent
echo boundary, and continuous-idle guarantees remain TMC-12A obligations.
