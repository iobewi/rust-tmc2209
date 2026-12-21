# ESP32-S3 examples and qualification firmware

## Choose an executable

Use the [public integration guide](../../docs/esp-integration.md) and
[operating limits](../../docs/limitations.md). These are separate binaries,
not one configurable production application.

| Binary | Role |
|---|---|
| `basic` | Main two-node example, 230400 baud, one-shot motion |
| `tmc2209-s3-probe` | Read-only IOIN probe, historical 19200 baud by default |
| `integration` | Inhibited bus initialization and diagnostics |
| `configuration` | Inhibited configuration profiles and verification |
| `motion` | Historical supervised STEP/DIR motion bench |
| `vibration` | Historical interactive vibration investigation |
| `uart_qualification`, `console_qualification`, `overflow_qualification` | Inhibited qualification-only binaries requiring `uart-qualification` |

The historical TMC-12 through TMC-25 notes below retain their original
context, profiles and laboratory procedures; ordinary users do not need
access to that laboratory to build or understand the generic driver.
Always use the explicit binary selection; flashing and execution require
separate verified physical prerequisites.

## Basic usage (default executable)

`basic` is the minimal two-node UART usage example. Build from this directory:

```sh
cargo +esp build --release --locked --bin basic
```

`basic` is selected by default for `cargo run`, not for `cargo build`.
A build without `--bin` builds all eligible binaries. The configured runner
flashes the selected firmware; do not use an unqualified `cargo run` command
for the read-only probe.

`basic` uses 230400 baud, full transcript mode, the existing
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
regulation range before authorization. The 300 mA RMS ceiling remains
unchanged but holding current is increased from 150 to 300 mA requested
during this one-shot session only. At 5 rpm no AT2 calibration claim is
made; after halt a new MCU session repeats configuration and authorization.
A detected TMC reset aborts without another movement authorization.
During enabled diagnostic, run or cleanup UART calls polling can be
delayed by the 200 ms software deadline and poll bounds; physical stop
latency is not guaranteed. Current and speed are requested values, not measured. This is not a safety
controller or a real-time stop guarantee.

The example uses the previously exercised 300 mA RMS / 1/16 StealthChop2
profile and TMC-19D timing hypotheses. D6 physical qualification remains
BLOCKED. TMC-20 is software review only; the assembled example is not
independently hardware-qualified. No IMU or qualification logging is used.
The five existing qualification binaries and their feature selection remain
unchanged; select them explicitly with `--bin`.


## Historical IOIN probe (TMC-12A)

Experimental measurement firmware, not the production adapter. No core
dependency or source change. No physical PASS is implied by compilation.

## Setup — installed ESP32-S3 board

VL53X-0 through VL53X-3 are board connector names, not sensor IDs.
The two BTT TMC2209 V1.3 modules share one UART bus. Both the original
probe and the integration candidate use UART1. UART0 is the console.

| Signal | GPIO | Connection |
| --- | --- | --- |
| TXD | 9 | Through existing 1 kohm resistor to GPIO8 |
| RXD / PDN_UART | 8 | Both TMC2209 UART pins |
| Activity monitor | 17 | VL53X-2, jumper directly to GPIO8 |
| Optional analyzer marker | 18 | VL53X-2, leave unconnected without analyzer |
| LEFT ENN / DIR / STEP | 7 / 15 / 16 | VL53X-1, address 0 |
| RIGHT ENN / DIR / STEP | 13 / 14 / 21 | VL53X-3, address 1 |
| MinIMU SDA / SCL | 1 / 2 | VL53X-0, untouched |

Confirm wiring, common ground, compatible 3.3 V VIO, module addresses
and appropriate supply before starting. Check independent external ENN
inhibition and STEP inhibition for BOTH drivers, including during reset
and boot. Firmware sets ENN high and STEP/DIR low on both drivers before
initializing UART. Never attach a motor for this probe.

In `tmc2209-s3-probe`, the default TMC_READ=true sends exactly one read-only IOIN request per slave
(address 0 then address 1), assuming neither capture aborts. No register
write or motion command is generated in this mode. Expected request bytes:

- LEFT: 05 00 06 6f
- RIGHT: 05 01 06 d9

Optional loopback: physically disconnect BOTH TMC2209 modules from the UART
bus first, then set TMC_READ=false in a disposable build and use the existing
GPIO9-to-GPIO8 1 kohm connection and GPIO17 monitor jumper. Never send
loopback patterns to connected TMC2209 modules. Restore the read-only
candidate before reconnecting them.

## Build and run the read-only probe

Install the exact qualified [Espressif Rust and GNU Xtensa toolchain](../../docs/reproducible-builds.md).
Install espflash separately only for authorized hardware use. From this directory:

    cargo +esp build --release --locked --bin tmc2209-s3-probe
    espflash save-image --chip esp32s3 target/xtensa-esp32s3-none-elf/release/tmc2209-s3-probe probe.bin
    cargo +esp run --release --locked --bin tmc2209-s3-probe

The nested project deliberately isolates Xtensa and HAL dependencies from
the root crate. Record cargo +esp --version, rustc +esp --version --verbose,
resolved Cargo.lock and dependency tree before measurements. The manifest pins esp-hal 1.1.1, esp-println 0.17.0,
esp-bootloader-esp-idf 0.5.0 and esp-rom-sys 0.1.4. The resolved Cargo.lock is committed; use --locked for reproducible
resolution. The historical standalone probe lock SHA-256 was
0ab87840f346a1aa97252b7fbcea3c8a47ca035426968ef5add67145904041a0;
it is not the current integration lock.

## Capture

Record the serial console. If an analyzer is available, also record traces
of TXD, PDN_UART and GPIO18. An analyzer is not required for the preliminary
software-observation campaign, but wire-level guarantees remain unqualified
without suitable independent measurements.
Marker high begins immediately before submission; falling marks observed
TxDone (or capture termination on failure). Later marker pulse brackets
GPIO idle observation. UART logging occurs after each timed capture, not
during it. Compare software observation timestamps with actual wire events;
they are not hardware capture timestamps.

The historical probe without rate features uses 19200 baud, read-only IOIN requests to addresses 0 and 1.
A nominal capture should contain the four transmitted bytes followed by a
valid eight-byte IOIN reply (05 ff 06, four data bytes, CRC). Independently
validate CRC and the IOIN VERSION field for each capture. Record the raw
bytes, not only the number of bytes. The firmware does not classify echo.
Detached loopback uses 4/8-byte frames.
Repeat with INJECT_DELAY_US and baud changes recorded. Observe missing,
extra or corrupted bytes, framing/overflow, delayed polling and edge latch
retention. The monitor is rearmed before each frame and idle window.
Activity includes a set latch or disabled listening (the default GPIO
handler can disarm detection at the first event). An incomplete idle
window is explicitly reported. For the instrumented idle test only, inject a compatible externally driven
low pulse through a verified safe interface (no push-pull contention), wholly
within the marker interval; also test quiet high, stuck low and boundary
pulses. Without that equipment, skip pulse injection and report BLOCKED for
those tests; do not short or manually drive the live bus.
Do not infer continuous idle or echo separation from this probe alone.
Capture duration/poll exhaustion and missing TxDone are not success.
Reset to repeat. No automatic retry or motor activation.

## Remaining work

The previous mapping was independently build-qualified. This new mapping
requires differential build and flash qualification. This is a measurement tool,
not a Uart implementation. Cancellation, bounded delivery, independent
echo boundary, and continuous-idle guarantees remain TMC-12A obligations.

## TMC-12B integration candidate

The original probe source and named binary `tmc2209-s3-probe` are retained. The nested
manifest enables the optional ESP32-S3 adapter in the root crate. To build
the new integration executable from this directory:

    cargo +esp build --release --locked --bin integration
    espflash save-image --chip esp32s3 target/xtensa-esp32s3-none-elf/release/integration integration.bin

Deliver exclusively via IDLab after verifying the target, image, partition,
and external inhibition. Never run the integration with motors attached.
Unlike the read-only probe, initialization through Bus writes NODECONF and
conditionally acknowledges GSTAT reset; it confirms NODECONF via IFCNT.
The firmware performs typed IOIN/IFCNT reads and diagnostics on both nodes
then halts, leaving ENN high and STEP low. It sends no motion commands.

Bounds in the integration binary are experimental hypotheses only. A
failure must be reported, not bypassed by removing echo verification or
relaxing bounds until the run passes. No physical PASS is implied by build
or communication success. See docs/esp-integration.md.

The probe lock was amended for the local root dependency without changing
existing registry package versions. The old SHA in the earlier probe
qualification applies to the previous standalone lock, not this candidate.
Validate the new lock using Cargo --locked before flashing.

## Integration console

The integration binary installs `iobewi-log` once and formats complete
records using `iobewi-console` from rust-mcu-libs revision
`e294a5d89960fce71e1dcf91d6cadf755928e9fe`. The existing esp-println 0.17.0
sends each formatted record to UART0 with its critical-section feature.
The manifest selects UART0 explicitly instead of auto-selecting USB JTAG;
this affects the original probe's console too, but not its UART1 traffic.
The primary console setting is uart0 (the common console default).
The current iobewi-esp-console connector's esp-println 0.18 / optional
esp-hal 1.2 ring is intentionally not introduced in this candidate.
No network streaming, configuration service, or new root dependencies.

The nominal integration produces 19 short records: startup, bus state,
eight per node (IOIN, IFCNT, acquisition identity and five pairs of raw
register words), and INTEGRATION_FINISHED. All ten diagnostic words are
retained per node. Logs are emitted only between complete bus operations;
there is no logging inside the adapter or polling windows. Panic output
uses the same line buffer directly, even before logger initialization.
A complete capture must contain every expected record in order, not only
the final marker; the logger alone did not resolve the UART0 corruption.

## UART0 console initialization order

On ESP32-S3, the UARTs share FIFO memory. In esp-hal 1.1.1 the first
UART memory clock request resets this memory. Initializing a bus UART
after emitting a console record can corrupt UART0 output. Switching the
bus from UART1 to UART2 did not resolve the issue.

Independent diagnostic builds on the original physical UART0 console
produced all 19 records without corruption both when the first startup
log was moved after UART1 initialization and when a 50 ms delay preceded
initialization. The integration uses the former solution: initialize
UART1 before the first normal log, without adding an arbitrary delay.
The logger is installed early so initialization errors remain reportable.
Keep subsequent UART initialization ahead of normal console output.
The original probe already follows this ordering.

GPIO mapping, baud rate, console backend, logger, timing hypotheses,
inhibition and register dialogue are unchanged. The diagnostic results
do not qualify the committed firmware or establish physical UART bounds.

## TMC-13 register configuration

The new `configuration` binary exercises both inhibited nodes with
two distinct STEP/DIR profiles, then swaps them. It verifies all
13 writes per application using IFCNT and verifies the readable
configuration words of both devices after each step. Write-only words
are recorded as accepted, not readback. The original two bins remain
unchanged.

    cargo +esp build --release --locked --bin configuration
    espflash save-image --chip esp32s3 target/xtensa-esp32s3-none-elf/release/configuration configuration.bin

Deliver exclusively through IDLab, with the same external inhibition,
motor disconnection and target checks. No motion or motor current
qualification is implied. See qualification/TMC-13.md for the expected
words and complete console acceptance criteria.

## TMC-14 motor motion bench (local supervision required)

    cargo +esp build --release --locked --bin motion
    espflash save-image --chip esp32s3 target/xtensa-esp32s3-none-elf/release/motion motion.bin

The new binary is for the lifted robot with 42SHDC3025-24B motors and
12 V VM. It prepares the two conservative STEP/DIR profiles and waits
for a deliberate BOOT (GPIO0 active-low) release/press/release after
boot. No motor activation on reset; six finite motion legs, one
requested revolution per leg. No UART access or logging while enabled.
A BOOT press during pulse generation/settling requests software stop.
Use independent power removal, not this button as an emergency stop.
Verify the actual button mapping, wiring and physical clearance before
delivery through IDLab. See qualification/TMC-14.md for limits,
exact settings and acceptance; no direct flash or unattended run.

## TMC-15 interactive vibration bench

Build `cargo +esp build --release --locked --bin vibration`.
The existing physical UART0 console accepts bounded `BASE`, `RUN` and
`SWEEP` commands using the current challenge printed by `COMMAND_WAIT`.
No BOOT button needed. Send `STOP` to request inhibition; not an emergency stop.
See [TMC-15](../../qualification/TMC-15.md) for parameters, safeguards,
MinIMU wiring, independent qualification and interpretation.

## TMC-16 — regulation/current/speed comparison

Same `vibration` binary and UART0 challenge. Extended
`RUN nonce node microsteps rpm stealth|spread 200|300|400` selects a bounded
operating point; `COMPARE nonce node fwd|rev` runs one 24-point pass at 1/16.
Each motor pass needs explicit local authorization; STOP remains a software
abort only. See [TMC-16](../../qualification/TMC-16.md) for the comparison
matrix, sample counts, current estimates, limits and qualification.

### TMC-17 acoustic comparison

Use the existing vibration binary with `LISTEN <nonce> <node> <rpm> <profile>`.
At 10 or 30 rpm, both motor addresses and all six profiles are supported.
The final speed-only check also accepts exactly 40, 50 or 60 rpm on LEFT
(node 0), using `ref` only. All LISTEN trials use fixed 1/16 and requested
300 mA SpreadCycle. RUN and COMPARE limits are unchanged.
Profiles: `ref`, `toff2`, `toff4`, `hstrt3`, `hstrt7`, `hend2`.
Each command is a finite individual trial, with the original STOP guard.
See [TMC-17](../../qualification/TMC-17.md) for individual authorization,
reference comparisons, and limitations; no automatic tuning or arbitrary writes.

**Observed result:** SpreadCycle produced an audible whistle on this bench
in all seven Phase A trials; none was heard in the five StealthChop2 trials.
The five tested CHOPCONF variants did not reduce the whistle at 10 rpm /
300 mA. The original profile remains the reference; no tuning winner.
LISTEN is experimental: normal completed trials were verified, but a
LISTEN-specific interrupted trial and subsequent legacy RUN were not run
before the operator ended the campaign. Do not equate this with a full
qualification of LISTEN or of acoustic performance.

Final speed-only check: the operator heard the whistle at all four points
(30/40/50/60 rpm). A startup jump was observed at 50 rpm (C2).
The vibration bench deliberately drops ENN before and after velocity
writes and reconfigures at each trial; it is not a continuous-position
motion controller. A position-retaining stop/restart is not qualified.
See the TMC-17 final phase C observations and open position-continuity finding.

### TMC-18A — stop/restart and rotor retention

Same vibration binary, explicit one-shot command
`SESSION <nonce> <0|1> <hold|release>`. Both cases use the same
300 mA requested StealthChop2 STEP/DIR profile, 1/16 interpolated, two
803-pulse forward legs and identical symmetric period ramps (5–10 rpm
nominal). Only the intermediate ENN state differs. The IMU window spans
both pause interventions: release before index 256 and re-enable before
index 768; hold keeps ENN low and records identical no-op time markers.
All 1024 raw six-axis samples and their read-completion timestamps are
exported with CRC-32 in 256 compact blocks only after both drivers are
inhibited. No trace export on error/STOP. The 416 Hz sensor can miss short
transients. The initial enable and final disable
are common to both. No continuous enable between commands. This is
not an absolute-position measurement or a guarantee of no lost steps.
See [TMC-18](../../qualification/TMC-18.md) for individual supervised
commands, STOP, and the independent assessment.

### TMC-18B — Dynamic VACTUAL plateaus

`DYNAMIC <nonce> <0|1>` exercises the sequence 0, 5, 10, 20, 30, 20,
10, 5, 0, 5, 10, 0 rpm at 1/16, StealthChop2 and requested 300 mA.
The selected driver stays enabled, including the stationary plateau,
until final zero and inhibition. Each step uses one verified velocity
write, a 1024-sample IMU capture and live IOIN/TSTEP reads. The other
driver remains inhibited. No console output while enabled. The write
and live reads have a 200 ms software budget per bus operation; STOP
is checked between blocking calls and during capture. This is not a
guaranteed physical stop latency. On failure inhibit before reporting;
never replay an uncertain write. Local supervision and independent cutoff
are mandatory. See [TMC-18](../../qualification/TMC-18.md).

### TMC-18C — Stepped velocity ramps

`RAMP <nonce> <0|1>` uses 31 verified VACTUAL updates, 0..30..0 rpm
at 2 rpm per 200 ms nominal write-start interval; two 2 s holds at
30 and 0 rpm. The same 300 mA internal-velocity profile stays enabled
until the final zero hold. A missed deadline aborts; no catch-up writes.
Capture 24 post-confirmation IMU samples per short step, 512 during each
long hold; export compact RMS/peak-to-peak summaries and timestamps only
after inhibition. UART writes are not sampled. See [TMC-18](../../qualification/TMC-18.md)
for independent qualification, supervision and stop limitations.

### TMC-18D — Signed reversal without rotor release

`REVERSE <nonce> <0|1>` exercises 21 verified writes (0..+10..0..-10..0
rpm, steps of 2 rpm). Same profile and scheduler as RAMP; long 2 s
holds at +10, middle zero, -10 and final zero. STEP/DIR stay low;
VACTUAL sign commands direction. The selected driver stays enabled
until the final zero hold, the other stays inhibited. IMU summaries
and five live diagnostic observations are exported only after
inhibition; no samples during writes. No real-time stop or mechanical
position guarantee. Explicit local authorization and independent cutoff
required for each trial. See [TMC-18](../../qualification/TMC-18.md).

### TMC-18E — Differential velocity and sequential bus latency

`DUAL <nonce> <lr|rl>` runs nine bounded left/right velocity pairs,
up to +/-10 rpm, with explicit zero plateaus before sign reversals.
Both drivers stay enabled until final zero hold, with 1/16 StealthChop2
and requested 300 mA. The selected order is used for both writes in every
pair; 2 s nominal per pair, 256 IMU samples after both confirmations.
Logs report individual write timestamps and both nodes' IOIN/TSTEP.
The bus is sequential, not synchronous; no sampling during writes.
STOP inhibits both before confirmed zero cleanup on a Ready bus only.
No replay on uncertain bus error. Local supervision and independent
cutoff required. See [TMC-18](../../qualification/TMC-18.md).

Independent TMC-18E qualification on 187e01c: functional PASS, 98 tests,
three full dual sessions, STOP and restart passed; approximately 109.5 ms
write-start skew and 219 ms per confirmed pair at 19200 baud. E5 REVERSE
electrically passed with an unexplained final held-zero IMU disturbance.
No visual direction, mechanical timing, physical transport or production
safety qualification. See TMC-18.md for the retained reservation.

### TMC-19A — inhibited UART benchmark

Existing probe and integration binaries support build-time `uart-57600`
(also enables `uart-bench`); `uart-bench` alone benchmarks the original
19200 baud. Only UART1 changes; UART0 console stays at its current rate.
Without rate features, the historical probe, integration, motion and
vibration binaries retain their 19200 baud profiles; `basic` uses 230400.

`cargo +esp build --release --locked --bin integration --features uart-57600`

The integration benchmark uses only typed VACTUAL=0 writes, ENN high
and STEP/DIR low, with independent inhibition required even during reset.
It logs 100 IOIN reads and verified zero writes per node with peer
counter checks, followed by 20 alternating-order pairs. All higher-rate
bounds are experimental; a missed echo window halts, never retries.
Use the read-only existing tmc2209-s3-probe first, also built with
uart-57600. See [TMC-19](../../qualification/TMC-19.md).

TMC-19A-R1: the original 57600 integration failed its bootstrap echo
window despite a passing read-only probe. The adapter now distinguishes
valid outbound writes (no reply) from reads; only reads require the
8-bit reset reply cutoff. Both enforce TxDone, delivery, snapshot and
exact echo checks. No bound or guard is reduced. Repeat the inhibited
19200 reference and accelerated benchmark under the R1 mandate before
claiming higher-rate support.

### TMC-19B — experimental 115200 baud

Build the same probe and integration with `--features uart-115200`.
If both rate features are enabled, 115200 takes precedence. Default
and 57600 profiles retain their original cutoff. The 115200 and faster integration profiles opt into
the B-R1 experimental full transcript policy: exact 4+8 read or 8-byte
write, CRC, unchanged idle and delivery guard, no silent tail discard.
It supersedes the failed B FIFO visibility hypothesis; physical bounds
remain unqualified. See [qualification/TMC-19](../../qualification/TMC-19.md).
The firmware keeps both motors inhibited. No motor use based on a benchmark PASS.


### TMC-19C — experimental 230400 and 460800 baud

Use `--features uart-230400` or `--features uart-460800` on the same
probe and integration binaries. Both enable uart-bench. Combining
features selects the highest baud. UART0 and the historical motion and vibration profiles
remain unchanged by these benchmark features. Full transcript mode is used at 115200 and above.
Recovery windows: 3940 us (230400), 3380 us (460800); fixed guards
unchanged and unqualified. Run 230400 first and proceed to 460800
only after successful qualification and operator authorization.
See [TMC-19 phase C](../../qualification/TMC-19.md). Both drivers
remain independently inhibited and no motor operation is qualified.


### TMC-19D — 230400 IOBEWI functional reference (physical qualification blocked)

- `uart-production`: short inhibited integration benchmark and probe
  at 230400; adds PROD_BOOT reset evidence.
- `uart-production-soak`: 100000 primary typed operations, compact
  checkpoints, about 50 min; no movement.
- `uart-production-recovery`: absent node 2 read, explicit transport
  recovery and Bus budget-fault recovery, then short benchmark.
- `uart-production-motion`: existing nonce-gated vibration binary
  at 230400 transcript mode, no automatic motion; separate operator
  authorization, supervision and independent cutoff mandatory.

Production features force 230400 for integration/probe even when
combined with other rate features. Only the explicit motion feature
changes vibration's UART1 profile. Historical no-feature profiles remain unchanged.
Independent D-R1 functional PASS on 5df7f71: 20 warm and 10 cold starts,
100000 primary endurance operations in 48.9 min, recovery, motion and STOP.
Select the explicit production features for the historical qualification
binaries; `basic` independently uses the 230400 reference profile. Physical D6 remains BLOCKED, IMU disturbance unresolved.
Ensure VM/VIO ready before MCU initialization. See the
[final report and limitations](../../qualification/TMC-19.md#final-report-and-closure--tmc-19d-r1).
