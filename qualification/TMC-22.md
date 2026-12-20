# TMC-22 — Audit ESP UART FIFO, TX completion and adapter contracts

**Ready for final review — differential target qualification PASS (T01–T07 on identified source revisions); limitations and exact evidence scope below. Merge remains a maintainer decision.**

## Scope and traceability

- PR #22, branch `fix/audit-esp-uart-contract`.
- Qualified main: `01f2b7b1bff25fcb5114e571d1f07a05a1c95e0e` (TMC-21 accepted by maintainer).
- Branch integration commit: `7c176c5660af1d23c09f77dbed20dff7fd7ec92d`; no change to main, no forced update.
- C07 implementation: `d5cf4410a5eeefb3637feadbcdf35e706b63869e`.
- C07 formatting-corrected code candidate: `8842ff5eac116c05a4a73529d8dec45a1a81ede6`.
- TMC-22 scope: C03, C04, C07, C09; production profile 230400 baud unchanged.
- No flash, IDLab access, movement or hardware test performed. No new dependency or unsafe code.

## C03 — Confirmed unbounded HAL dependency, open

Exact source: [esp-hal 1.1.1 ESP32-S3 UART module](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/src/esp_hal/uart/mod.rs.html).
Source line numbers are Rust source line numbers, not browser line numbers.

- `Uart::read_buffered` delegates to RX (2039–2041), then to the UART Info (1344–1346).
- Info::read_buffered (3687–3701) snapshots the FIFO count, checks errors, then reads a bounded number of bytes; it does not wait for a new byte.
- Info::check_for_errors (3614–3629), however, invokes rxfifo_reset after observing overflow. Reset asserts and deasserts the FIFO reset bit (3534–3542), with register synchronization for each transition.
- ESP32-S3 sync_regs (942–959) uses the UART ID register update bit and spins until hardware clears it; there is no software deadline or finite poll count. The error may never be returned if synchronization fails.
- This is a confirmed source-level limitation, not a measured hardware hang. A transport deadline outside the function cannot interrupt it. Checking read_ready first or replacing read_buffered by check_for_errors does not solve it. A raw precheck alone leaves a race between that observation and the HAL's internal check.
- In the existing adapter this path is present in arm_rx, poll_capture, try_transcript, try_read, try_finish_rx and try_drain. Console check_abort and wait_for_command in vibration.rs also use read_buffered. Returned console errors already abort, but an internal blocking wait can prevent the upper layer from reaching local inhibition.
- The HAL checked initialization/configuration path also synchronizes registers; this must be separated from bounded runtime operation.

Alternatives to evaluate:
1. Prefer a small reviewed HAL API/fix providing genuinely bounded FIFO operations and explicit error reporting, including reset synchronization; do not silently truncate or ignore overflow.
2. A safe, ESP-specific register-layer implementation with exclusive ownership and bounded state machine may avoid this HAL path. Raw flag snapshots, error clearing, FIFO access and reset handshakes must be designed as one coherent operation, not a second unsynchronized owner of the UART. Prove races and error-before/after-read behavior, including the console. Avoid new unsafe code.
3. Permanent fail-closed fault on unrecoverable hardware synchronization is acceptable as a design option only if the upper layer can react and inhibited state is demonstrable. Do not retry uncertain writes.

No C03 production fix is proposed as complete in this candidate. A01–A06 are not run.

## C04 — FIFO/physical completion analysis, open

References: [ESP32-S3 TRM v1.8 chapter 26](https://documentation.espressif.com/esp32-s3_technical_reference_manual_en.pdf), registers UART_INT_RAW_REG, UART_STATUS_REG, UART_FSM_STATUS_REG (pp. 948–949, 961–962); [TMC2209 rev 1.09, section 4.1](https://www.analog.com/media/en/technical-documentation/data-sheets/tmc2209_datasheet_rev1.09.pdf#page=18).

- Requests are already prepared as complete 4- or 8-byte datagrams by the core. HAL write (3658–3672) waits for available FIFO space, computes a count and writes bytes individually. The current adapter checks write_ready, clears TxDone once, marks possible effects and calls write. It rejects a partial returned count but does not independently prove a continuous enqueue or that the sampled completion event belongs to the final byte.
- The hardware exposes FIFO occupancy separately from the transmitter FSM and the TX-done raw event. FIFO occupancy alone cannot establish that the last stop bit has finished; TX-done describes completion of queued hardware data, not a logical multi-byte software request.
- TMC2209 resets UART reception when successive start bits are separated by more than 63 bit periods. At 230400 nominal baud that limit is about 273.4 µs, versus 43.4 µs per 8N1 character; the available additional gap is about 230 µs at nominal baud (not a qualified bound). A long preemption after an initial enqueue could cross it and allow an intermediate completion. No occurrence on the real device or exact flag persistence semantics across a refill have been established.
- Candidate directions: reserve enough FIFO capacity for the entire small frame, bound the enqueue under all relevant scheduling/interrupt contexts, then verify physical idle with fresh completion evidence plus any justified margin. A critical section alone is insufficient without a bound and analysis of all interrupt levels and other execution contexts. DMA is not automatically preferable for 4–8 bytes. Do not increase timeouts to mask the issue.
- Cancellation must account for every accepted byte, never issue new bytes, and preserve the TMC-21 recovery/no-replay contract. If a valid current implementation can be proven, retain it.

No C04 TX behavior change; B01–B07 are not run. An architecture decision remains pending.

## C07 — Explicit fixed-profile contract, implemented; qualification pending

The existing ESP adapter stores its own Timing and a transcript mode flag, while Bus::new accepts Timing and Echo independently. Previously the constructor only verified topology and that Timing::recovery_window was representable.

The proposed change adds a pure optional Uart::configuration method returning the fixed (Timing, Echo) where applicable. Transport forwards the query privately; Bus::new rejects a differing pair via BusError::AdapterConfiguration before creating the bus or calling UART I/O. EspUart reports Present or Transcript using its existing mode flag and bounds. Generic UART adapters with no fixed profile retain their existing contract via None. Echo::Absent remains available to generic adapters and is not claimed to be physically supported by the echoing ESP single-wire adapter.

This preserves the existing constructors and no_std core. It does add a public BusError variant; downstream exhaustive matches may need updating. It does not read back the actual UART baud/clock configuration from the hardware and is not a validation of scheduling or physical timing bounds. An additional audit of profile construction against real configured baud remains needed.

New integration test fixed_adapter_profile_is_checked_before_bus_io exercises the nine actual/requested echo mode combinations, four Timing field mismatches for each actual mode, and asserts no request frames. It proves logical constructor behavior only, not physical ESP behavior. Baseline lifecycle test remains a control with a generic non-fixed adapter.

## C09 — Evidence and physical envelope

- CRC, length, echo-policy checks, IFCNT/readback, state transitions and non-replay can be checked in software. IDLab can provide functional evidence of behavior on the tested board and setup. CRC8 cannot exclude every possible corruption and compensating corruption in a transcript is not ruled out.
- Electrical thresholds, rise/fall times, short glitches, collision content, true wire timing, hardware FIFO event semantics and GPIO synchronization margins are not established by simulation or firmware counters alone. Keep these separate from demonstrated functional defects.
- Maintainer decision from TMC-21: unavailable logic analyzer is not an automatic merge blocker. D6 and other unmeasured instrumental observations can remain explicitly NOT COVERED without failing solely for lack of instrumentation. A demonstrated defect or unbounded software operation is still a functional issue to address.
- Do not claim physical echo isolation for transcript mode. No new electrical proof is claimed.

## Controls and status

Environment limitation: repository reads/writes available via GitHub connector, but local clone and local Rust toolchains unavailable (including Espressif Rust 1.97.0.0). First push CI run [252](https://github.com/iobewi/rust-tmc2209/actions/runs/50479087880) used Rust 1.100.1, passed cargo tree --locked, failed rustfmt on two formatting-only test expressions, and skipped subsequent checks. Formatting corrected in the code candidate above. Corrected push CI run [254](https://github.com/iobewi/rust-tmc2209/actions/runs/50479133221) checked out the exact corrected code SHA and completed successfully: cargo tree, rustfmt, strict Clippy (all targets), release tests (129 passed including one new integration test and one doctest), RISC-V release check, nested example rustfmt and locked metadata. Rust/Cargo 1.100.1.

- C01–C03 matrix (logical configuration tests): covered by the new passing release integration test; independent qualification and physical adapter build pending.
- A01–A06, B01–B07, D01–D05: pending; no claim of pass.
- Mandatory debug tests, RISC-V release build, rustdoc warnings check, git diff --check, nine ESP configurations and Xtensa release bins/clippy: pending. The 128 existing cases passed in release CI along with the new test; this is not a debug or ESP-target build result.
- No hardware tests authorized in this phase.

## Proposed subsequent qualification

Finish C03/C04 implementation and complete the mandate's A01–D05 matrix, preserving all TMC-21 guarantees. Run all prescribed software and ESP target checks. If UART runtime changes justify hardware requalification, propose a separate targeted IDLab campaign: inhibited drivers, 230400 reference, reads/writes and IFCNT, absence of response and recovery, no replay, repeatability after restart. No systematic historical endurance rerun, no rotation and no mandatory logic analyzer.

Keep PR #22 Draft. Independent review and maintainer authorization remain required. Do not merge or start TMC-23.

## TMC-22A — Transaction-oriented source audit

The maintainer clarified that TMC-22 must continue the TMC-19B-R1/TMC-20 transaction refactoring, not reintroduce a narrow timing-based echo separation. See [TMC-22A](TMC-22-A.md) for the exact-source audit, FIFO sizing, HAL/PAC capability inventory, alternatives and proposed bounded transaction state machine. This supersedes the earlier preference for an immediate HAL modification: first use a narrow hardware status/RX layer while retaining HAL configuration and TX where justified. C03/C04 remain open until implementation and qualification; no code or hardware change in A. TMC-22B design and compile feasibility precede implementation.

## TMC-22B — Detailed transaction architecture

See [TMC-22B](TMC-22-B.md) for the concrete ownership/API proposal, bounded RX primitives, full-frame TX submission and completion provenance, recovery-only drainage, console STOP discipline, implementation sequence and executable A01–D05 acceptance criteria. The architecture keeps HAL setup/TX, one instance-bound register view for RX/status, the existing generic core and all transaction semantics. No DMA, HAL fork, nominal reset or timing-based separation in Transcript. Changes to ESP constructor input are proposed explicitly to bind register identity; no unchecked compatibility path. B-design original revision complete; superseded by B-R1 disposition below. No functional code or hardware change in B and no PASS of C03/C04 yet.

## TMC-22B-R1 — Independent review disposition

Review of `09cebcc5007dad1bdef8920e36b322d4b8387a58`: accepted with reservations. See revised [TMC-22B](TMC-22-B.md) for all six observations: independent conservative TX cancellation with no replay, enqueue measurement rather than mandatory masking, per-case evidence matrix and inhibited target injectors, specified optional bounded RX reset, one-time boot normalization and public ESP API/version/logging notes. Reviewer reports C1 exact API probe successful (UART0/1/2, Espressif Rust 1.97.0.0, no unsafe or PAC dependency, strict Clippy and release build); integrated candidate subsequently compiled successfully, see C1 result below. Source/model/target/NOT COVERED evidence remains distinct. No code change, bench access, flash or new qualification verdict in this revision. PR remains Draft; next integrated C1 gate, then C2/C3 and reviewed C4 qualification.

## TMC-22C1 — integrated ownership candidate (compile gate PASS)

Differential design review at 5c330f5781bceffc1f5c4ac100f07e2316b8d8fa: the six B-R1 dispositions are present, including the independent Unproven cancellation proof and explicit model/target evidence boundaries. No new design contradiction identified; the handoff bound remains a C3/C4 proof obligation, not a physical guarantee. This is a maintainer-side review, not independent final qualification.

First source increment: EspPort consumes the same HAL Instance used for the private Info view; preserves existing HAL defaults, baud and pin setup, and exposes no raw register reference. EspUart constructors now require EspPort. Five motor example call sites migrated; one equivalent non-consuming RX readiness check uses the instance-bound STATUS count. UART0 console and historical raw probe remain unchanged pending C2. No transaction algorithm, threshold, recovery budget, dependency or core edit. Source API cross-check against exact esp-hal 1.1.1 source (Instance::info, Info::regs, Uart::new, with_tx/with_rx, rx_fifo_count) and reviewer-reported probe; NOT a compilation result. This workspace has no Rust/Cargo or Espressif toolchain. Integrated strict Clippy and release Xtensa build subsequently passed on the exact candidate (see result below); actual status semantics, C07 hardware configuration/profile check and all C2/C3/C4 controls remain pending. Keep Draft; no hardware access or merge. The integrated compile gate is now evidenced.

### C1 independent compile result — PASS

Reviewer report for exact detached clean worktree `1c09ca50cda8cb9907048907480640a76f19a016`: 29 commands, all exit 0. Rust stable 1.100.1, Espressif Rust 1.97.0.0, GNU ld 2.46 (esp-16.1.0), espflash 4.7.0. Core tree, fmt, strict Clippy, debug/release (129/129 each), rustdoc warnings-as-errors, RISC-V release check/build, git diff --check pass. Nine ESP configurations (default and eight feature combinations) strict release Clippy/build, all six bins, example fmt/locked metadata pass. 54 existing RWX linker warnings; no new warning reported. No new unsafe or dependency. Source review confirms same HAL TX and legacy RX paths aside from equivalent instance-bound STATUS read-ready. Evidence reported at /workspace/qualification/tmc-22-c1/{checks.sh,c1-build-checks.txt,SHA256SUMS} in reviewer's workspace; not accessible or rerun in this workspace. No bench access. C1 is a compile gate, not hardware qualification; C2 may start. C07 configured baud vs Bounds, console and raw probe migration, register semantics and remaining A01–D05 stay open.

## TMC-22C2a — bounded motor/console RX increment (compile gate PASS)

C2 is partitioned to keep the first runtime RX change independently compilable: C2a motor adapter, console, startup normalization and host register-order model; C2b historical diagnostic raw probe migration and any remaining C2 evidence. No TX submission/completion redesign until C3.

- Private RX operation seam and host model use the actual shared bounded snapshot/close logic. Fatal flags are explicit (overflow, framing, parity, glitch, break); inspect before count and after read, no reads past one snapshot (max 128), no nominal W1C. RX faults invalidate the complete snapshot. Arm and console abort are non-consuming.
- Motor construction is Uninitialized; each of five motor examples explicitly normalizes once, using existing application budgets, fresh edge latch, configured recovery/delivery window and local idle status. Recorded initial flags are exposed on success; new activity, sticky faults, unexpected count or budget expiry fail closed. No motor enable during init.
- Recovery DrainOnly after existing Bus cancel/idle/delivery proof, record faults before bounded discard, require unchanged flags, monitor and idle TX through one W1C close and final empty/clean verification. Errors during closure latch RecoveryFailed; no repeated clear to force success. Optional RX reset not active; A05 target will determine whether necessary. C3 still must prove TX completion; current legacy TxDone path is not a physical guarantee.
- UART0 console owns a separate EspPort and uses bounded status/snapshot, no nominal clear and no RX consumption in abort. Without independent wire monitor, sticky console errors remain fail-closed and require explicit inhibited reinitialization. Existing nonce and poll limits unchanged. Historical raw probe remains on legacy HAL RX until C2b, and is diagnostic only.
- Public esp32s3 EspError::Rx now carries adapter RxError with simultaneous fault details, not HAL RxError. Initial normalization is explicit before Bus construction; configured baud vs Bounds still C3. No new dependencies/unsafe, no changes to core transport or timing constants.

Integrated C2a Clippy/build, model tests, target A05/A06 and complete A01–A06 acceptance remain pending at candidate creation. No hardware run, no final qualification PASS. Keep Draft; do not advance to C3 until C2 complete.

### C2a independent compile result — PASS

Reviewer report for exact detached clean worktree `5dbbbd36332b3886d49620acd3a13e7b6c27d8cc`: 29 commands, all exit 0. Stable 1.100.1, Espressif Rust 1.97.0.0, GNU ld esp-16.1.0; 134/134 debug and release, tree/fmt/strict Clippy/rustdoc/RISC-V check and build, git diff --check against C1, nine ESP configurations strict release Clippy/build (18 commands, all binaries), nested format/locked metadata. 54 existing RWX warnings only. No added unsafe, manifests or locks. Reported evidence: /workspace/qualification/tmc-22-c2a/{checks.sh,c2a-build-checks.txt,SHA256SUMS}; external review workspace not accessible here, not independently rerun. No bench access. C2a compilation PASS, not physical RX/target qualification.

Review dispositions: explicitly document public EspError::Rx payload, InitializationBudget and mandatory initialize_rx before arm; exercise actual shared drain boundary decision on host (Bus guard computes recovery minus delivery); retain cold boot with VM absent/BRK_DET/GLITCH_DET/W1C semantics as target evidence, including intended fail-closed StartupFailed/RecoveryFailed on persistent faults; console sticky fault remains inhibited without clear. C2b may start. C3 still open.

## TMC-22C2b — diagnostic RX migration and recovery models (candidate)

- Historical raw probe consumes EspPort into an exclusive EspProbe diagnostic wrapper. The only selectable TX data are the four historical fixed patterns (IOIN reads of nodes 0/1 and physically disconnected loopback patterns); no arbitrary-frame public write or exposed HAL/register reference. HAL TX readiness/TxDone/write are legacy diagnostic observations, not C3 proofs. Existing baud, capture/idle durations, marker and poll limits unchanged. RX precondition is non-consuming; all snapshots use the same bounded RX logic as motor/console. Sticky error invalidates published captured bytes, including late final observation; residual RX at capture close marks capture incomplete. Probe does not normalize or clear RX faults and remains inhibited; reset/reinitialization is required.
- Extract the exact checked Bus recovery drain readiness decision into the shared RX helper: require through == idle_through + delivery, and now >= max(through, idle_through + gpio_guard), checking both additions. Invalid boundary or arithmetic overflow returns error before any RX drain. Host tests use existing Timing::recovery_window and the Bus guard formula, plus early/exact, double-delivery, mismatched and overflow cases. This proves shared arithmetic, not GPIO or physical delivery.
- A04 executable specification remains test-only: reset assert/update/ack/deassert/update/ack and fresh proof, one action per call, original deadline and poll budget, gate/clock checks, preexisting and stuck update at both edges. A test-model action is not a real PAC write or a production recovery path. DrainOnly stays selected; no reset/update writes in runtime adapter paths. Gate A05 real overflow recovery determines whether an RX-only reset implementation is necessary.
- Seven new host tests (three shared drain/diagnostic cases and four reset specification cases), no core transport, bus, production TX algorithm, timing profile or dependency edits. C2b exact Xtensa compilation and independent qualification pending; physical flag semantics, cold boot without VM/after power restoration, A05 real overflow recovery, A06 console behavior and C07/C3/C4 remain open. No target access, no motion, no merge. Keep Draft.

### C2b independent compilation result — FAIL; differential correction C2b-R1

Reviewer report on exact detached clean worktree `c92c72f9265c9e595b459ffd5f91c4ac59362fb8`: core 11/11 checks pass (141/141 tests each debug and release, fmt, strict Clippy, rustdoc, RISC-V check/build and diff check); example fmt and metadata pass; all 18 Xtensa strict Clippy/build commands across nine configurations fail at E0596 in EspProbe::tx_done because esp-hal 1.1.1 Uart::interrupts requires &mut self. No added unsafe or dependency change. Reviewer verified the one-line receiver correction on a disposable uncommitted copy: core fmt/strict Clippy and ESP strict Clippy/build on default, uart-production, uart-production-recovery and uart-460800 pass. This is diagnostic evidence, not requalification of a committed candidate. Evidence reported at /workspace/qualification/tmc-22-c2b/{checks.sh,c2b-build-checks.txt,c2b-fix-probe.diff,SHA256SUMS}; not independently rerun here.

C2b-R1 applies exactly that receiver correction (`EspProbe::tx_done(&mut self)`); main already owns mutable uart. No register semantics, production TX path, recovery, timing or dependency change. Raw INT_RAW replacement explicitly deferred; legacy diagnostic TxDone observation retained. Document probe fail-closed on pre-existing sticky RX flags/stale bytes without initialize_rx; no RX clear or automatic retry. Reviewer independently confirms four fixed frames/IOIN CRCs, drain readiness arithmetic and rejection of captured bytes on sticky faults. Actual cold-start and flag behavior remain target controls.

Full C2b gate remains FAIL on c92c72f, PENDING on corrected exact commit. Repeat all 29 controls, including all nine ESP configurations (18 commands), core 141/141 debug/release, rustdoc/RISC-V check/build and diff check. C3 must not start until integrated corrected candidate PASS. No target access, no merge; PR stays Draft.

### C2b-R1 independent compilation result — PASS

Reviewer report on exact detached clean worktree `2bd37bfd6b8ea6ea2e84279256b3d78a7bb9d0e6`: all 29 commands exit 0; 141/141 tests each debug and release, locked dependency tree, fmt, strict Clippy, rustdoc, RISC-V check/build and diff check; example fmt/metadata and all 18 Xtensa strict release Clippy/build commands for nine configurations and all binaries. Only the 54 preexisting RWX linker warnings. One Rust line changed (the mutable receiver); no added unsafe, manifest or lock changes. Evidence reported at /workspace/qualification/tmc-22-c2b-r1/{checks.sh,c2br1-build-checks.txt,SHA256SUMS}; external review workspace not accessible here, not independently rerun. C2b FAIL is superseded by this compile PASS; C3 may start. Physical RX/flag/overflow evidence is still open; PR remains Draft.

## TMC-22C3 — packet TX provenance and independent cancellation (candidate)

- Require fixed 8N1/no flow control, one RX and TX memory block each, overflow detection enabled and zero TX idle insertion in construction readback; reject mismatch. C07 binds the configured nominal baud to the existing Bounds using checked products. Clock source/divider/oscillator and actual timing remain C4 checks; default HAL baud tolerance and all profiles stay unchanged pending those checks. No silent widening.
- Validate a complete request, require empty FIFO and idle FSM in an inherited clean epoch, clear old TxDone once and verify raw event and fresh idle. Mark possible effects before exactly one HAL write. Use existing monotonic clock around only that write; record F (last possible enqueue upper bound, finish + one tick), accepted count conservatively and strict (finish - start + one tick) < 10 * master_bit_min. No critical section added; distribution/crossings and clock/MMIO uncertainty are C4 obligations.
- Single TX proof state replaces active_tx/end; full proven submission alone reaches nominal poll. Raw TxDone and FIFO/FSM idle must agree, a conservative guard is anchored after the first corroborated observation plus one tick, and a fresh observation after the guard is required. Never infer completion from early idle or clear a newly generated event. Partial/zero/impossible count, error or slow submission invalidates the exchange.
- For a live/unproven flight, cancellation waits independently of TxDone until D = F + (10*n+1)*bit + tx_guard, then requires empty FIFO/idle FSM and returns a fresh cancellation anchor; never replays or sends a suffix. The extra bit for FIFO handoff and continuous serializer progress are conditional physical hypotheses requiring C4 justification; if not supported, stop for review. Clock/overflow or nonidle after D fails closed. Existing recovery budgets and core idle/delivery/bootstrap contract unchanged.
- Eight host tests exercise nominal baud, strict bracket, early/transient idle, guard, event loss, unknown/partial count, cancellation and clock arithmetic. Exact Xtensa build and target behavior still pending. No new dependency/unsafe, no core signatures, no hardware action, no timing profile or budget changes. Keep Draft; C4 must await the exact C3 compile PASS.

### C3 independent compilation gate

Repeat all 29 commands from C2b-R1 on the exact candidate (stable core and Espressif Rust 1.97.0.0, all nine configurations/all binaries); expect 149 tests in debug and release. Review PAC named configuration fields, TX raw flag and FSM reads, one HAL write and no retry, checked brackets/recovery, C07 constructor check and unchanged legacy probe. Record commands, exit codes, warnings, clean worktree, exact SHA and evidence hashes. The compile gate cannot validate FIFO handoff duration, true clock/divider, TX_DONE semantics, W1C or actual recovery; these remain C4. No IDLab/flash/motion for this gate.

### C3 independent compilation result — PASS

Reviewer report on exact detached clean worktree `9521d7fd57d9b9c78386869797db3b140e7aa184`: all 29 commands exit 0; stable 1.100.1, Espressif Rust 1.97.0.0, ld esp-16.1.0; 149/149 debug and release, all 18 Xtensa strict release Clippy/build commands for default and eight features/all binaries, locked tree, fmt, rustdoc, RISC-V check/build and diff check. Only 54 pre-existing RWX warnings. All six review points checked, including named PAC reads and expected HAL configuration, strict enqueue provenance, count/partial/Unproven cancellation, fresh guarded completion, no replay, and unchanged core/profiles/budgets/manifests/locks/no unsafe. Real readback, enqueue distribution, raw TX_DONE persistence and recovery remain target controls. Evidence reported at /workspace/qualification/tmc-22-c3/{checks.sh,c3-build-checks.txt,SHA256SUMS}; external review workspace not accessible here, not independently rerun. No target access. C3 compile PASS; proceed to C4 preparation only.

## TMC-22C4 — preparation

See [TMC-22-C4](TMC-22-C4.md) for precise evidence classes, qualification-only instrumentation and injectors, independent software case ledger, inhibited board_1 campaign and authorization requirements. No instrumented build yet, no flash, no IDLab access, no target PASS. The existing C3 functional candidate remains unchanged by this documentation commit. Keep Draft; obtain separate authorization naming exact image and actions only after C4a compile/source review.

### C4a independent compilation and source review — FAIL

Exact candidate 9df5c8a8d58dd83b8943bef9e5a923597df8b321: 29 historical commands pass, 151/151 debug/release, feature isolation and normal-bin exclusion pass, opt-in release binaries build with unused TxState warning. Direct strict Xtensa library Clippy fails with uart-qualification; esp32s3 alone passes. Also correct invalid example --all-targets (E0463 missing test) to --bins and add both direct library strict checks. Reviewer reports one-line removal passing on disposable copy only. No target access; failed candidate images must not be flashed. See TMC-22-C4 section 8 for R1 disposition of A06/B02/T03 and C4b prerequisites. R1 adds shared host-tested inhibit-before-continuation and bounded pre-gate preparation used by actual vibration and inhibited console drill, and preserves T03 partial telemetry on nominal Bus errors. Full independent exact-commit requalification pending; keep Draft.

### C4a-R1 independent qualification — PASS

Exact source `3ac8702aa14b6cf652036f6222fed2105243e71f`: independent reviewer reports 37/37 commands exit 0, 154/154 tests each debug/release, strict direct Xtensa library and opt-in bins pass; only 56 existing-class RWX warnings. Normal feature/bin exclusion PASS. A06 closure via call-site review and model tests; B02 static M proof retained; T03 partial telemetry behavior verified. Correct original failed SHA is 9df5c8a8d58dd83b8943bef9e5a923597df8b321. Reported exact BIN/ELF hashes and sizes recorded in [TMC-22-C4](TMC-22-C4.md) section 9; do not rebuild and assume byte-identical images or flash failed-candidate images. External evidence not independently re-run here. Section 10 records static IDLab binary UART capability plus open deployed-version, topology, uninstrumented control and authorization requirements. No live IDLab access, flash or target PASS. C4b/C4c remain pending; keep Draft.

### Initial C4c target report and corrective candidate — T06 FAIL, R1 pending

See [TMC-22-C4 section 11](TMC-22-C4.md#11-c4c-initial-target-evidence-and-r1-disposition). Initial independent target report for exact C4a-R1 images: T01, T04 absent-node and T07 functional checks passed; T06 real overflow and clean ESP DrainOnly were observed but subsequent TMC communication failed twice after the fixed NUL stream. T02/T03/T05 and T04 budget were not reached. T08 is not qualified. The NUL stream is no longer available on PDN_UART: isolate T06 in a third opt-in image and inject only fixed valid absent-node IOIN reads without RX consumption. No production recovery change, no automatic retry, no implied reset requirement or new physical claim. Fresh independent compilation/source gate and exact-image authorization required, nominal before destructive case. Keep Draft.

### C4a-R2 FAIL / C4a-R3 PASS

Independent reviewer reports C4a-R2 `465db4d45d1983688d37d46e339147b0e3d6fe7b`: 36/38 checks passed; both fmt checks failed solely on import ordering. Functional review confirmed fixed valid IOIN injection and separation of T06. R3 `98e681313e12e8fce72b55c923af4acf6dd24c8b` changes only that order: 38/38 commands exit 0, 155/155 tests in each profile, 57 known RWX warnings only, feature isolation and Xtensa checks PASS. GitHub PR workflow success observed. Exact application images and prerequisites in [TMC-22-C4 section 12](TMC-22-C4.md#12-c4a-r3-independent-qualification--pass). No new authorization, flash or target evidence. Keep Draft; nominal before isolated T06, outstanding uninstrumented control decision.

### C4c-R1 nominal PASS / A05 FAIL; conditional RX reset selected

Independent board report on source `98e681313e12e8fce72b55c923af4acf6dd24c8b`: T01–T05 PASS; T06 actual overflow then DrainOnly empty/clean and first fresh transaction EchoMismatch 00/02. This disproves the sufficiency of DrainOnly in this observed overflow scenario; pointer mechanism and TMC post-overflow responses/IFCNT remain unproved. See [TMC-22-C4 section 13](TMC-22-C4.md#13-c4c-r1-results-and-a05-corrective-candidate). Implement B6.1 conditional RX reset with original budgets, no HAL spin, fresh post-release quiescence, no TX/configuration changes, and diagnostic trace before/after reset and complete transcript. No reset for ordinary recovery, console or raw probe. Prior NUL-stream TMC failure distinct, T07 historical, T08 and non-instrumented control not covered. Independent compilation and T06 target gate pending, PR Draft.

### A05-R1 / T06 — target PASS (differential qualification)

Exact A05 source `1098a8e79c33275a9fef5748587a709a9a83e04a`: independent 36/38 controls passed, 159/159 debug/release, strict Xtensa and host checks and builds passed; only the two fmt checks failed. Corrected `9da61f21cb7626e20b2f66e622a34ffdf5f77423` has only two formatting changes and GitHub workflow PASS. The independent target report identifies this corrected candidate; retain its full external compilation ledger and image SHA256SUMS at final review (the supplied summary gives only the image hash prefix, not the full R1 compilation ledger). No new source change from this documentation commit.

On board_1, T06 PASS on the R1 overflow image (reported SHA256 prefix 58093fc0, exact image recorded in reviewer evidence). First attempt BLOCKED before injection because nodes were not responding; after operator restoration of VM, a separately reported single console reset yielded both valid baseline IOIN/IFCNT 0/0 and absent node check PASS. 34 valid absent-node read requests produced actual overflow (128 bytes). MEM_RX_STATUS decoded using PAC 0.35.2: read/write offsets 740/748 before drainage, still 740/748 after reported count zero, and 640/640 after the RX-only reset and two acknowledged updates. Final count zero, clean flags and recorded overflow; complete new transcripts, validated CRC and both IOIN, IFCNT unchanged 0/0. No write, no movement, no retry in successful campaign. This is strong functional evidence that reset resolves the observed stale-RX failure, not a formal proof of silicon pointer behavior.

T01–T05 PASS on `98e681313e12e8fce72b55c923af4acf6dd24c8b`; T06 PASS on `9da61f21cb7626e20b2f66e622a34ffdf5f77423`; T07 PASS historical R1 `3ac8702aa14b6cf652036f6222fed2105243e71f` (unchanged console code). T08 not qualified; additional uninstrumented control explicitly omitted. Nominal sequence not rerun on R1; independent differential review found no change in non-overflow behavior, but esp.rs did change. Prior NUL-stream TMC loss of response persisted after MCU reset and was resolved after VM interruption; not attributed to the ESP FIFO. Do not repeat that injection. Supported qualification startup condition: VM present and stable before ESP initialization; no claim of recovery from arbitrary power sequencing.

Board reported left inhibited on completed overflow image, control released and both campaigns closed. It will repeat the read-only injection on a new boot; no new board action authorized. Evidence and full hash manifest in reviewer workspace `/workspace/qualification/tmc-22-a05-t06/`. See C4 section 14. Ready for final review with differential evidence and explicit limitations; merge remains maintainer decision.
