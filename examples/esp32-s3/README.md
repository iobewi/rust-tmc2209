# ESP32-S3 examples

This nested project demonstrates the optional ESP32-S3 adapter. Read the [integration guide](../../docs/esp-integration.md), [build tools](../../docs/reproducible-builds.md) and [operating limits](../../docs/limitations.md) before use. Board-specific pins and motor profiles are examples, not generic driver defaults.

## Choose a binary

| Binary | Purpose |
|---|---|
| `basic` | Main two-node example: 230400 baud, one-shot motion with local authorization |
| `tmc2209-s3-probe` | Read-only IOIN probe, 19200 baud by default |
| `integration` | Inhibited bus initialization and diagnostics |
| `configuration` | Inhibited register configuration and verification |
| `motion` | Supervised STEP/DIR exercise on the reference bench |
| `vibration` | Interactive reference-bench motion and vibration measurements |
| `uart_qualification`, `console_qualification`, `overflow_qualification` | Specialized inhibited qualification tools; require `uart-qualification` |

These are separate programs, not a configurable production controller. Build explicitly from this directory. The pinned nested Cargo.lock isolates Xtensa and HAL dependencies from the generic crate; the nested project is not packaged with the crate.

## Wiring and startup

The reference two-node setup uses BTT TMC2209 V1.3 modules, UART1 for the bus and UART0 for the console.

| Signal | GPIO |
|---|---|
| UART TX through 1 kOhm to bus | 9 |
| UART RX / PDN_UART | 8 |
| Independent bus activity monitor | 17 |
| Optional analyzer marker (probe) | 18 |
| Address 0: ENN / DIR / STEP | 7 / 15 / 16 |
| Address 1: ENN / DIR / STEP | 13 / 14 / 21 |
| BOOT (active low) | 0 |
| MinIMU SDA / SCL (vibration bench only) | 1 / 2 |

Verify actual carrier wiring, address straps, common ground, SPREAD low, compatible 3.3 V VIO, VM/VIO stable before MCU initialization and appropriate supply/current/decoupling. Hold ENN high and STEP inhibited independently of MCU software throughout boot/reset/configuration. For motion keep the reference bench safely supported, wheels free, locally supervised and independent hardware power cutoff available. Never infer motor readiness from UART success.

## Basic usage (default executable)

`basic` is the minimal two-node UART usage example. Build from this directory:

```sh
cargo +esp build --release --locked --bin basic
```

`basic` is selected by default for `cargo run`, not for `cargo build`.
A build without `--bin` builds all eligible binaries. The configured runner
flashes the selected firmware; do not use an unqualified `cargo run` command
for the read-only probe.

`basic` uses 230400 baud, full transcript mode, the
GPIO wiring (TX9 via 1 kOhm, RX8, monitor17, ENN7/13, STEP16/21,
DIR15/14, BOOT0) and addresses 0/1. VM/VIO must be ready before MCU
initialization. Independently ensure both ENN inputs are inhibited during
boot and reset, STEP is inhibited during configuration, and SPREAD is low.
Provide independent hardware power cutoff and local supervision with free
wheels. The firmware configures both nodes while inhibited, then waits for
a fresh BOOT press/release. It enables both drivers at zero commanded
velocity, with STEP held low and IHOLD=IRUN, then waits at least 200 ms
while sampling BOOT. This gives StealthChop2 AT1 a stationary opportunity
(datasheet pp. 35, 38–39, 42). Sequential diagnostics must indicate
standstill, StealthChop, CS_ACTUAL=IRUN, PWM_SCALE_AUTO=0, expected pins
and no indicated reset/fault before either nonzero command. It then
commands 5 rpm, waits approximately two
seconds after both sequential writes are confirmed, inhibits both drivers
and clears velocity. The first motor may start earlier; this is not a
strict two-second motion limit. BOOT requests abort between transactions
and during the wait; a brief press during a bus call can be missed.
On uncertain write it inhibits and halts without retry; the driver may
retain the last velocity command. The panic handler spins without changing
GPIO levels: use the independent cutoff on failure. No automatic replay.
The 200 ms dwell and register indications do not prove physical AT1
completion, rotor position or AT2 convergence. ENN assertion may align a
previously released rotor; verify adequate restraint, supply/VREF and motor
regulation range before authorization. The one-shot session uses a 300 mA requested RMS run/hold current ceiling. At 5 rpm no AT2 calibration claim is
made; after halt a new MCU session repeats configuration and authorization.
A detected TMC reset aborts without another movement authorization.
During enabled diagnostic, run or cleanup UART calls polling can be
delayed by the 200 ms software deadline and poll bounds; physical stop
latency is not guaranteed. Current and speed are requested values, not measured. This is not a safety controller or a real-time stop guarantee.

The example has functional bench evidence within its tested conditions; this does not establish physical AT1 convergence, instrumental UART timing, position retention or a safety guarantee. See the [qualification summary](../../docs/qualification.md).

## Read-only IOIN probe

Build without flashing:

```sh
cargo +esp build --release --locked --bin tmc2209-s3-probe
```

Keep both drivers independently inhibited and motors disconnected. The default probe sends one read-only IOIN request per address if capture succeeds; it sends no register writes or movement commands. A normal complete capture contains the four transmitted bytes followed by a valid eight-byte IOIN reply. Check the reply CRC and VERSION. The raw probe does not establish independent echo separation, transmit wire timing or continuous idle. Stale data or pre-existing RX faults stop the probe; restore physical prerequisites and explicitly reinitialize while inhibited. Never clear or bypass faults to force a result. Detached loopback is a laboratory operation only; do not transmit loopback patterns to connected drivers.

For an authorized hardware run, verify the chip, image and physical setup first. The configured runner flashes and monitors the explicitly selected binary: `cargo +esp run --release --locked --bin tmc2209-s3-probe`. A build or saved image is not execution. See the [operating limits](../../docs/limitations.md).

## Inhibited integration and configuration

Build using:

```sh
cargo +esp build --release --locked --bin integration
cargo +esp build --release --locked --bin configuration
```

Both programs require independent ENN/STEP inhibition and motors disconnected. Unlike the read-only probe, integration initializes the bus (NODECONF and conditional GSTAT reset acknowledgment), confirms communication and reads diagnostics. Configuration applies two inhibited STEP/DIR profiles and verifies applicable registers and IFCNT. Write-only words are accepted evidence, not readback. Timing hypotheses are not physical guarantees. Neither program authorizes movement.

UART0 is the console. Initialize the bus UART before normal console logging; shared UART FIFO memory initialization can otherwise affect console output. A successful console line is not a complete transport or hardware proof.

## Specialized bench programs

The motion, vibration and qualification binaries are maintained for supervised development/verification with existing reference hardware, not production applications. Motion and vibration have dedicated authorization and software stop mechanisms; physical cutoff, independent inhibition, correct board/motor parameters and local supervision are mandatory. Never interpret STOP as a guaranteed emergency stop, or VACTUAL=0 as a brake. Do not start a motion/diagnostic sequence on an unfamiliar platform without reviewing its code and physical prerequisites.

Without UART rate features the probe/integration/motion/vibration retain their original 19200 baud settings; `basic` uses 230400. The rate features `uart-57600`, `uart-115200`, `uart-230400`, `uart-460800` select inhibited probe/integration benchmark profiles (115200 and above use Transcript in integration). The `uart-production` family selects specialized 230400 bench profiles; only the explicit motion variant changes vibration's bus profile. Despite their feature names, these profiles are not production safety or wire-level timing guarantees. Qualification-only binaries require the explicit `uart-qualification` feature.

For maintenance, use the [reproducible build matrix](../../docs/reproducible-builds.md). Qualification results and the historical bench procedures are accessible through the single [qualification summary](../../docs/qualification.md).
