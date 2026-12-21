# ESP32-S3 integration

The optional `esp32s3` feature selects esp-hal 1.1.1 (unstable API) and esp-rom-sys 0.1.4. The generic core remains dependency-free by default. ESP32-S3 is the only implemented MCU-specific adapter; other targets must supply their own transport. Use the [pinned build tools](reproducible-builds.md).

## Electrical prerequisites

Use the TMC2209 carrier schematic and datasheet to verify supply, current regulation, logic levels and decoupling. The two-node example uses BTT TMC2209 V1.3 modules, addresses 0 and 1, common ground and compatible 3.3 V VIO. On this carrier, connect P1A.5 (UART_RX/PDN_UART) to the common bus and leave P1A.4 (UART_TX) isolated with R10 unpopulated; do not assume these connector names apply to other carriers.

| Signal | Example connection |
|---|---|
| UART1 TX | GPIO9 through 1 kOhm to the shared bus |
| UART1 RX / PDN_UART | GPIO8 directly to the shared bus and both drivers |
| Independent bus activity monitor | GPIO17 directly to the shared bus |
| ENN / DIR / STEP (address 0) | GPIO7 / GPIO15 / GPIO16 |
| ENN / DIR / STEP (address 1) | GPIO13 / GPIO14 / GPIO21 |

MS1 is the low address bit; MS2 is the high bit. Configure stable, unique address straps and keep SPREAD low for the supported configuration profile. VM and VIO must be present and stable before MCU UART initialization. Independently hold both ENN inputs high and inhibit STEP during boot, reset, communication setup and configuration. Establish external quiescence. Provide independent physical inhibition or power cutoff appropriate to the application. UART communication readiness is not motor readiness.

## Adapter setup

1. Enable the `esp32s3` Cargo feature in the target application and use the exact compatible HAL configuration.
2. Construct `EspPort::new(peripheral, baud, tx, rx)` with the consumed UART instance and owned pins. The private HAL handle and status/register view refer to the same peripheral.
3. Construct `adapter::esp::EspUart` with that port, an independently owned input monitor, explicit timing bounds and an appropriate echo policy. Use the same timing and echo policy when constructing the generic `Bus`.
4. Call `initialize_rx(Budget)` successfully before using the adapter with the bus. This requires inhibited drivers and external electrical quiescence; it records pre-epoch faults and establishes the monitored idle/delivery interval. An uninitialized adapter rejects receive arming.
5. Initialize the fixed topology and read diagnostics using the [generic API](usage.md). Configure motors only while inhibited and authorize movement separately.

The adapter requires exclusive UART and monitor ownership, stable clocks, 8N1, no flow control, one RX and TX memory block each, overflow detection, no TX idle insertion, one master and no unsolicited traffic. Constructor checks match nominal baud and frame configuration to the explicit bounds; configured baud is not a measurement. There is no universal timing profile. Account for physical clocks, serializer/FIFO handoff, scheduling, RX delivery, line synchronization and response gaps in the supported envelope.

## Receive and transmit contract

The adapter reports invalid or unavailable evidence rather than treating an incomplete transaction as successful. It validates complete packet shape and submits it once from an empty transmitter with fresh TX_DONE state. TX FIFO empty alone is not physical completion. A fresh completion flag, idle FSM, empty FIFO and conservative timing guard are required; cancellation uses an independently bounded drain and idle proof, not an unbounded flush.

- In independently classified echo mode, a receive snapshot must meet its justified timing window before earliest reply visibility. A missed window fails closed, not by guessing echo from byte values. A nonzero FIFO visibility bound is opt-in and must be justified independently.
- In `Echo::Transcript` mode, use `EspUart::new_with_transcript` to capture the complete ordered RX epoch through the final delivery boundary. The core validates exact request prefix, total length and reply structure/CRC. This is not independent physical echo separation and does not rule out compensating corruption.
- The independent GPIO monitor is necessary for the idle contract. Continuous-idle and delivery bounds are assumptions to validate on the intended hardware; an apparently high line or temporarily empty FIFO does not establish them.

The constructor, RX, submission and proof errors identify distinct failure paths. On observed RX overflow, the adapter may perform a bounded RX-only reset after cancellation and independent quiescence, or during inhibited startup normalization. It requires fresh recovery timing after acknowledgment. It does not reset TX, automatically replay a write or recover an active console. Other failures require explicit recovery or external inhibited reinitialization. Never reduce proof guards to force a transaction to succeed. See [architecture](architecture.md) and [operating limits](limitations.md).

## Examples

The repository's separate [ESP32-S3 example project](https://github.com/iobewi/rust-tmc2209/blob/main/examples/esp32-s3/README.md) provides the full wiring, toolchain instructions, build commands and binary purposes. The primary `basic` example uses 230400 baud with Transcript; the read-only `tmc2209-s3-probe` defaults to 19200 baud. From `examples/esp32-s3`, build with explicit selection:

```sh
cargo +esp build --release --locked --bin basic
cargo +esp build --release --locked --bin tmc2209-s3-probe
```

Compilation does not flash hardware. The configured runner for `cargo run` flashes and executes the selected binary, so never use bare `cargo run` for the probe. Check the actual hardware and independent inhibition before any execution. The adapter has functional bench evidence, not universal physical timing or safety certification.
