# ESP32-S3 integration

## Current public entry point

Enable the optional `esp32s3` feature in your target application. It selects
esp-hal 1.1.1 and esp-rom-sys 0.1.4; the generic default remains independent
of these dependencies. Only ESP32-S3 is implemented; ESP32-P4 is not an
adapter target. Use the [qualified toolchain](reproducible-builds.md).

For the known two-node example, use UART1 TX GPIO9 through 1 kOhm to the
shared GPIO8 RX/PDN_UART line, with GPIO17 monitoring that same bus.
The BTT V1.3 module-specific wiring leaves UART_TX isolated when R10 is
unpopulated. Use common ground, compatible 3.3 V VIO, MS1/MS2 unique
addresses 0 and 1, stable low SPREAD, VM present and stable before MCU
initialization, and independently inhibited ENN and STEP. Verify the
actual carrier schematic and power/current requirements; these are
example wiring assumptions, not generic defaults.

The current adapter takes an owned `EspPort`, creates an `EspUart` with
explicit timing and echo policy, and requires successful `initialize_rx`
while inhibited before constructing a Bus. The basic example uses
230400 baud and Transcript; historical probe/rate configurations differ.
No production physical guarantee is asserted. Read
[operating limitations](limitations.md) before any actual execution.

From the nested example directory, compile with
`cargo +esp build --release --locked --bin basic` or select
`--bin tmc2209-s3-probe` for the read-only IOIN probe. Build only is
distinct from flash/run. The repository example README documents actual
pins, setup and motion authorization. The probe defaults to 19200 baud,
not the basic profile.

## Historical implementation record

The following original milestone notes describe successive candidates,
not instructions to replace the current API. The later TMC-22 sections
supersede early proposed HAL RX paths; the final RX overflow recovery
section records the observed stale-RX correction. For the current contract
use the source rustdoc and the public entry point above.

### TMC-12 initial design

One crate and one functional API. Keep the qualified generic core and
transport::Uart contract unchanged. Add adapter/mod.rs and adapter/esp.rs
only when the implementation is supported. No second generic UART
abstraction, no standalone adapter crate, no speculative platform modules.

First target: ESP32-S3 (Xtensa), eventual ESP32-P4 (RISC-V).
Optional chip-specific Cargo features select esp-hal; default build remains
dependency-free. Only implemented and qualified chip support is advertised.
Use ESP-HAL directly; no mandatory embedded-io dependency in this crate.
Place the standalone qualification firmware under examples/esp32-s3.

## Initial source audit

Candidate HAL reference (not yet a dependency selection): ESP-HAL 1.1.1,
https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/src/esp_hal/uart/mod.rs.html

- RX: read_buffered and check_for_rx_errors are candidate primitives;
  confirm bounded execution and error handling including overflow.
- TX: write_ready and write are candidate primitives; verify bounded
  progress with exclusive ownership and no hardware flow control.
- TX completion: blocking flush is not suitable. Investigate latched
  TxDone status, clearing before emission and actual final stop bit.
- Monotonic time: inspect esp-hal time::Instant and clock constraints.
- RX arming: establish clean capture before any transmit, no discarded
  early slave response.
- Echo: shared PDN_UART via 1 kohm TX resistor normally produces local
  echo. Do not infer the boundary from matching byte values or FIFO
  arrival time. Investigate independent hardware event/capture evidence
  or a qualified physical echo-suppression mechanism.
- Cancellation: stop future submissions and allow bounded completion of
  already queued transmission if cancellation contract can be proven.
  No unbounded flush or false completion.
- Drain: account for hardware FIFO, any software buffers and latency L.
- Idle: establish continuous high interval using adequate hardware
  observation or independently justified quiescence. Polling pin level
  alone is insufficient. Investigate GPIO edge latch / capture peripheral;
  prove coverage, error/overflow behavior and timing boundaries.
- G: response interbyte bound must be justified for supported envelope.
  Bench observations alone do not prove a universal maximum.

Unresolved primitives must fail closed, not return fabricated Complete.
The experimental TMC-12B adapter may be exercised on the inhibited bench;
production support is not authorized until the contract is qualified.
Unstable HAL interfaces require a pinned version and explicit review.
The generic driver must not acquire ESP-specific dependencies by default.

## Physical profile

Two BTT TMC2209 V1.3, addresses 0 and 1, common ground, VIO 3.3 V.
PDN_UART common bus: master RX direct, TX through 1 kohm, R10 absent.
ENN high and STEP inhibited throughout initial communication tests.
No automatic activation or motion. GPIO mapping is firmware configuration,
not hardcoded in the generic driver. VM and decoupling verified before
power-stage tests.

## Milestones

- TMC-12A: source audit and concrete adapter feasibility, freeze HAL
  revision and hardware capabilities. No physical PASS.
- TMC-12B: implement optional ESP adapter with bounded operations.
- TMC-12C: compile standalone S3 qualification firmware; validate core
  default build and RISC-V regression.
- TMC-12D: electrical and temporal qualification, including earliest
  reply, echo, cancellation, drainage and continuous idle evidence.
- TMC-12E: two-node transactions and representative recovery faults.
- TMC-12F: motor operation and current/motion measurements.

P4 is a later target; S3 PASS does not qualify P4. No Teensy or STM32
features or empty files until actual support is implemented.

## TMC-12B — experimental implementation

The optional `esp32s3` feature selects esp-hal 1.1.1 (unstable API) and
the ROM pin 0.1.4. The default library build has no active dependency.
`adapter::esp::EspUart` owns an `EspPort` and an independent input,
uses the existing `transport::Uart` trait, and has no default timing
profile. Board wiring belongs to the application, not the driver.

The adapter requires external initial quiescence, exclusive ownership of
UART and monitor interrupts, stable clocks, 8N1, no flow control, one
master and no unsolicited traffic. Its lower bit-time and minimum
turnaround assumptions apply only to the supported transaction envelope;
arbitrary waveform corruption or an unexpected valid request on the wire
is not qualified. The 8-byte write profile assumes an intact write on the
wire, which does not elicit a reply.

Echo is collected into a nine-byte staging buffer during TX completion
polling whenever RX has data. A final snapshot is taken during the same
polling stage, after the conservative TxDone bound plus delivery, even
if the FIFO appears empty. Each read snapshot must fit entirely before the earliest possible reply
boundary, using the reset turnaround. TMC-19A-R1 distinguishes validated
outbound write datagrams: intact writes have no reply, so their snapshots
use a finite local deadline (submission timestamp + existing wire window)
without a fictitious read turnaround. Frame shape, address, direction
and CRC are checked before transmission. Both kinds still require the
same TxDone, delivery, snapshot and exact echo checks; the subsequent
bus guard is unchanged. No staged bytes are published
until that final snapshot succeeds. A missed window fails closed, never guessed echo based on bytes or count.
An expired capture window or invalid snapshot is reported with its timing
and transmitted length via EspError; no output occurs inside the adapter. The caller's snapshot bound
must cover preemption and HAL execution; a measured overrun invalidates
the candidate profile and transaction. A ninth classified byte is extra
echo. Cancellation never continues echo capture and recovery clears
staged data. This reduces post-TX scheduling overhead but cannot guarantee
success if the final proof window is missed.

Cancellation stops further submissions and polls completion of accepted
bytes, not a blocking flush. Idle coverage uses an AnyEdge latch with
arming/check margins; interruption, missed coverage or activity after the
start boundary fails closed. Drain observes the absolute delivery
boundary BEFORE its final empty FIFO snapshot. All bounds, including
G, L, TxDone and GPIO synchronization, remain qualification obligations.

The `integration` binary in examples/esp32-s3 uses Bus::initialize,
typed IOIN / IFCNT reads and diagnostics on addresses 0 and 1. Its numeric
bounds are EXPLICIT EXPERIMENTAL HYPOTHESES, not certified values.
No motor enable, motor parameters or motion commands. Failure halts without
retry; do not activate the drivers based on a passing run.

HAL fault-path caveat: read_buffered calls check_for_errors; the overflow
path resets RX FIFO and executes a register synchronization wait in
esp-hal 1.1.1 on S3. A finite hardware synchronization bound (or a bounded
alternative) remains required; the synchronous transport cannot preempt
that HAL call. This is a production qualification blocker, not solved by
the experimental polling budget.

## TMC-19B — optional RX FIFO visibility bound

At 115200 baud the original wire-start cutoff is insufficient with the
existing delivery and snapshot margins. An opt-in constructor
`EspUart::new_with_rx_visibility_min` permits a read cutoff at the
earliest time the first reply byte can become readable in RX FIFO,
rather than at the earliest start bit. The caller must independently
justify a lower bound from the first reply start bit to FIFO visibility
(including receiver sampling, synchronization, timestamp uncertainty,
and any early/error publication in the supported envelope). The default
constructor supplies zero, preserving the original wire-start cutoff.
A nonzero argument is checked against eight minimum master bit periods
as a sanity limit, not a proof of hardware behavior.

References: [ESP32-S3 TRM](https://documentation.espressif.com/esp32-s3_technical_reference_manual_en.pdf)
sections 26.3, 26.4.2 and 26.4.3 describe the receiver, FIFO and baud
generator. [esp-hal 1.1.1 UART source](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/src/esp_hal/uart/mod.rs.html)
describes reading available bytes from the RX FIFO. Neither establishes
the specific 64 us lower bound used in the example. This is a new,
explicit experimental hardware hypothesis, including the absence of an
early readable partial byte. Arbitrary malformed waveforms and
unqualified error timing remain outside the supported envelope.
The adapter still rejects reported RX errors, missed windows and
overlong snapshots; the model cannot detect a violated physical bound
merely from a correct set of bytes. No production guarantee.

The new term affects only read requests; it does not depend on observed
echo values or lengths. The 8-bit reset turnaround, exact echo,
conservative TxDone + delivery, snapshot duration, full bus guard,
CRC/IFCNT, no-retry and reset semantics are unchanged.


## TMC-19B-R1 — full transaction transcript

Phase B failed a narrow echo capture window at 115200 despite successful
ordinary traffic. The new opt-in `EspUart::new_with_transcript` pairs
with `Echo::Transcript` and the same Timing in Bus::new.
It does not rely on the B lower bound on FIFO visibility. The default
constructor, lower rates and independent echo classification are unchanged.

The experimental policy retains the full ordered RX stream of a fresh
request, uses hardware TxDone with the unchanged conservative guard,
and polls the independent GPIO edge latch for the original continuous
idle interval. Every byte is retained through the final delivery boundary
rather than draining a tail silently. Completion requires a final empty
FIFO snapshot after that boundary. The core requires exact total length
and request prefix; replies still require correct structure and CRC.
IFCNT/readback confirmation and uncertain-write recovery are unchanged.

This is NOT independent echo/reply separation. It assumes an intact
request on the wire, one master, no unsolicited traffic and ordered
lossless RX or explicit error reporting. Compensating corruption can
form a valid transcript and is not ruled out. Physical timing, RX error
handling and continuous idle evidence remain independent qualification
obligations; production qualification is BLOCKED. The GPIO17 monitor
is still required. No change to wiring or motion firmware.

## TMC-22 C1 — ESP constructor migration (draft)

The `esp32s3` feature now requires `EspPort::new(peripheral, baud, tx, rx)` before constructing `EspUart`, instead of supplying an independently preconfigured HAL UART. This is a source compatibility change; it binds the private HAL handle and register view to the same consumed instance token. The default generic core is unchanged. The configured baud is nominal, not a measurement; C07 physical/profile linkage remains a subsequent gate. C1 alone does not remove the legacy HAL RX overflow path or qualify TX completion. The UART0 console and historical raw probe migrate with C2. No hardware run is authorized by this change.

## TMC-22 C2a — bounded RX candidate

**Public API migration (feature esp32s3):** after creating EspUart, the application must explicitly call `initialize_rx(Budget)` before constructing/using Bus, with drivers inhibited and external power/quiescence prerequisites satisfied. Without successful initialization the adapter stays Uninitialized and rejects arm_rx. `EspError::InitializationBudget` reports exhaustion of the startup deadline or poll allowance; update downstream exhaustive error matches. A successful call records pre-epoch faults, proves a continuous monitored idle/delivery interval and exposes Quiet; failure requires external reinitialization. `EspError::Rx` now carries the adapter's `adapter::esp::RxError` (with `RxFaults`, including multiple simultaneous flags and break), not `esp_hal::uart::RxError`. Update downstream typed matches. Neither sticky flag clearance nor the physical delivery bound is established by compilation; cold boot with VM absent and persistent break remains a target control. A failed initialization/recovery requires inhibited external reinitialization. No error clear occurs during nominal reads. The UART0 console uses the bounded RX API, never clears sticky faults without a wire-idle proof, and remains inhibited on such a fault. The historical diagnostic probe is migrated in C2b; the production adapter's TX proof remains C3.

## TMC-22 C2b — diagnostic probe

The raw example uses a separate exclusive `EspProbe` owner consuming EspPort. It accepts only the existing four `ProbeFrame` patterns, does not expose a HAL handle or arbitrary-frame write, and is not an adapter for Bus. Two IOIN reads are the default; the two loopback patterns require physically disconnected TMC modules. RX uses the same bounded snapshot and non-consuming fault check, never clears sticky errors, and suppresses captured bytes on an RX fault. Legacy diagnostic TX readiness/done observations do not constitute a physical TX completion proof. Driver inhibition and external power prerequisites remain mandatory. No change to production TX or timing parameters.

Unlike EspUart, EspProbe deliberately has no initialize_rx/normalization step. A pre-existing sticky flag (for example a break with VM absent) or stale RX data prevents transmission at PRECONDITION_RX_ERROR/PRECONDITION_FAILED. The probe does not clear or retry that condition; restore the physical prerequisites and explicitly reinitialize while inhibited. EspProbe::tx_done requires a mutable borrow, as esp-hal 1.1.1 Uart::interrupts requires &mut self; this is still the legacy diagnostic observation, not a C3 physical completion proof.

## TMC-22 C3 — packet TX proof (draft)

EspUart construction now checks nominal baud against the supplied bit bounds
and rejects incompatible framing/FIFO/flow-control register readback.
New public EspError variants Configuration, StaleTx, TxUnproven and
TxNotStopped distinguish these failures; update exhaustive matches.
No changes to the generic transport API or existing profiles.

The motor adapter requires a complete validated packet, empty TX FIFO and
idle FSM, fresh cleared TX_DONE, and a single HAL submission. Enqueue
provenance requires the conservative clock bracket to be strictly shorter
than a minimum character. Nominal completion additionally requires fresh
raw TX_DONE, empty FIFO and idle FSM, with a checked guard. A late/partial/
ambiguous submission fails the exchange without replay. Cancellation
instead uses the independent maximum drain bound and fresh hardware
idle/empty proof, then the existing TMC-21 idle/delivery recovery.
The drain bound assumes continuous serializer progress and a bounded
FIFO handoff, not established by compilation. Actual clocks, MMIO order,
TX_DONE and recovery behavior remain C4 obligations. Default HAL baud
tolerance remains unchanged; no new critical section or extended budget.

### RX overflow recovery

A recorded UART RX overflow invalidates the apparent FIFO empty state: C4c-R1 observed a mismatched echo byte after DrainOnly had reported empty/clean. The adapter now selects a bounded RX-only reset handshake after cancellation and independent quiescence, or during inhibited startup normalization with a recorded overflow. The caller's original deadline and poll budgets still apply, including a fresh full recovery window after register update acknowledgement. No TX reset, HAL blocking sync, automatic retry or recovery of an active console. Only an observed overflow selects reset. New RX errors `ResetState` / `ResetClock` describe failed reset-state or timestamp checks. Failure remains fail-closed; external inhibited reinitialization is required. T06 functional target validation passed on board_1 with recorded overflow, two acknowledged updates, empty/clean and validated new transcripts with unchanged IFCNT. This result is specific to the tested hardware/configuration; the nominal full sequence is evidence from the preceding source candidate. Require VM present/stable before initialization for the qualified startup envelope; arbitrary power sequencing is not qualified. The earlier stream of NUL bytes caused loss of TMC communication persisting after MCU reset and resolving after VM interruption; this is a distinct unresolved behavior, not a proven FIFO mechanism.
