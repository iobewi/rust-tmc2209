# TMC-24: Evaluate poll budgets, memory footprint and test independence

**Draft — implementation not started.**

Independent pre-publication audit follow-up: **C06, C15, C16**.

## Objective
Investigate improvements without weakening existing evidence or changing architecture merely for optimization. Changes are optional if measurements do not justify them.

## Work
- **C06:** characterize conservative poll reservations; document the accounting or improve it using actual consumption while retaining deterministic upper bounds and no budget borrowing.
- **C15:** measure shadow storage (audit: 6912 bytes; Bus approximately 6968 bytes on RISC-V, 96 slots). Evaluate compact representations or sharing only if invalidation, provenance and per-node isolation remain intact.
- **C16:** reduce common-mode test errors using independently derived datasheet vectors/oracles and mutation checks rather than replicating implementation fields or formulas.

## Acceptance
- Compare before/after poll counts, exhaustion, memory sizes and code complexity on the same target/toolchain; cover exact budget boundaries and interrupted transactions.
- Verify reset/fault/mirror invalidation, slave isolation and all existing public behavior with independent tests.
- Show which deliberately introduced faults the new oracle catches; do not remove useful existing coverage.
- If an optimization is not convincingly better, record the decision and leave the implementation unchanged. Coordinate after TMC-21 through TMC-23 to avoid reworking their contracts.

## Common constraints
- Audit baseline: `d8035dc93efcd97a9b40158bd5bb89fc45f394bf` (main, after TMC-20). Finding IDs refer to the independent pre-publication audit, not the historical qualification verdicts.
- This is a planning-only draft. No implementation or validation is claimed yet. Rebase onto the then-current main before implementation; do not merge on the basis of this document.
- Preserve no_std, allocation-free core and existing qualified behavior unless a specific documented contract change is needed. No unrelated refactor or silent weakening of checks.
- For code changes: independent regression oracle/reproducer (fails before, passes after), format, strict Clippy, debug/release tests, RISC-V check; build affected ESP32-S3 binaries with the pinned/known-working toolchain. Record exact candidate SHA and results. Independent review before ready-for-review/merge.
- No flash, IDLab access, movement or physical qualification without separate authorization. Distinguish software evidence from hardware evidence; D6 remains BLOCKED until measured/proven.

