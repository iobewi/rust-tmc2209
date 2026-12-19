# TMC-22B — Detailed transaction-oriented ESP32-S3 UART design

**Design baseline; implementation and compile feasibility pending. Not a qualification result.**

Reference PR #22, branch fix/audit-esp-uart-contract, TMC-22A head `4fbc13f84aa57c45801447731471e74f1de25eab`.
Qualified main `01f2b7b1bff25fcb5114e571d1f07a05a1c95e0e`. Existing C07 candidate 8842ff5eac116c05a4a73529d8dec45a1a81ede6.
References: [TMC-22A](TMC-22-A.md), [TMC-22](TMC-22.md), [TMC-19](TMC-19.md), [TMC-20](TMC-20.md), [TMC-21](TMC-21.md). Exact esp-hal 1.1.1 and esp32s3 PAC 0.35.2 (existing locks).
No functional code or hardware changes in B-design. Scope C03/C04 jointly, complete C07 contract, preserve C09 limits.

## B1 — Design invariants and deliberate non-goals

1. A transaction is the unit of submission and validation. TX contains one complete prevalidated 4-byte read or 8-byte write request; raw echo-wiring RX contains exactly 12 or 8 bytes respectively for success. Hardware FIFOs each 128 bytes; no extra ring, DMA, ISR, FIFO enlargement, allocation or per-byte scheduler.
2. Maintain existing Bus/Uart/Transport signatures, exact prefix/length/CRC, typed response/register validation, IFCNT/readback, state/shadow invalidation and no uncertain-write auto-replay. Generic Echo::Absent remains available. Present retains its independently classified legacy capture; Transcript remains the 230400 production default. No timing-based inference of echo boundary in Transcript.
3. No nominal FIFO reset/flush, no discard of unexpected data, no silent fault-flag clear. RX faults invalidate the complete epoch even if content matches.
4. Only one owner of a motor UART's data path, no flow control, sleep, clock reconfiguration, DMA or other RX/TX/flag consumers. UART0 console logger may retain TX only; no other reader or error clearer. GPIO monitor's edge latch remains exclusive. No change to wiring, SENDDELAY, baud or recovery budgets.
5. The adapter returns Pending or explicit error rather than spin waiting for a peripheral event. MMIO and monotonic clock progress assumptions remain explicit; stuck APB hardware cannot be preempted by synchronous software. HAL initialization may use blocking register synchronization; always before any motor enable and before normal UART0 logging.
6. No new unsafe, no new dependencies in core or ESP adapter, no HAL fork unless the existing accessors prove insufficient. No claim of electrically lossless operation from simulation.

## B2 — Ownership and construction

One chip-specific wrapper (working name `EspPort<'d>`) holds the existing `HalUart<'d, Blocking>`, immutable `&'static esp_hal::uart::Info` obtained from the *same* consumed `impl Instance + 'd` before moving it into HalUart, and configured baud. Methods use `info.regs()` locally with inferred register type: no need to name the private HAL PAC reexport or introduce a PAC dependency. No exposed raw register references, HAL handle, UART number supplied separately, duplicate singleton, unchecked pointer or callback that could substitute another UART. HAL keeps its clocks, pins and guards. Private helper methods centralize status and RX handling; only the narrow bounded RX API needs to be available to firmware console/probe. Do not create a second generic UART trait.

Source confirmation: [UART source](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/src/esp_hal/uart/mod.rs.html) 2964–2982 (Instance::info), 2984–3014 (Info), 3040–3043 (regs), 1737–1746 (with_rx), 1761ff (with_tx); [lib.rs](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/src/esp_hal/lib.rs.html) shows crate-private PAC alias. Info is public but doc-hidden, unstable and version-pinned; exact compilation is an explicit gate, not inferred merely from source. If that path fails, investigate equivalent safe instance-bound access before any fork/dependency proposal.

Proposed API shape, illustrative not compiled:

    EspPort::new(peripheral, baud, tx_pin, rx_pin) -> Result<EspPort, EspError>
    EspUart::new(port, monitor, bounds) -> Result<EspUart, EspError>
    EspUart::new_with_transcript(port, monitor, bounds) -> Result<EspUart, EspError>
    EspUart::new_with_rx_visibility_min(port, monitor, bounds, visibility) -> Result<EspUart, EspError>

Use the real HAL pin traits, no user callback. Reuse existing EspUart constructors' names and arguments except that the unbound HalUart input becomes an owned EspPort. This is a deliberate source compatibility change for ESP integration only: an arbitrary preconstructed HalUart cannot be proven to match the register view. No old unchecked constructor which would leave C03 open. Default core build is unchanged. For firmware, change UART construction once per call site rather than every transaction.

Build one HAL configuration internally from baud, with 8N1, no hardware/software flow control and unchanged default clock/thresholds. No runtime configuration setters. Verify expected FIFO allocation and overflow detection enabled; reject unsupported configuration before UART traffic. C07: preserve Bus::new fixed (Timing,Echo) check; validate configured baud against Bounds rather than trusting a second independent baud argument. For nominal integer-microsecond bounds use checked integer products: master_bit_min * baud <= 1_000_000 <= timing.bit * baud. This alone checks nominal consistency, not oscillator tolerance. Candidate stricter HAL BaudrateTolerance::Exact (source 3392–3412) permits integer-truncated deviation up to 1%, i.e. calculated error strictly below 2% (not a calibrated physical 1% claim). Before selecting it verify all five profiles and document oscillator/clock and timestamp margins; keep actual clock and baud divider configuration unchanged. If selecting Exact requires a changed profile, stop for review rather than silently widen bounds. Verify readback of divider/source/core clock to the extent safely available; remaining actual oscillator assumptions stay explicit. Production 230400 remains fixed.

Affected application sites: basic, configuration, integration, motion, vibration in examples/esp32-s3/src/bin; historical raw UART probe in examples/esp32-s3/src/main.rs should use same bounded RX primitive if retaining its diagnostic path (raw probe does not gain production claim). UART0 vibration console uses EspPort with RX-only methods; preserve initial UART0/1 setup order and existing log output. Never use a motor UART's status view to process console.

## B3 — Minimal hardware operations and RX state

One bounded RX primitive using named read/write-clear fields of the exact PAC accessed through Info::regs. HAL uses equivalent fields in its UART source 3177–3227, 3590–3635. No direct arbitrary-byte PAC TX write (HAL uses an unsafe bitfield internally).

- rx_status: read raw INT_RAW (RX overflow, framing, glitch, parity, break); read STATUS.RXFIFO_CNT. RX timeout and watermark are not fatal, not boundary signals; never confuse FIFO-full threshold with overflow. No clearing while observing. Keep overflow detection enabled (TRM CONF1.DIS_RX_DAT_OVF). If hardware suppresses corrupted bytes, still fail on sticky flags.
- read_clean_snapshot(buffer): sample errors first; if any, return explicit error before consuming. Snapshot count, reject impossible count >128; take min(count, buffer.len(), 128); read exactly that many FIFO entries (single reader, no FIFO reset). Recheck sticky errors after reads, even when count=0 or buffer empty. If fault, return error; buffer is unpublishable regardless of bytes already copied. No wait for RX bytes, no read when count=0, no read_buffered/check_for_rx_errors behind this helper. On clean return, report count. Never clear fatal flags in this method. No polling loops except fixed-count FIFO reads.
- pending_or_fault: inspect flags and count, no consumption; use for fresh-arm rejection and motion abort. Recheck faults after count; nominal read path also rechecks before every publication/final boundary. A fault after successful observation is attributed to current or next epoch by the unchanged delivery boundary and fresh-arm checks; no absolute claim about asynchronous future hardware events.
- discard_snapshot: recovery/inhibited console only; read min(count,128), no wait, do not treat discarded bytes as accepted data. Permit drainage despite latched fault, record fault before destruction. Error bits remain sticky until recovery closure. If count is impossible or RX stops progressing, return error/out-of-budget. Never loop until empty inside the adapter.

Keep existing fixed [u8;9] classified capture and [u8;13] transcript supplied by Transport. Classified RX's small read slice does not mean all additional FIFO bytes are errors at this moment; legacy tail validation remains separate. Transcript's 13th byte is sentinel overflow; Transport rejects wrong exact count even if 9–12 bytes on a write. No second software RX queue. For arm_rx, inspect stale count and error status without consuming; require Quiet, no active TX, monitor high and prior external/recovered quiescence. Stale data is explicit failure, not silently discarded.

Use named typed errors (exact enum names to be finalized in C): keep existing EspError::Rx(RxError) for compatible single flags where useful, or private/stable fault mask reporting multiple flags; explicit Break, impossible FIFO count, TX state/provenance and config errors. Distinguish invalid transaction, recoverable RX fault and TX completion unproven; do not convert overflow to a successful empty observation. Fatal evidence must be recorded before clearing. No extra heap or logging inside adapter.

## B4 — TX submission and completion contract

### B4.1 Submit once

Prevalidate Request as today (length, CRC, address, direction). Only Armed, no pending previous request. Require TX FIFO empty and idle evidence inherited from previous clean/recovered epoch (initial external quiescence plus fresh status), rather than merely write_ready. Unexpected occupancy/active serializer means stale TX, fail before write. Clear old TxDone and check it did not persist; no other consumer can clear it. Mark possible physical effects before HAL write. Existing source confirms HAL write checks capacity then emits sequential bytes; in an empty 128-byte FIFO with one writer, at most eight writes cannot enter its full-wait loop under the operating envelope. Use one HAL write, require complete returned count; no software refill. Partial positive count is an error, never a successful partial result to Transport (its generic write_all may otherwise retry the remainder). Unexpected zero/invalid count or HAL error never establishes zero physical effects in this path. Preserve generic Bus conservative attempted flag.

### B4.2 Prove full-enqueue event provenance, not byte timing

TRM TX_DONE describes completion of queued hardware data, not a software frame identifier. HAL's flush_last_byte source 856–864 explicitly notes a transient idle at the final byte FIFO-to-FSM handoff. Neither FIFO zero nor a single idle FSM sample is enough. Never use blocking flush.

Preferred minimal proof for C: bracket only the single HAL enqueue with the existing monotonic clock. Let S be before first possible enqueue, F after last possible enqueue; clock observations are conservative, checked, and include rounding/preemption. Require U(F-S) < 10 * master_bit_min (8N1 minimum character duration) to prove no queued character could complete before full loading, *conditional on the existing bit minimum and hardware TxDone semantics*. For integer microsecond truncated observations, use at least one tick of quantization in the conservative upper duration, plus any established clock uncertainty. Strict checked comparison; equality fails. No new per-byte instrumentation or separate user timing parameter. If no preemption, enqueue is only 4/8 MMIO writes. Do not force a critical section in first implementation; assess observed failures first. If required, justify interrupt masking scope/all preemption contexts, not an unconditional or unbounded lock. This sufficient condition is intentionally conservative, not the TMC2209 protocol's required packet spacing; reject late enqueue when no stronger provenance exists, rather than claim incorrect frame completion.

| Baud | Existing master_bit_min (us) | One-character lower bound (us) |
| ---: | ---: | ---: |
| 19200 | 50 | 500 |
| 57600 | 17 | 170 |
| 115200 | 8 | 80 |
| 230400 | 4 | 40 |
| 460800 | 2 | 20 |

The physical protocol limit is 63 bit periods between starts of adjacent bytes (datasheet pp.18–19); this proof targets the *event's association with the full submission*, not echo capture. No new narrow RX deadline. A different simpler hardware proof is welcome if demonstrated. Do not use 230400 success to assert 460800 performance. Barrier/clock/MMIO ordering must be checked on target; clock regression/overflow fails closed.

### B4.3 Complete and cancel

Represent TX proof independently of transaction phase using existing active_tx/end fields refactored as needed into exactly one state: Idle(last_end), Pending(end observation optional) or Unproven. No duplicate truth flags.

- Pending established only when a positive accepted prefix has the provenance proof. Full positive count permits nominal Sending; short positive count enters Failed but still allows waiting for completion of known prefix in cancellation.
- poll_end on Pending: sample fresh TxDone (latched since preflight); corroborate TXFIFO_CNT==0 and FSM idle without relying on FSM alone. Keep existing conservative tx_guard after observing event, recheck status before returning Complete, checked timestamp <= current tick. If contradictory hardware state, wait/fail within existing budget, never publish early. Genuine TxDone may already be high by first poll; do not clear blindly after write. No new submit until complete.
- Slow/preempted enqueue, failed clock, stale/intermediate TxDone not provably assigned, unexpected HAL count/error: Unproven; never nominal completion or a guessed end timestamp. If proven no TX accepted in preflight, cancellation can return fresh now (core's own attempted tracking remains conservative). If accepted prefix proof remains valid, cancellation completes normally. If Unproven, first implementation returns explicit TX completion unproven and Bus::recover latches Faulted, requiring external reinitialization with inhibited motion; do not invent independent completion proof or increase budget. This is a narrower recovery case than ordinary missing-response recovery; test and document it. A later safe independent drain proof may make Unproven recoverable, but requires evidence that FIFO/serializer cannot transiently appear idle and that no late TX remains, not a delay alone.
- Cancellation never queues new bytes. TMC-21 recovery reanchors end at current time after known TX stop; Bus::recover retains that fresh idle/delivery interval and requires new bootstrap, no auto replay.

## B5 — Collect and close a transaction

Keep Bus -> Transport -> adapter sequence unchanged: arm, one write, complete TX, derive windows, collect Transcript. The adapter only knows complete raw byte stream and error/idle evidence. Legacy Present retains its existing timestamped capture; swap the underlying RX primitive without changing cutoff semantics. Do not use separate transcript interpretation in the ESP adapter, and do not conflate early FIFO readiness with completed response.

For Transcript each poll uses current try_idle and read_clean_snapshot into remaining sentinel capacity. Return Pending until proven idle interval and final delivery boundary are met; establish reached before the final clean, empty observation. A final error recheck is mandatory even for empty snapshot. No early publication on count=8/12 or RX_TIMEOUT. Keep existing checked guard values and GPIO latch. In particular late activity, missing/extra bytes, overflow, or error after an otherwise matching transcript must fail. Reset *software* transcript metadata only after clean closure or explicit recovery.

## B6 — RX recovery (no nominal reset, no blocking recovery)

Existing Bus::recover: cancel -> new guard -> idle -> drain. Retain the separate recovery budget. Only Cancelled with TX known stopped may drain. Wait for continuous idle over existing interval and delivery boundary; never use idle state from a former transaction. While waiting, bounded discard may occur only under cancelled state; simplest implementation retains existing order (idle then drain). An overflow is an invalid epoch, not necessarily a peripheral requiring reset.

Candidate no-reset recovery:
1. After known TX stop and proven new idle, capture initial raw RX faults, drain only count-limited snapshots in cancellation. Return Pending after a nonempty snapshot; no unbounded discard.
2. After boundary, require empty FIFO with no RX in flight under existing L and wire monitor proof. Keep monitor armed; require no new edge/low or loss of monitor after proof through clear/check. Clear recorded RX fault flags only by named W1C while quiescent; no TX flag clear. If new/unexpected fault appears, fail recovery (never clear in a loop to force success). Check count, all RX error flags and monitor again before Quiet. Same-bit error concurrent with W1C is not proven absent by count alone; rely on continuous observed wire quiet within existing digital envelope and unchanged RX delivery bound, or fail closed. No clearing while ordinary data is arriving.
3. If overflow cannot be recovered by drainage and clear on target (source docs do not prove this for all silicon), stop, retain Faulted. Only if actually necessary consider bounded FIFO reset state: assert reset -> request register update -> poll update across calls -> deassert/update/poll; finite existing recovery budget, no new busy wait. Revalidate RX/TX/monitor state after reset; never reuse an old idle proof across configuration changes. Reset failure permanently faults. Implement reset only after demonstrated need, not preemptively.

No normal use of HAL read_buffered, check_for_rx_errors, flush, apply_config, FIFO reset or synchronization spin in active UART adapter/console paths. HAL startup is isolated before any motor enable. Document unresolved hardware stall/clock assumptions rather than promise recovery from arbitrary silicon faults.

## B7 — Console RX and motion discipline

UART0 logger retains current TX ownership. EspPort console mode exposes only bounded RX status/snapshot/drain, not any reset of TX or peripheral shared memory. check_abort while a motor may be enabled: non-consuming RX pending-or-fault. Any byte or sticky error causes abort (same behavior as previous any-byte abort, including STOP). It must return promptly to existing motor-inhibition-first cleanup, not clear/reset/parse during motion. If no activity/fault, continue.

When motors inhibited, wait_for_command drains bounded stale content and proves clean state before a new nonce; any RX fault invalidates command/nonce immediately. No command construction from discarded bytes, no clearing and continuing parsing same nonce. A fault requires explicit clean recovery or a new command gate/reinitialization; if cannot establish quiet, stay inhibited. Retain existing command syntax and poll limits, no new motion functionality or UART0 logger changes. Historical raw probe remains diagnostic only.

## B8 — Implementation partition and executable acceptance

C phase tasks, in order (same PR):
C1. Compile-only feasibility probe or first small patch for Info::regs access, no extra PAC dependency, exact ESP HAL/PAC locks, typed pins and named raw status/clear fields. Prove matching UART0/1 (and UART2 if public Instance constructor allows it) through consumed token; no hardcoded alias. Validate wrapper and no new unsafe. If the private returned type cannot be used, investigate safe alternative or stop and report. Do not retain non-bounded legacy fallback.
C2. Implement bounded RX helper and mockable pure decisions using small local functions/enums, not a second public generic transport. Apply to all adapter RX entry points, console and diagnostic probe; demonstrate sticky error ordering, no reset waits, bounded recovery. No HAL reconfiguration in active paths.
C3. Implement TX preflight/full count/provenance/completion/cancel state; adapt constructors and five feature profiles. Preserve C07 and no core changes except if a demonstrated contract defect requires a separately reviewed minimal correction. Keep existing core regression set.
C4. Run software qualification and prepare targeted inhibited IDLab only after reviewed candidate. Do not claim physical guarantee from source/model tests.

| Test | Required oracle |
| --- | --- |
| A01 | Count-limited read: 0, 1, 8, 12, 13, 128; no FIFO underflow; exact ordered bytes |
| A02 | Overflow before first status, between status/count, during read, before final empty publication; error, no accepted transcript; flags cannot vanish via nominal clearing |
| A03 | Frame/glitch/parity/break and combined faults: explicit reject; RX timeout/watermark alone not error or boundary |
| A04 | Stuck-update injection if reset path implemented; else prove zero runtime reset/update calls, mark hardware synchronization fault outside selected runtime path. Every poll returns |
| A05 | Drain 128 bounded, continuous flood/late activity/new errors fail closed, clean overflow recovery on target or explicit Faulted; no stale bytes leak to next epoch |
| A06 | UART0 STOP/raw overflow during active motion triggers local inhibit path before reset/log/parse; invalidated nonce cannot start motion; logger TX unaffected |
| B01 | 4/8 byte HAL call exactly once, valid early/late final TxDone; no response accepted before full completion |
| B02 | Nonempty TX preflight -> zero HAL calls; partial positive -> error, do not retry suffix; zero/impossible result -> conservative failure |
| B03 | Inject preemption, quantization and clock regression at enqueue boundaries; equality or greater than proof limit fails closed; no extra RX capture window |
| B04 | Stale TxDone, intermediate event, FIFO zero with transient idle FSM, real event already set by first poll; no false Complete |
| B05–B07 | Cancel no bytes/known prefix/full TX/unproven state; fresh recovery; ordinary absent response recovers; unproven TX faults; no uncertain-write replay or additional transmission |
| C01–C03 | Fixed profile correct, wrong Echo/Timing, mismatched baud, unsupported mode/config reject before TX; generic Absent still usable |
| D01–D05 | 19200, 57600, 115200, 230400, 460800 software regression; production profile 230400; no changed thresholds without review |

Fakes must include independent FIFO/event scheduling and raw error latch behavior, not blindly mirror driver's assumptions. Reproducer must fail pre-change and pass after for real regressions where applicable. Existing 128 cases + C07 case + new cases. Required commands: git diff --check; tree/format/strict clippy/debug/release; RISC-V check and build; rustdoc warnings; examples stable format, Espressif Rust 1.97.0.0 strict release clippy/build all bins, nine prior configurations. Record exact SHA, toolchain and outputs. No retest of unrelated motion/endurance without justification.

## B9 — Evidence boundary / readiness

Source audit and design complete at this revision. Exact target compilation feasibility **not executed**: current workspace has no cargo/rustc/rustup or Xtensa toolchain; GitHub connection provides repository access, existing CI only qualifies core/default RISC-V, not Xtensa adapter. Do not label B compile gate PASS until real toolchain results; C1 must be first and no runtime edits outside Draft until that gate. C03/C04 remain open until tests and independent review, C07 regression retained. No bench access, flash, physical instrumentation or motor movement; no analyzer prerequisite solely for merge. If B proof fails, propose the smallest correction and return for review. PR stays Draft; no merge or TMC-23.
