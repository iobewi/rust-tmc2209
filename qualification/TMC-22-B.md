# TMC-22B — Detailed transaction-oriented ESP32-S3 UART design

**B-R1 — design revised after independent review of `09cebcc5007dad1bdef8920e36b322d4b8387a58`. C1 API probe reported successful; integrated implementation and qualification pending.**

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

Source confirmation: [UART source](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/src/esp_hal/uart/mod.rs.html) 2964–2982 (Instance::info), 2984–3014 (Info), 3040–3043 (regs), 1737–1746 (with_rx), 1761ff (with_tx); [lib.rs](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/src/esp_hal/lib.rs.html) shows crate-private PAC alias. Info is public but doc-hidden, unstable and version-pinned; the exact API feasibility probe is reported successful in B9; integrated wrapper compilation remains a gate. If that path fails, investigate equivalent safe instance-bound access before any fork/dependency proposal.

Proposed API shape, illustrative not compiled:

    EspPort::new(peripheral, baud, tx_pin, rx_pin) -> Result<EspPort, EspError>
    EspUart::new(port, monitor, bounds) -> Result<EspUart, EspError>
    EspUart::new_with_transcript(port, monitor, bounds) -> Result<EspUart, EspError>
    EspUart::new_with_rx_visibility_min(port, monitor, bounds, visibility) -> Result<EspUart, EspError>

Use the real HAL pin traits, no user callback. Reuse existing EspUart constructors' names and arguments except that the unbound HalUart input becomes an owned EspPort. This is a deliberate public source compatibility change for the `esp32s3` feature (document in migration/release notes, as for Transport::now in TMC-21): an arbitrary preconstructed HalUart cannot be proven to match the register view. No old unchecked constructor which would leave C03 open. Default core build is unchanged. For firmware, change UART construction once per call site rather than every transaction.

Build one HAL configuration internally from baud, with 8N1, no hardware/software flow control and unchanged default clock/thresholds. No runtime configuration setters. Verify expected FIFO allocation and overflow detection enabled; reject unsupported configuration before UART traffic. C07: preserve Bus::new fixed (Timing,Echo) check; validate configured baud against Bounds rather than trusting a second independent baud argument. For nominal integer-microsecond bounds use checked integer products: master_bit_min * baud <= 1_000_000 <= timing.bit * baud. This alone checks nominal consistency, not oscillator tolerance. Candidate stricter HAL BaudrateTolerance::Exact (source 3392–3412) permits integer-truncated deviation up to 1%, i.e. calculated error strictly below 2% (not a calibrated physical 1% claim). Before selecting it verify all five profiles and document oscillator/clock and timestamp margins; keep actual clock and baud divider configuration unchanged. If selecting Exact requires a changed profile, stop for review rather than silently widen bounds. Verify readback of divider/source/core clock to the extent safely available; remaining actual oscillator assumptions stay explicit. Production 230400 remains fixed.

Affected application sites: basic, configuration, integration, motion, vibration in examples/esp32-s3/src/bin; historical raw UART probe in examples/esp32-s3/src/main.rs should use same bounded RX primitive if retaining its diagnostic path (raw probe does not gain production claim). UART0 vibration console uses EspPort with RX-only methods; preserve initial UART0/1 setup order and existing log output. Anchor the order in a call-site comment: esp-println with its UART feature writes directly to UART0 TX FIFO, while Uart::new reconfigures UART0. C1/C4 review and console smoke test must verify no reconfiguration after normal logging starts. Never use a motor UART's status view to process console.

## B3 — Minimal hardware operations and RX state

One bounded RX primitive using named read/write-clear fields of the exact PAC accessed through Info::regs. HAL uses equivalent fields in its UART source 3177–3227, 3590–3635. No direct arbitrary-byte PAC TX write (HAL uses an unsafe bitfield internally).

- rx_status: read raw INT_RAW (RX overflow, framing, glitch, parity, break); read STATUS.RXFIFO_CNT. RX timeout and watermark are not fatal, not boundary signals; never confuse FIFO-full threshold with overflow. No clearing while observing. Keep overflow detection enabled (TRM CONF1.DIS_RX_DAT_OVF). If hardware suppresses corrupted bytes, still fail on sticky flags.
- read_clean_snapshot(buffer): sample errors first; if any, return explicit error before consuming. Snapshot count, reject impossible count >128; take min(count, buffer.len(), 128); read exactly that many FIFO entries (single reader, no FIFO reset). Recheck sticky errors after reads, even when count=0 or buffer empty. If fault, return error; buffer is unpublishable regardless of bytes already copied. No wait for RX bytes, no read when count=0, no read_buffered/check_for_rx_errors behind this helper. On clean return, report count. Never clear fatal flags in this method. No polling loops except fixed-count FIFO reads.
- pending_or_fault: inspect flags and count, no consumption; use for fresh-arm rejection and motion abort. Recheck faults after count; nominal read path also rechecks before every publication/final boundary. A fault after successful observation is attributed to current or next epoch by the unchanged delivery boundary and fresh-arm checks; no absolute claim about asynchronous future hardware events.
- discard_snapshot: recovery/inhibited console only; read min(count,128), no wait, do not treat discarded bytes as accepted data. Permit drainage despite latched fault, record fault before destruction. Error bits remain sticky until recovery closure. If count is impossible or RX stops progressing, return error/out-of-budget. Never loop until empty inside the adapter.

Keep existing fixed [u8;9] classified capture and [u8;13] transcript supplied by Transport. Classified RX's small read slice does not mean all additional FIFO bytes are errors at this moment; legacy tail validation remains separate. Transcript's 13th byte is sentinel overflow; Transport rejects wrong exact count even if 9–12 bytes on a write. No second software RX queue. For arm_rx, inspect stale count and error status without consuming; require Quiet, no active TX, monitor high and prior external/recovered quiescence. Stale data is explicit failure, not silently discarded.

### One-time initial normalization (before first arm)

Construction does not imply Quiet. With motor outputs inhibited, power/configuration established and no competing data-path owner, start in an uninitialized RX epoch. Use an explicit bounded initialization step before first arm (existing application/recovery budget, no new arbitrary delay), not an implicit clear inside arm_rx. Verify local TX idle/empty and the initial external-quiescence prerequisite; establish a fresh continuous motor-wire idle observation and existing delivery boundary L. Record boot RX faults, including a possible break while VM is absent. Drain stale RX by bounded snapshots, then clear the recorded RX flags once by named W1C while quiescent; recheck all flags, count and continuous monitor before exposing Quiet. A new fault, edge, low level or persistent flag prevents readiness; never loop clearing sticky evidence into success. TX_DONE remains subject to TX preflight. If startup cannot establish clean readiness within budget, stay inhibited and report initialization failure. No normalization on subsequent arms. Console initialization uses its own RX ownership and inhibited command gate; never reset logger TX. Break remains fatal in an armed or active RX epoch and aborts active motion, not while classifying recorded pre-epoch boot evidence.

Use named typed errors (exact enum names to be finalized in C): keep existing EspError::Rx(RxError) for compatible single flags where useful, or private/stable fault mask reporting multiple flags; explicit Break, impossible FIFO count, TX state/provenance and config errors. Distinguish invalid transaction, recoverable RX fault and TX completion unproven; do not convert overflow to a successful empty observation. Fatal evidence must be recorded before clearing. No extra heap or logging inside adapter.

## B4 — TX submission and completion contract

### B4.1 Submit once

Prevalidate Request as today (length, CRC, address, direction). Only Armed, no pending previous request. Require TX FIFO empty and idle evidence inherited from previous clean/recovered epoch (initial external quiescence plus fresh status), rather than merely write_ready. Unexpected occupancy/active serializer means stale TX, fail before write. Clear old TxDone and check it did not persist; no other consumer can clear it. Mark possible physical effects before HAL write. Existing source confirms HAL write checks capacity then emits sequential bytes; in an empty 128-byte FIFO with one writer, at most eight writes cannot enter its full-wait loop under the operating envelope. Use one HAL write, require complete returned count; no software refill. Partial positive count is an error, never a successful partial result to Transport (its generic write_all may otherwise retry the remainder). Unexpected zero/invalid count or HAL error never establishes zero physical effects in this path. Preserve generic Bus conservative attempted flag.

### B4.2 Prove full-enqueue event provenance, not byte timing

TRM TX_DONE describes completion of queued hardware data, not a software frame identifier. HAL's flush_last_byte source 856–864 explicitly notes a transient idle at the final byte FIFO-to-FSM handoff. Neither FIFO zero nor a single idle FSM sample is enough. Never use blocking flush.

Preferred minimal proof for C: bracket only the single HAL enqueue with the existing monotonic clock. Let S be before first possible enqueue, F after last possible enqueue; clock observations are conservative, checked, and include rounding/preemption. Require U(F-S) < 10 * master_bit_min (8N1 minimum character duration) to prove no queued character could complete before full loading, *conditional on the existing bit minimum and hardware TxDone semantics*. For integer microsecond truncated observations, use at least one tick of quantization in the conservative upper duration, plus any established clock uncertainty. Strict checked comparison; equality fails. No new per-byte instrumentation or separate user timing parameter. If no preemption, enqueue is only 4/8 MMIO writes. Do not require a critical section for correctness: B4.3 independently recovers after lost provenance. In C4 measure the distribution and maximum observed conservative F-S for both frame sizes under representative load at 230400; record sample count, clock granularity, preemption contexts and counts crossing the proof limit. Exercise long preemption deterministically in the model; do not rely on rare target events. Additional 460800 target data are optional, not inferred from 230400. If results justify masking for availability, review a short bounded critical section around only the enqueue bracket, including all relevant interrupt/preemption contexts; no unconditional or unbounded lock. Measured maxima are not universal worst-case proofs. This sufficient condition is intentionally conservative, not the TMC2209 protocol's required packet spacing; reject late enqueue when no stronger provenance exists, rather than claim incorrect frame completion.

| Baud | Existing master_bit_min (us) | One-character lower bound (us) |
| ---: | ---: | ---: |
| 19200 | 50 | 500 |
| 57600 | 17 | 170 |
| 115200 | 8 | 80 |
| 230400 | 4 | 40 |
| 460800 | 2 | 20 |

The physical protocol limit is 63 bit periods between starts of adjacent bytes (datasheet pp.18–19); this proof targets the *event's association with the full submission*, not echo capture. No new narrow RX deadline. A different simpler hardware proof is welcome if demonstrated. Do not use 230400 success to assert 460800 performance. Barrier/clock/MMIO ordering must be checked on target; clock regression/overflow fails closed.

### B4.3 Complete and cancel

Represent TX proof independently of transaction phase using existing active_tx/end fields refactored as needed into exactly one state: Idle(last_end), Pending(F, n, end observation optional) or Unproven(last possible enqueue upper bound F, maximum possibly accepted byte count n), with an explicit irrecoverable condition if these bounds cannot be established. No duplicate truth flags.

- Pending established only when a positive accepted prefix has the provenance proof. Full positive count permits nominal Sending; short positive count enters Failed but still allows waiting for completion of known prefix in cancellation.
- poll_end on Pending: sample fresh TxDone (latched since preflight); corroborate TXFIFO_CNT==0 and FSM idle without relying on FSM alone. Keep existing conservative tx_guard after observing event, recheck status before returning Complete, checked timestamp <= current tick. If contradictory hardware state, wait/fail within existing budget, never publish early. Genuine TxDone may already be high by first poll; do not clear blindly after write. No new submit until complete.
- Slow/preempted enqueue, intermediate/unassignable TxDone, unexpected HAL count/error: fail the exchange, never nominal Complete. If no TX was attempted, cancel with fresh now. If a valid accepted-prefix event proof survives, cancellation may complete normally. Retain F and n also in Pending so a missing or contradictory final event can use the independent cancellation proof after nominal failure. Otherwise retain Unproven and independently prove TX stopped; loss of provenance is not itself a permanent bus fault.

Independent cancellation proof (supersedes original B4.3):
1. F is the conservative upper bound on the last possible FIFO enqueue, obtained after the single HAL write returns, including quantization and established clock/MMIO uncertainty. There are no later writers/refills, flow control, sleep or clock changes. n is the known accepted count if reliable, otherwise the complete prevalidated request size (4 or 8), including zero/impossible results or HAL error where effects cannot be excluded. Retain the bound even on error. If clock progress/order or F cannot be established, fail closed.
2. Compute with checked arithmetic D = F + n * 10 * bit + bit + tx_guard, using the existing maximum bit duration from Timing. The extra bit covers the FIFO-to-serializer handoff in the proposed operating envelope; the guard is unchanged. At 230400 with bit=5 us this is 205 us + tx_guard for n=4 or 405 us + tx_guard for n=8 beyond F. This proof assumes the configured UART can drain queued 8N1 bytes continuously without extra stalls or inter-character gaps beyond the stated handoff allowance. Justify that bound from exact hardware/configuration and exercise it on the target in C4; it is not a measured universal physical guarantee. If the bound cannot be justified, stop for review rather than silently accepting a guessed delay.
3. Before D return Pending; after D sample TXFIFO_CNT==0 and idle FSM, with fresh checked clock/status. Do not rely on stale/intermediate TxDone or a single early idle observation. Only the conjunction of the justified conservative bound, exclusive ownership and current hardware observations permits cancellation completion; if FIFO is nonempty or FSM remains active at/after D, clock fails, state is inconsistent or the existing recovery budget expires, fail closed. No budget increase; no blocking waits.
4. Return a fresh cancellation anchor (current time, not an invented actual last-stop-bit timestamp). TMC-21 recovery establishes a new idle/delivery interval and requires new bootstrap; failed exchange is never promoted to success. No replay or suffix transmission in any path.

The conservative bound is a recovery proof, not a new nominal packet acceptance deadline or an echo/response classification rule. Preemption alone must not permanently fault a bus which meets this proof.

## B5 — Collect and close a transaction

Keep Bus -> Transport -> adapter sequence unchanged: arm, one write, complete TX, derive windows, collect Transcript. The adapter only knows complete raw byte stream and error/idle evidence. Legacy Present retains its existing timestamped capture; swap the underlying RX primitive without changing cutoff semantics. Do not use separate transcript interpretation in the ESP adapter, and do not conflate early FIFO readiness with completed response.

For Transcript each poll uses current try_idle and read_clean_snapshot into remaining sentinel capacity. Return Pending until proven idle interval and final delivery boundary are met; establish reached before the final clean, empty observation. A final error recheck is mandatory even for empty snapshot. No early publication on count=8/12 or RX_TIMEOUT. Keep existing checked guard values and GPIO latch. In particular late activity, missing/extra bytes, overflow, or error after an otherwise matching transcript must fail. Reset *software* transcript metadata only after clean closure or explicit recovery.

## B6 — RX recovery (no nominal reset, no blocking recovery)

Existing Bus::recover: cancel -> new guard -> idle -> drain. Retain the separate recovery budget. Only Cancelled with TX known stopped may drain. Wait for continuous idle over existing interval and delivery boundary; never use idle state from a former transaction. While waiting, bounded discard may occur only under cancelled state; simplest implementation retains existing order (idle then drain). An overflow is an invalid epoch, not necessarily a peripheral requiring reset.

Candidate no-reset recovery:
1. After known TX stop and proven new idle, capture initial raw RX faults, drain only count-limited snapshots in cancellation. Return Pending after a nonempty snapshot; no unbounded discard.
2. After boundary, require empty FIFO with no RX in flight under existing L and wire monitor proof. Keep monitor armed; require no new edge/low or loss of monitor after proof through clear/check. Clear recorded RX fault flags only by named W1C while quiescent; no TX flag clear. If new/unexpected fault appears, fail recovery (never clear in a loop to force success). Check count, all RX error flags and monitor again before Quiet. Same-bit error concurrent with W1C is not proven absent by count alone; rely on continuous observed wire quiet within existing digital envelope and unchanged RX delivery bound, or fail closed. No clearing while ordinary data is arriving.
3. Select DrainOnly first; A05 must demonstrate clean overflow recovery on target, not merely a Faulted result. The HAL's unconditional reset does not prove that drainage is insufficient. If A05 demonstrates reset is necessary, select ResetAfterOverflow explicitly in the reviewed candidate and rerun A05. Do not silently switch contracts at runtime; normal RX never resets.

### B6.1 — Bounded optional RX-only reset machine

Specify now, leave disabled in production unless A05 establishes need. It runs only in cancellation with TX proven stopped (or inhibited console recovery with any shared-register/TX effects excluded), recorded overflow, and original recovery deadline. At each call check clock, budget, state and monitor; at most one fixed register action/status poll or bounded drain snapshot per call. No HAL sync_regs or waiting loop.

| State | Action / transition |
| --- | --- |
| CheckUpdate | Verify preexisting ID.REG_UPDATE clear; pending update is not ours, fail closed if not resolved within existing budget. Verify RX-only scope and fresh idle. |
| Assert | Assert RX FIFO reset via named field; no TX reset. |
| RequestAssertUpdate | Request register update. |
| PollAssert | Read ID.REG_UPDATE once per call; Pending until clear, then Deassert. |
| Deassert | Release RX FIFO reset. |
| RequestReleaseUpdate | Request register update. |
| PollRelease | Read ID.REG_UPDATE once per call; Pending until clear, then Requalify. |
| Requalify | New idle/delivery proof from reset completion, not the pre-reset proof; bounded drain/status check; record and clear only eligible faults once under continuous observed quiescence. |
| Quiet / Faulted | Quiet only after FIFO empty, TX still idle, flags clean and monitor valid. Any stuck update, unexpected traffic/error, clock failure or budget expiry fails closed, no new TX or motion; external inhibited reinitialization if necessary. |

Preserve continuous monitor evidence through reset or require new proof within the same budget; never assume reset erases on-wire activity. No reset in an active transaction or while checking console abort. C1 must compile the named reset/update writes if this path is selected; model both stuck edges regardless of selection. UART0 reset is prohibited if it cannot be proven isolated from logger TX; keep inhibited if bounded drainage cannot recover.

No normal use of HAL read_buffered, check_for_rx_errors, flush, apply_config, FIFO reset or synchronization spin in active UART adapter/console paths. HAL startup is isolated before any motor enable. Document unresolved hardware stall/clock assumptions rather than promise recovery from arbitrary silicon faults.

## B7 — Console RX and motion discipline

UART0 logger retains current TX ownership. EspPort console mode exposes only bounded RX status/snapshot/drain, not any reset of TX or peripheral shared memory. check_abort while a motor may be enabled: non-consuming RX pending-or-fault. Any byte or sticky error causes abort (same behavior as previous any-byte abort, including STOP, plus explicit break rejection). It must return promptly to existing motor-inhibition-first cleanup, not clear/reset/parse during motion. If no activity/fault, continue.

When motors inhibited, wait_for_command drains bounded stale content and proves clean state before a new nonce; any RX fault invalidates command/nonce immediately. No command construction from discarded bytes, no clearing and continuing parsing same nonce. A fault requires explicit clean recovery or a new command gate/reinitialization; if cannot establish quiet, stay inhibited. Retain existing command syntax and poll limits, no new motion functionality or UART0 logger changes. Historical raw probe remains diagnostic only.

## B8 — Implementation partition and executable acceptance

C phase tasks, in order (same PR):
C1. Integrate and compile instance-bound wrapper against exact pins, HAL/PAC locks, all supported UART instances and named RX/status/W1C fields; independent feasibility probe already reported (B9). No extra dependency or unsafe. Record actual integrated candidate outputs. If the safe API fails, stop for review; no unbounded fallback.
C2. Implement bounded RX, startup normalization and recovery/console paths; model optional reset machine now, select runtime mode only on A05 evidence.
C3. Implement TX preflight/count/provenance/completion/cancel state; adapt constructors and five feature profiles. Preserve C07 and no core changes except separately reviewed demonstrated contract defect.
C4. Software regression plus targeted inhibited IDLab qualification after approval. Record enqueue statistics, recovery bound assumptions and target behavior, not physical guarantees.

Evidence classes: M = deterministic software model/oracle; T = functional target observation (230400 reference); N = physical/instrumental aspect not covered under TMC-21. M and T are complementary, not interchangeable; N never excuses a functional failure. All cases below are pending until executed on the revised candidate.

| Test | Required oracle | Required proof |
| --- | --- | --- |
| A01 | Count-limited 0,1,8,12,13,128; exact order/no underflow | M independent FIFO; T nominal packets and full snapshot in injector |
| A02 | Overflow before status, between status/count, during read, final empty; no publication/nominal clear | M deterministic interleavings |
| A03 | Frame/glitch/parity/break/combined reject; timeout/watermark not boundary; boot sticky flag normalization once, later break rejects | M; T VM power-up/clean first arm and observed flags |
| A04 | Stuck update at both reset edges, every poll finite; DrainOnly production path performs zero resets/updates | M plus static call-path review; physical stuck-update not required (N) |
| A05 | Bounded drainage of 128, continuous flood/late/new errors reject; real overflow recovers with selected mode, no leaked stale bytes | M faults/schedules; T injector below |
| A06 | STOP/raw overflow inhibits before reset/log/parse; nonce invalidated, logger TX unaffected | M ordering; T inhibited console drill below; physical motor/edge timing N |
| B01 | 4/8 byte HAL call once; early/late valid final TxDone; no premature success | M; T nominal read/write and IFCNT |
| B02 | Nonempty preflight zero writes; partial/zero/invalid return no suffix replay | M |
| B03 | Preemption, quantization, equality, clock regression; fail exchange, recover if B4.3 proves stop | M deterministic; T enqueue bracket statistics |
| B04 | Stale/intermediate TxDone, transient FIFO=0/FSM idle, valid final event already set; no false Complete | M event scheduling; T historical evidence only supplementary; precise wire/event semantics N |
| B05 | Cancel preflight no TX/known prefix/full TX; fresh anchor and no replay | M; T ordinary recovery |
| B06 | Unproven with bound: before D Pending; after D empty/idle recovers; nonempty/active/invalid clock or expired budget faults | M all boundaries; T feasible controlled delayed enqueue and status observations |
| B07 | Missing response recovers; uncertain write not replayed; fresh bootstrap | M; T firmware emission count and IFCNT/readback, physical capture N |
| C01 | Fixed profile correct; wrong Echo rejected before TX; generic Absent retained | M integration |
| C02 | Wrong Timing rejected before TX | M integration |
| C03 | Mismatched configured baud, mode/config rejected; valid five profiles | M configuration and C1 build; T 230400 readback where available; oscillator calibration N |
| D01 | 19200 software profile regression | M/build |
| D02 | 57600 software profile regression | M/build |
| D03 | 115200 software profile regression | M/build |
| D04 | 230400 production profile regression | M/build and T functional |
| D05 | 460800 experimental software profile regression | M/build; target performance not required (N) |

A05 target procedure (qualification-only, not a production API): both drivers ENN high and STEP inactive; obtain clean idle and baseline IFCNT on both nodes using read-only requests. Use exclusive test injector to send at least 129 zero bytes (0x00) without consuming RX, via finitely bounded batches with TX progress checks and no competing Bus writer. The intact echo contains no 0x05 sync byte and cannot constitute a valid TMC datagram; do not claim corruption is physically impossible. Require actual raw RX overflow latch, not inferred from sent count. Enter the reviewed cancellation/recovery path with TX stop proven; verify empty/clean and a fresh successful read, IFCNT unchanged on both nodes (account for any separately known bootstrap writes). Record count, raw flags, selected mode, bounds, recovery transitions and results. If DrainOnly fails under clean post-injection conditions, evaluate ResetAfterOverflow, explicitly select and rerun the case. No hardware run now.

A06 target procedure: while motor outputs remain inhibited, exercise the same active-command abort path through a qualification-only armed-state drill; inject STOP/activity and real RX overflow with no consumer, verify recorded abort/inhibit ordering before recovery or parser actions, old nonce rejected, new command requires clean gate, and normal UART0 logging remains intact. No motor motion. Model checks ordering exhaustively. Unmeasured electrical timing remains N.

Fakes must include independent FIFO/event scheduling and raw error latch behavior, not blindly mirror driver's assumptions. Reproducer must fail pre-change and pass after for real regressions where applicable. Existing 128 cases + C07 case + new cases. Required commands: git diff --check; tree/format/strict clippy/debug/release; RISC-V check and build; rustdoc warnings; examples stable format, Espressif Rust 1.97.0.0 strict release clippy/build all bins, nine prior configurations. Record exact SHA, toolchain and outputs. No retest of unrelated motion/endurance without justification.

## B9 — Evidence boundary / readiness

Independent review of 09cebcc accepted A/B with reservations and reports a successful compile-only C1 API probe against esp-hal 1.1.1 and esp32s3 PAC 0.35.2, Espressif Rust 1.97.0.0. Same-token Instance::info / &'static Info worked for UART0/1/2; named INT_RAW (ovf, frm, parity, glitch, brk, tx_done), STATUS RX/TX counts, FSM_STATUS.ST_UTX_OUT, MEM_CONF FIFO sizes, ID.REG_UPDATE, FIFO reads and W1C int_clr clear_bit_by_one compiled. forbid(unsafe_code), no added PAC dependency, Clippy -D warnings exit 0 and release build with only pre-existing RWX warning. Source and probe are reported by reviewer; ephemeral probe not committed or independently rerun here. API feasibility reservation lifted on that basis; integrated C1 compilation and actual register behavior remain unqualified. Reviewer also reports no StaleTxDone in TMC-19–21 campaigns: supplementary functional evidence only, not a proof of flag semantics.

No hardware access, flash or motion in B-R1. No C03/C04 PASS; C07 logical regression retained. No mandatory analyzer; physical evidence unmeasured remains NOT COVERED per TMC-21. PR remains Draft. No merge or TMC-23.

## B10 — Decision gates

| Decision | B-R1 baseline | Gate / closure |
| --- | --- | --- |
| Critical section | Not required for correctness; no mandatory masking initially | C4 F-S distribution and deterministic B03; review bounded masking only if availability requires |
| Unproven | Recover through independent bound + status, never replay; genuine failure faults | C3/B03/B04/B06 model; C4 bound justification and target observations |
| RX overflow reset | DrainOnly, optional reset machine specified but disabled | A04 model and A05 target; if required, select/reset compile and repeat A05 |
| BaudrateTolerance::Exact | Candidate, not a calibrated 1% assertion; integer-truncated error strictly below 2% | C1/C3 exact profiles and divider/source check; C4 functional result; stop if profile change required |
| Break | Fatal during active epoch/console abort; boot normalization explicit and one-time | C2/A03 model and C4 power-up/console observations |

Mandatory integrated implementation/qualification gates remain open. No new RX timing restriction, baud change or budget increase.
