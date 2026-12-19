# TMC-21: Harden transport framing, recovery and monotonic time

**Draft — implementation not started.**

Independent pre-publication audit follow-up: **C01, C02, C05**.

## Objective
Close independently reproduced generic transport defects without changing the UART production profile.

## Work
- **C01 (major):** reject unexpected trailing RX bytes in nominal Echo::Absent and Echo::Present exchanges; never silently drain surplus data and report success. Preserve strict transcript length and CRC/address/register checks. Specify the boundary of detection, including delayed bytes.
- **C02 (major):** repair classified/strict ESP adapter recovery after cancellation or an overdue transaction. Once TX is demonstrably stopped and the line is recovered, compute a fresh bounded recovery deadline; never use a stale exchange deadline or discard uncertain writes as accepted. Retain the transcript behavior and fail-closed paths.
- **C05 (minor):** detect clock regression across transport primitive boundaries, not only within one newly created guard. Specify wrapping/monotonicity semantics and reset behavior.

## Acceptance
- Independent injected surplus-byte cases in all echo modes, reads and writes where applicable, including exact expected length, truncated response and invalid CRC; errors propagate and no false verified write.
- Exercise late cancellation, TX still active, successful bounded recovery, recovery timeout and a subsequent clean transaction in strict/classified and transcript modes. No automatic replay of uncertain writes.
- A backwards clock step between primitives and within a primitive is rejected; equal timestamps and supported boundary/wrap behavior tested.
- No new public contract ambiguity; preserve existing production baud and profile. Report any necessary adapter/hardware regression separately.

## Common constraints
- Audit baseline: `d8035dc93efcd97a9b40158bd5bb89fc45f394bf` (main, after TMC-20). Finding IDs refer to the independent pre-publication audit, not the historical qualification verdicts.
- This is a planning-only draft. No implementation or validation is claimed yet. Rebase onto the then-current main before implementation; do not merge on the basis of this document.
- Preserve no_std, allocation-free core and existing qualified behavior unless a specific documented contract change is needed. No unrelated refactor or silent weakening of checks.
- For code changes: independent regression oracle/reproducer (fails before, passes after), format, strict Clippy, debug/release tests, RISC-V check; build affected ESP32-S3 binaries with the pinned/known-working toolchain. Record exact candidate SHA and results. Independent review before ready-for-review/merge.
- No flash, IDLab access, movement or physical qualification without separate authorization. Distinguish software evidence from hardware evidence; D6 remains BLOCKED until measured/proven.

