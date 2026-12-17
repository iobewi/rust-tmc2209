# rust-tmc2209

Independent, hardware-agnostic Rust driver for the Trinamic TMC2209 stepper motor driver.

**Status:** TMC-00–11 independently software-qualified. Experimental ESP32-S3 adapter: TMC-12B nominal dialogue PASS (20/20 starts); physical transport guarantees remain unqualified. TMC-13 inhibited configuration PASS (5/5 starts, 260 application writes); TMC-14 motor motion qualification pending.

## Design goals

- Stable Rust, no_std, no heap allocation, no unsafe code in this crate.
- Integer-only calculations with explicit units and checked bounds.
- One shared UART bus for up to four addressed devices.
- Bounded transactions, validated responses and verified writes.
- Complete documented register coverage; irreversible OTP operations isolated.
- No dependency on a specific MCU or breakout board.

See [architecture](docs/architecture.md), [references](docs/references.md) and [qualification plan](qualification/README.md).

See [public API usage](docs/usage.md), [ESP integration](docs/esp-integration.md), and [TMC-13 qualification](qualification/TMC-13.md), and [TMC-14 qualification](qualification/TMC-14.md).

## Development

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
cargo check --release --locked --target riscv32imafc-unknown-none-elf
```

The license and eventual crates.io package name remain to be confirmed. Publishing is disabled in Cargo until that decision is made.
