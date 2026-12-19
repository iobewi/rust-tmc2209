# TMC-22: Audit ESP UART FIFO, TX completion and adapter contracts

**Draft — implementation not started.**

Independent pre-publication audit follow-up: **C03, C04, C07, C09**.

## Objective
Remove or bound hidden HAL assumptions in the ESP32-S3 UART path, retaining 230400 baud as the functionally qualified reference. Depends on TMC-21 where recovery semantics overlap.

## Work
- **C03 (major):** inspect the exact esp-hal 1.1.1 RX overflow path (including console STOP reception); avoid or bound FIFO reset/synchronization waits and return explicit errors. Do not equate a software polling budget with a bound on a blocking HAL primitive.
- **C04 (open question):** establish whether sequential TX FIFO enqueue and preemption can expose intermediate TxDone or an intercharacter gap that exceeds the TMC2209 protocol limit. Verify against hardware documentation and HAL source; if necessary redesign enqueue/completion with a robust bounded contract. Do not assume the hypothesis is a reproduced bug.
- **C07 (minor):** make mismatched bus/adapter mode or timing configuration detectable before transmission, preferably through a coherent construction path or explicit checked contract.
- **C09 (open question):** define the physical UART envelope and evidence needed for separation, FIFO integrity, signal quality and compensated corruption; retain D6 as BLOCKED without independent physical evidence.

## Acceptance
- Reproduce overflow and timeout conditions with a mock/instrumented path; prove every affected software loop terminates or explicitly report an unresolved dependency bound. No silent loss, replay or unsafe continuation.
- Test partial TX, delayed enqueue, premature completion, cancellation and recovery; verify profile mismatch rejects before TX.
- Compare 19200/57600/transcript profiles on the software model and retain 230400 production default. Any changes to HAL, physical timing or production path require an explicit hardware requalification proposal; no testing on the bench in this draft.
- Document what is established from source, model and physical measurement separately.

## Common constraints
- Audit baseline: `d8035dc93efcd97a9b40158bd5bb89fc45f394bf` (main, after TMC-20). Finding IDs refer to the independent pre-publication audit, not the historical qualification verdicts.
- This is a planning-only draft. No implementation or validation is claimed yet. Rebase onto the then-current main before implementation; do not merge on the basis of this document.
- Preserve no_std, allocation-free core and existing qualified behavior unless a specific documented contract change is needed. No unrelated refactor or silent weakening of checks.
- For code changes: independent regression oracle/reproducer (fails before, passes after), format, strict Clippy, debug/release tests, RISC-V check; build affected ESP32-S3 binaries with the pinned/known-working toolchain. Record exact candidate SHA and results. Independent review before ready-for-review/merge.
- No flash, IDLab access, movement or physical qualification without separate authorization. Distinguish software evidence from hardware evidence; D6 remains BLOCKED until measured/proven.

