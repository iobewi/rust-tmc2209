# rust-tmc2209

A hardware-agnostic, allocation-free Rust `no_std` driver for the Trinamic TMC2209 stepper motor driver, with an optional experimental ESP32-S3 UART adapter.

**Status:** preparing version 0.1.0; not published on crates.io. The generic core has software qualification coverage; ESP32-S3 has functional bench evidence within the tested envelope, not physical timing or safety certification.

## Features

- Default dependency-free core, independent of any MCU or HAL, with unsafe code forbidden in this crate.
- Half-duplex UART and a fixed topology of one to four distinct TMC2209 addresses.
- Typed registers, checked integer conversions, motor configuration profiles and diagnostics.
- External STEP/DIR and internal VACTUAL velocity commands; StealthChop2 and SpreadCycle configuration.
- CRC, guarded transactions, IFCNT and applicable readback verification, bounded poll/deadline budgets and explicit recovery without automatic replay.
- Compact per-address register mirrors distinguishing requested, accepted and observed state.
- Optional ESP32-S3 adapter using pinned esp-hal and esp-rom-sys dependencies.

## Install

Until the registry release is authorized, use a local checkout as a Cargo path dependency:

```toml
[dependencies]
rust-tmc2209 = { path = "../rust-tmc2209" }
```

After publication of 0.1.0, use `rust-tmc2209 = "0.1.0"` instead. The registry version and docs.rs page are not yet available. No minimum supported Rust version is claimed; the qualified host toolchain is Rust 1.100.1.

## Generic quick start

1. Set up compatible power, UART topology and independent ENN/STEP inhibition.
2. Implement [the bounded UART transport contract](https://github.com/iobewi/rust-tmc2209/blob/main/src/transport.rs) for your hardware; provide justified timing and echo policy.
3. Construct a `Transport` and `Bus`, initialize the fixed topology, and read IOIN and diagnostics.
4. Prepare and apply the motor configuration while inhibited.
5. Authorize motion separately; generate STEP/DIR pulses in the application or write a checked VACTUAL command. On errors, inhibit independently and reconcile state before reinitializing.

See the [generic API guide](docs/usage.md) for Rust examples and the [architecture](docs/architecture.md) for the adapter contract and state model. A successful UART operation does not authorize movement.

## ESP32-S3 quick start

Install the [pinned toolchain](docs/reproducible-builds.md), verify the [wiring and supply requirements](docs/esp-integration.md), and build from the repository's `examples/esp32-s3` directory:

```sh
cargo +esp build --release --locked --bin basic
cargo +esp build --release --locked --bin tmc2209-s3-probe
```

`basic` is the primary example (230400 baud, two addresses, one-shot motion with a fresh BOOT authorization). The read-only IOIN probe must be selected explicitly; its historical default rate is 19200 baud. A build does not flash hardware. The configured runner for `cargo run` does flash and execute, so never use a bare run command for the probe.

See the [ESP32-S3 example guide](https://github.com/iobewi/rust-tmc2209/blob/main/examples/esp32-s3/README.md) for complete prerequisites and binary roles. The nested project is not included in the crate archive.

## Known limitations

See [operating limits](docs/limitations.md) before use, particularly electrical startup, motor alignment after release, StealthChop2 calibration, SpreadCycle acoustic behavior, sequential multi-node commands, and independent hardware stopping. Open-loop commands do not measure mechanical position or guarantee detection of missed steps. Software verification and functional qualification are not safety certification.

## Development

See [reproducible builds and local packaging](docs/reproducible-builds.md), [contributing](https://github.com/iobewi/rust-tmc2209/blob/main/CONTRIBUTING.md), [changelog](CHANGELOG.md) and [references](docs/references.md). The historical qualification reports remain in the repository.

## License

MIT — Copyright (c) 2026 IOBEWI. See [LICENSE](LICENSE). Dependencies retain their own licenses. The project is independent of Analog Devices/Trinamic and BIGTREETECH.
