# TMC-25: Make Cargo packaging and ESP32-S3 builds reproducible

**Draft — implementation not started.**

Independent pre-publication audit follow-up: **C18, C19**.

## Objective
Ensure the distributable archive is testable and the documented embedded example links reproducibly, without changing actual publication settings.

## Work
- **C18 (major):** Cargo excludes the nested ESP example package from the root archive while some tests depend on those paths. Make package tests independent of absent repository-only files or explicitly separate repository validation from distributable tests. Inspect the final package manifest and contents.
- **C19 (major):** pin the known-working Espressif Rust toolchain (audit: 1.97.0.0; 1.100.0.0 reproduces the esp-hal __pre_init l32r linker issue). Pin/record matching linker tooling and add CI that actually links all six historical/current Xtensa bins, including basic and the probe. No flash/run in CI.

## Acceptance
- Build archive locally without publication (use a temporary audit copy if publish=false prevents the packaging command); extract into clean directory and run applicable package tests/checks without parent repo paths. Record included/excluded files and dependency resolution.
- CI on clean checkout with pinned toolchain: strict fmt/Clippy, debug/release host tests, RISC-V check, six Xtensa ELF builds; explicit targeted basic and probe builds. Verify architecture and artifact names; track existing linker warnings separately.
- Document reproducibility limits (toolchain/target/dependencies versus bit-identical output). Keep publish=false and license decision in TMC-26; no registry upload.

## Common constraints
- Audit baseline: `d8035dc93efcd97a9b40158bd5bb89fc45f394bf` (main, after TMC-20). Finding IDs refer to the independent pre-publication audit, not the historical qualification verdicts.
- This is a planning-only draft. No implementation or validation is claimed yet. Rebase onto the then-current main before implementation; do not merge on the basis of this document.
- Preserve no_std, allocation-free core and existing qualified behavior unless a specific documented contract change is needed. No unrelated refactor or silent weakening of checks.
- For code changes: independent regression oracle/reproducer (fails before, passes after), format, strict Clippy, debug/release tests, RISC-V check; build affected ESP32-S3 binaries with the pinned/known-working toolchain. Record exact candidate SHA and results. Independent review before ready-for-review/merge.
- No flash, IDLab access, movement or physical qualification without separate authorization. Distinguish software evidence from hardware evidence; D6 remains BLOCKED until measured/proven.

