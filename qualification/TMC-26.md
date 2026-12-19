# TMC-26: Finalize license, public documentation and release readiness

**Draft — implementation not started.**

Independent pre-publication audit follow-up: **C17, C20**.

## Objective
Prepare the repository for publication without publishing it. Final decision remains with the owner after the earlier audit PRs are reviewed.

## Work
- **C17 (major for publication):** decide license with Lionel, verify ownership and third-party notices, align Cargo metadata, license file and README; clarify what publish=false means for the intended distribution. Do not choose a license or remove publication protection without the owner's explicit decision.
- **C20 (minor):** reconcile historical documentation and current APIs, profile defaults and examples. Ensure the ESP example defaults to 230400 baud, while distinguishing historical profiles and generic crate configuration. Explicitly target the read-only probe in flashing instructions; distinguish build from run/flash.
- Publishable docs: requirements, startup order, electrical and independent inhibition requirements, UART transcript limits, STOP limits, open-loop motion limitations, D6 BLOCKED, known toolchain and supported targets. Avoid claiming certification, universal electrical reliability, or mechanical positioning guarantees.

## Acceptance
- Audit public-facing docs against the final source and manifests; examples compile with explicit targets; no contradictory default/baud claims.
- Verify license/metadata consistency following the owner's decision; validate archive contents, docs and release checklist against TMC-25.
- Final review of all C01–C20 dispositions: fixed, documented, investigated/deferred or blocked with evidence; unresolved major findings require explicit disposition.
- No crates.io publication, release/tag, visibility change or merge until Lionel explicitly approves. Keep qualification history intact; do not replace measured evidence with claims.

## Common constraints
- Audit baseline: `d8035dc93efcd97a9b40158bd5bb89fc45f394bf` (main, after TMC-20). Finding IDs refer to the independent pre-publication audit, not the historical qualification verdicts.
- This is a planning-only draft. No implementation or validation is claimed yet. Rebase onto the then-current main before implementation; do not merge on the basis of this document.
- Preserve no_std, allocation-free core and existing qualified behavior unless a specific documented contract change is needed. No unrelated refactor or silent weakening of checks.
- For code changes: independent regression oracle/reproducer (fails before, passes after), format, strict Clippy, debug/release tests, RISC-V check; build affected ESP32-S3 binaries with the pinned/known-working toolchain. Record exact candidate SHA and results. Independent review before ready-for-review/merge.
- No flash, IDLab access, movement or physical qualification without separate authorization. Distinguish software evidence from hardware evidence; D6 remains BLOCKED until measured/proven.

