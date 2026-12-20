# rust-tmc2209

Independent, hardware-agnostic Rust driver for the Trinamic TMC2209 stepper motor driver.

**Status:** TMC-00–11 independently software-qualified. Experimental ESP32-S3 adapter: TMC-12B nominal dialogue PASS (20/20 starts); physical transport guarantees remain unqualified. TMC-13 inhibited configuration PASS (5/5 starts, 260 application writes); TMC-14 observed motor motion; TMC-15/16 experimental vibration and operating-point comparisons completed (not a production qualification). TMC-17 acoustic investigation concluded; [TMC-18](https://github.com/iobewi/rust-tmc2209/blob/main/qualification/TMC-18.md) qualified functional velocity control, ramps, reversal and dual-motor commands, with mechanical reservations. [TMC-19D-R1](https://github.com/iobewi/rust-tmc2209/blob/main/qualification/TMC-19.md#final-report-and-closure--tmc-19d-r1) passed functional qualification at 230400 baud (30 starts, 100000 primary endurance operations); this is the IOBEWI bench reference, not a physical production guarantee. Historical executable UART profiles remain unchanged.

## Design goals

- Stable Rust, no_std, no heap allocation, no unsafe code in this crate.
- Integer-only calculations with explicit units and checked bounds.
- One shared UART bus for up to four addressed devices.
- Bounded transactions, validated responses and verified writes.
- Complete documented register coverage; irreversible OTP operations isolated.
- No dependency on a specific MCU or breakout board.

See [architecture](docs/architecture.md), [references](docs/references.md) and [qualification plan](https://github.com/iobewi/rust-tmc2209/blob/main/qualification/README.md).

See [public API usage](docs/usage.md), [ESP integration](docs/esp-integration.md), and [TMC-13 qualification](https://github.com/iobewi/rust-tmc2209/blob/main/qualification/TMC-13.md), and [TMC-14 qualification](https://github.com/iobewi/rust-tmc2209/blob/main/qualification/TMC-14.md).

## Acoustic behavior on the experimental bench

**SpreadCycle may produce an audible high-pitched whine during motor operation.**
On our 12 V BTT TMC2209 V1.3 / 42SHDC3025-24B bench, the local operator heard
it in all seven tested SpreadCycle trials (5–30 rpm, 200–400 mA requested),
and in none of the five StealthChop2 trials. A subsequent LEFT reference-only
check at 300 mA still produced the whistle at 30, 40, 50 and 60 rpm.
Five single-field changes to
TOFF, HSTRT or HEND at 10 rpm / 300 mA did not yield an audible improvement.
No optional tuning profile is recommended. This is an observed acoustic
limitation of the tested mode and motor/driver combination, not evidence
of a software defect, nor a universal guarantee of silence in StealthChop2.
The exact sound source and frequency were not instrumentally established.
Use StealthChop2 when quiet low-speed operation is the priority, subject
to the application's own torque and vibration requirements. See
[TMC-17 results and limitations](https://github.com/iobewi/rust-tmc2209/blob/main/qualification/TMC-17.md#final-report-and-closure).

## Basic ESP32-S3 example

The [basic example](https://github.com/iobewi/rust-tmc2209/blob/main/examples/esp32-s3/README.md#basic-usage-default-executable)
is the default `cargo run` executable of the ESP32-S3 example package. It demonstrates
initialization, configuration and a one-shot velocity command at 230400 baud.
Build only this example with `cargo +esp build --release --locked --bin basic`
from `examples/esp32-s3`. Always select the historical probe explicitly
with `--bin tmc2209-s3-probe`. The generic crate and historical qualification
executables are unchanged.

## Development

See [reproducible builds and local packaging](docs/reproducible-builds.md).
Historical reports and the complete ESP32-S3 project are available in the Git repository; the distributed crate contains autonomous tests and user documentation.

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
cargo check --release --locked --target riscv32imafc-unknown-none-elf
```

The license and eventual crates.io package name remain to be confirmed. Publishing is disabled in Cargo until that decision is made.
