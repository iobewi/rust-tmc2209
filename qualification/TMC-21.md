# TMC-21 — Transport integrity, recovery and monotonic time

**Draft — implementation and software verification, pending independent review and maintainer authorization. D6 remains BLOCKED.**

## Scope and traceability

- Audit base: `d8035dc93efcd97a9b40158bd5bb89fc45f394bf`.
- Planning head: `ec193c2d6c96eea2345b1084316cd45c4e21d3a0` (only this document differed from the audit base).
- Implementation commit: `379c703ec8cd9f28999fac7a494825e81db46277`, tree `42f6454554b33382d1888e3541408368d26cc17f`.
- PR #21, branch `fix/audit-transport-integrity`; the final head SHA is recorded in the PR description (a report cannot contain its own commit hash).
- Scope: C01, C02 and C05 only. No changes to the production UART rate of 230400 baud, timing constants, CRC, register maps, configuration policy, dependencies, lockfiles, motion or physical wiring.

## C01 — Nominal framing must not purge data

**Cause:** `Bus::exchange_tracked` consumed the expected classified echo and exactly eight response bytes (zero for a write), then used the same destructive `guard/drain` path as recovery. Consequently a valid prefix/CRC plus an unexpected tail could be accepted. A write could proceed to the IFCNT and readback verification despite an invalid exchange.

**Correction:** the nominal classified path now calls `Transport::finish_rx` after the existing continuous-idle proof, rather than recovery drainage. `Uart::try_finish_rx` supplies explicit `TailEvent` evidence: Pending, Empty, Byte, or Unavailable. A byte is a failure, even a single byte; no wait for a later empty observation can convert that failure into success. An Empty observation before the absolute delivery boundary is rejected. Unsupported adapters fail closed. ESP reads at most one remaining byte, reports it, and enters Failed; only an empty snapshot after the delivery boundary closes the epoch. ESP drainage is only permitted in Cancelled. The transcript path retains its exact-length, prefix and CRC checks without modification.

For a nominal exchange, every used byte must belong to the armed epoch. Absent expects no echo; Present expects the exact independently classified echo and a proven echo End. Both expect exactly eight data bytes for a read (sync, master address 0xff, register, payload, CRC checked by the decoder), zero for a write, continuous idle over the original interval, and no remaining RX data through the delivery boundary. Transcript requires the exact ordered request plus optional eight response bytes, with equivalent idle and delivery proof, subject to its existing intact-request/ordered-RX assumptions. No proof is inferred solely from a temporarily empty FIFO.

**Late-byte limit:** for end timestamp E, the existing idle interval starts at E + wire_window and ends at E + recovery_window - delivery. The final nominal RX boundary is E + recovery_window, with the final FIFO snapshot at or after that time and before the caller's exclusive deadline. The adapter must account for all RX bytes delivered through that boundary, including data delayed within the independently justified L. Errors/extra bytes observed before or at the final snapshot reject. Traffic after the final observation is not retrospectively detectable; the next ESP arm checks stale RX/line state, but no guarantee is claimed that a delayed byte arriving after the snapshot (especially after the next arm) can be attributed to the old exchange. The existing exclusive-master, bounded latency, no unsolicited traffic and idle-proof assumptions remain required.

## C02 — Recovery is a new bounded interval

**Cause:** cancellation returned a timestamp describing the prior transmission. A strict ESP monitor must arm prospectively before the idle interval; if the old interval had already elapsed it could never prove historical continuous idle. The transcript adapter alone had a special re-anchor. Merely providing a new absolute budget does not make an old idle interval observable.

**Correction:** cancellation does not enqueue new traffic and must first prove TX has stopped (fresh TxDone plus conservative guard on ESP; if no accepted TX, no queued emission). Pending cancellation cannot lead to idle/drain. After successful checked cancellation the bus samples the clock, anchors its recovery guard at the current time (at least the returned end), and uses exactly the existing wire/idle/delivery window formulas. ESP also returns a fresh conservative end for classified and transcript modes to preserve direct Transport cancellation callers. The separate caller-supplied recovery Budget caps all stages, including cancellation, and its poll allowance is never replenished. Overflow, loss of idle evidence, faults or expiry latch Faulted; success returns Uninitialized, not Ready, and requires full bootstrap. There is no replay of the failed operation or retrospective confirmation. Previously invalidated accepted shadows remain invalidated.

The recovery reference is a conservative upper bound on the last possible transmitted bit, not an assertion that transmission occurred at that instant. If physical completion cannot be demonstrated, recovery fails and no RX purge or new transaction is authorized. No new timeout constants or increased poll settings were introduced.

## C05 — Clock across the entire Transport lifetime

**Cause:** each local Guard initialized its own last tick from the adapter. A backward jump between guards was therefore indistinguishable from a new epoch.

**Correction:** one persistent, allocation-free clock state (Fresh, Last, Failed) lives in Transport; all guarded primitives and public Transport::now share it. A backward sample, including after an expired operation, latches ClockRegression. Equal ticks remain valid and poll budgets still bound a stalled clock. A reset or unsigned wrap is not supported during the lifetime of a Transport. A new epoch requires explicit external reinitialization, not automatic recovery; a faulted time source cannot provide a reliable cancellation/idle proof. A physical TX already accepted may have effects and requires external safe handling. The deadline is exclusive, including u64::MAX; additions remain checked, without wrapping. There is no ability to detect a transient clock excursion between two samples that leaves the next observed sample monotone; the adapter's own monotonic and bounded-call contract remains mandatory.

## Public contracts

- New `TailEvent`, `Uart::try_finish_rx(through)` and `Transport::finish_rx(through, limit)`. Existing external Uart implementations compile with the default unsupported method but cannot complete Absent/Present transactions until they implement the proof. Transcript adapters need not implement it.
- `Error::UnexpectedRx(u8)` and `Error::RxBoundaryUnavailable` added (exhaustive matches must be updated).
- `Transport::now()` now returns `Result<Tick, Error<U::Error>>`; reporting an unchecked timestamp would bypass the monotonic contract.
- `try_drain` is recovery-only; `try_cancel` must prove no further queued TX and may return a conservative new end after verified completion.
- No allocation, unsafe code or new dependency in the core. Mock fixtures allocate only under tests.

## Reproduction — before / after

The test oracle was written and executed before changing production code. The baseline repro patch changes only the test fixtures and adds expectations. It is included in [reproducer.patch](tmc-21/reproducer.patch); the two raw baseline logs are [bus](tmc-21/before-bus.txt) and [clock](tmc-21/before-clock.txt). Both commands returned 101 on the literal audit base, with five expected failing tests:

| Test | Baseline observation | Implementation |
|---|---|---|
| tmc21_surplus_absent | read accepted despite unexpected byte | PASS: rejected |
| tmc21_surplus_present | read accepted despite unexpected byte | PASS: rejected |
| tmc21_surplus_write_uncertain | write not reported uncertain (first case Absent) | PASS: uncertainty in Absent and Present, no replay |
| tmc21_late_cancel | old idle interval rejects recovery (first case Absent) | PASS: all three modes recover then bootstrap/read |
| tmc21_clock_between_primitives | second arm succeeds after 10 -> 9 | PASS: ClockRegression |

The recovery reproduction is a strict, software-only monitor model (rejects arming at or after the interval start). It does not execute the ESP HAL or claim that the original transcript-specific adapter re-anchor was faulty. The classified ESP defect is identified directly in the original `try_cancel` branch; the generic model reproduces the stale-end contract failure. Candidate tests exercise the common recovery anchor for all modes.

Replay on an isolated worktree (expected failures on base):
```bash
git worktree add --detach /tmp/tmc21-base d8035dc93efcd97a9b40158bd5bb89fc45f394bf
git -C /tmp/tmc21-base apply --unidiff-zero "$PWD/qualification/tmc-21/reproducer.patch"
(cd /tmp/tmc21-base && cargo test --locked --lib tmc21 -- --nocapture)
(cd /tmp/tmc21-base && cargo test --locked --test transport tmc21 -- --nocapture)
# On implementation commit, no patch needed:
cargo test --locked --lib tmc21
cargo test --locked --test transport tmc21
```

## Acceptance matrix

All listed evidence is software simulation, not physical measurements. Historical transcript tests were extended for multi-byte overflow and post-recovery uncertainty.

| Criterion | Oracle / test | Result |
|---|---|---|
| A01–A03 nominal, all modes | tmc21_nominal_and_corrupt_reply; transcript_initializes_and_verifies_typed_write | PASS |
| A04–A05 extra classified / absent | tmc21_surplus_absent, tmc21_surplus_present | PASS |
| A06 transcript surplus | transcript_rejects_malformed_reads_and_requires_recovery | PASS |
| A07 multiple surplus | both surplus tests (1, 3); transcript malformed (2 extra) | PASS |
| A08 truncated response | tmc21_truncated_reply (all modes) | PASS |
| A09 CRC | tmc21_nominal_and_corrupt_reply (all modes) | PASS |
| A10 uncertain write | tmc21_surplus_write_uncertain; transcript_write_failure_is_uncertain_and_never_replayed | PASS |
| B01 cancellation before expiry | uncertain-write tests, recovery_and_fault_latch | PASS |
| B02 late cancellation | tmc21_late_cancel; tmc21_cancel_pending_and_recovery_budget | PASS |
| B03 TX still active | tmc21_cancel_pending_and_recovery_budget (two pending polls, never-complete case; model asserts cancellation completion before idle/drain) | PASS |
| B04 recovery expiry | tmc21_cancel_pending_and_recovery_budget (short separate budget and stalled cancellation) | PASS |
| B05 next nominal transaction | tmc21_late_cancel; tmc21_cancel_pending_and_recovery_budget | PASS |
| B06 no replay | uncertain-write tests count exactly one target write after recovery | PASS |
| C01–C02 monotone/equal | nominal cases, tmc21_clock_equal_max_and_wrap | PASS |
| C03 within primitive | tmc21_clock_within_primitive_and_latched | PASS |
| C04 between primitives | tmc21_clock_between_primitives | PASS |
| C05 numeric limits | tmc21_clock_equal_max_and_wrap; timing_checked | PASS |

Additional checks: tmc21_nominal_boundary_oracles covers early Empty, unexpected byte, unavailability, deadline and poll exhaustion; tmc21_delayed_tail_at_delivery_boundary verifies Pending then either Empty or a byte at the boundary, with independent fake timestamps.

## Software checks

[Full core commands, tool versions and results](tmc-21/core-checks.txt). Stable Rust 1.100.1 (20ddd0171), Cargo 1.100.1, rustfmt 1.11.0, Clippy 0.1.100. All requested core commands and example stable rustfmt return 0. Debug and release each contain 128 tests including one compile-fail doctest (116 prior + 12 new), zero ignored and zero failed. No hardware commands were executed.

ESP32-S3: pinned Espressif Rust 1.97.0.0 (rustc 1.97.0-nightly, 8ea53bcd7; Cargo 1.97.0-nightly, c980f4866), Clippy 0.1.97. Initial linking failed because xtensa-esp32s3-elf-gcc was absent in the fresh environment; installed Espressif GCC 15.2.0 (esp-15.2.0_20251204), without modifying project configuration. Final results: [ESP commands and outputs](tmc-21/esp-checks.txt).

| Feature set | Strict Clippy, all bins | Release build, all bins |
|---|---|---|
| default | PASS | PASS |
| uart-57600 | PASS | PASS |
| uart-115200 | PASS | PASS |
| uart-230400 | PASS | PASS |
| uart-460800 | PASS | PASS |
| uart-production | PASS | PASS |
| uart-production-soak | PASS | PASS |
| uart-production-recovery | PASS | PASS |
| uart-production-motion | PASS | PASS |

All 18 commands returned 0; six binaries linked per feature set. GNU ld emitted the existing LOAD segment RWX warning for each binary (54 warnings). A default build of the audit base, with the same compiler/linker, returned 0 and reproduced the same warning for all six binaries: [baseline linker comparison](tmc-21/esp-base-linker.txt). Not suppressed, not addressed by this narrowly scoped change; no linker configuration changed.

## Physical qualification remains separate

D6 = **BLOCKED**. Proposed separate authorization: [TMC-21-HW](TMC-21-HW.md), not executed. No IDLab, flash, UART transmission or motor movement. No baud or timing-profile changes. The new nominal end-of-RX snapshot and the fresh recovery anchor change adapter behavior and must be requalified on the existing ESP32-S3 bench under a separate approved mandate: classified historical modes and 230400 production transcript; inject 1/multiple unexpected bytes before and at the delivery boundary and framing/overrun faults; vary RX delivery and scheduling against the existing L/G bounds; verify no premature success/incorrect write confirmation; provoke late cancellation with TxDone pending and after TxDone, verify scope/logic-analyzer last physical bit, GPIO idle arming and continuous interval, recovery expiry and subsequent inhibited read/bootstrap with no replay; include no-TX and partial-TX paths and stale RX after final observation. Keep ENN high and STEP inhibited, and do not infer universal timing proof from a finite campaign. Document captures and measured margins separately.

Do not merge or mark ready for review solely on these implementation results. Independent software review and explicit maintainer approval remain outstanding; separate hardware authorization required.
