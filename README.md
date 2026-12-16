# rust-tmc2209

Independent, hardware-agnostic Rust driver for the Trinamic TMC2209 stepper motor driver.

**Status:** UART protocol primitives implemented; independent TMC-01–03 qualification pending. Bounded UART transport abstraction implemented; TMC-04 qualification pending. No hardware adapter, motor control, transactions or typed register access yet.

## Design goals

- Stable Rust, no_std, no heap allocation, no unsafe code in this crate.
- Integer-only calculations with explicit units and checked bounds.
- One shared UART bus for up to four addressed devices.
- Bounded transactions, validated responses and verified writes.
- Complete documented register coverage; irreversible OTP operations isolated.
- No dependency on a specific MCU or breakout board.

See [architecture](docs/architecture.md), [references](docs/references.md) and [qualification plan](qualification/README.md).

## Development

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
cargo check --release --locked --target riscv32imafc-unknown-none-elf
```

The license and eventual crates.io package name remain to be confirmed. Publishing is disabled in Cargo until that decision is made.
