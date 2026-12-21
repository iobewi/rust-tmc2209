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


## Implementation increment — 2026-12-21

Qualified base: `06c2e59895db4c9a99abed19d6bc2356c6c92bdb` (TMC-25 merged).
Branch refreshed onto that base before editing. The maintainer explicitly
selected **MIT only** and the copyright name **IOBEWI**, without a legal
suffix. Year 2026 reflects the current development year. No authority to
publish or merge was granted. Root and nested package publication disabled.
The current tree changes documents, root Cargo metadata/inclusion and
strengthens the existing package script; driver, example source, lockfiles
and CI workflow unchanged. No MSRV is claimed.

The repository tree of the qualified base contains no tracked PDF/image/ZIP
or separate license/notice file. The reference documents remain external
links with fingerprints, as required by [references](../docs/references.md).
This inventory alone does not establish provenance or redistribution rights
for every text, code sample or qualification artifact. MIT applies to the
project's own material; dependency notices remain applicable. The two direct optional dependencies declare MIT OR Apache-2.0 in their
exact release manifests:
[esp-hal 1.1.1](https://github.com/esp-rs/esp-hal/blob/esp-hal-v1.1.1/esp-hal/Cargo.toml)
and [esp-rom-sys 0.1.4](https://github.com/esp-rs/esp-hal/blob/esp-rom-sys-v0.1.4/esp-rom-sys/Cargo.toml).
The resolved transitive licenses and any required notices still need review. The default
core has no active dependency. The example's separate lock remains in Git
and is not in the distributed package.

The [exact crates.io API endpoint](https://crates.io/api/v1/crates/rust-tmc2209)
returned `crate rust-tmc2209 does not exist` on 2026-12-21 (read-only
browser lookup). No existing registration was observed; availability
remains subject to registry naming/reservation rules and the future release
check. No name reservation or upload was attempted.

## Audit disposition register (historical, not new certification)

| ID | Original finding / disposition | Evidence | Residual limitation / maintainer decision |
| --- | --- | --- | --- |
| C01 | Nominal RX tail could purge unexpected bytes; explicit final observation | [TMC-21](TMC-21.md) | Qualified functional scope; physical transcript limits retained |
| C02 | Recovery used insufficient anchoring; fresh bounded interval | [TMC-21](TMC-21.md) | Qualified functional scope, no replay |
| C03 | Unbounded ESP HAL RX path; bounded RX and overflow-specific reset | [TMC-22](TMC-22.md) | Target T06 reported PASS, not arbitrary silicon proof |
| C04 | TX completion provenance; packet submission and independently bounded cancellation | [TMC-22](TMC-22.md) | Physical timing still instrument-dependent |
| C05 | Clock regression across operations; lifetime monotonic latch | [TMC-21](TMC-21.md) | D6 physical non-replay BLOCKED; maintainer accepted lack of logic analyzer |
| C06 | Conservative operation reservation; retained after alternatives analysis | [TMC-24](TMC-24.md) | No physical timing claim; merged |
| C07 | Adapter timing/echo mismatch; fixed-profile consistency checks | [TMC-22](TMC-22.md) | Nominal configured baud is not a measurement; merged |
| C08 | Initialization lacked logical IOIN identity checks; version/straps verified | [TMC-23](TMC-23.md) | Cannot exclude duplicate physical addresses; merged |
| C09 | Distinguish model, target functional and physical evidence | [TMC-22](TMC-22.md) | Instrumental reservations explicitly retained |
| C10 | Missing stationary AT1 opportunity; basic now includes stationary run-current checks | [TMC-23](TMC-23.md), [R1](TMC-23-R1.md) | No physical AT1/AT2 guarantee; operator accepted functional test |
| C11 | STOP sampling and cleanup; inhibit before zero write, no replay | [TMC-23](TMC-23.md) | Software STOP not emergency cutoff; merged |
| C12 | Conversion/threshold event units; reference vectors and explicit DEDGE units | [TMC-23](TMC-23.md) | Nominal thresholds not measured motion; merged |
| C13 | Register/pin/W1C semantics; check SPREAD and document expert trim | [TMC-23](TMC-23.md) | Accepted write not physical response; merged |
| C14 | Communication states; recovery and new Bus evidence lifetime | [TMC-23](TMC-23.md) | Ready is communication only; merged |
| C15 | Register mirror footprint; compact state with preserved API | [TMC-24](TMC-24.md) | 3840-byte reduction measured on qualified implementation; merged |
| C16 | Oracle dependence; independent vectors and mutation tests | [TMC-24](TMC-24.md), [TMC-25](TMC-25.md) | M13/M14 complementary oracle retained; merged |
| C17 | Missing publication license and metadata; MIT and metadata prepared | This report | Maintainer license approved; provenance and exact dependency review pending |
| C18 | Archive not autonomous; exclude nested-package-only tests, preserve autonomous oracle | [TMC-25](TMC-25.md) | Historical 133 standalone tests each profile; new archive replay pending |
| C19 | Xtensa reproducibility; pinned toolchain and ELF selection matrix | [TMC-25](TMC-25.md) | Historical 71 ELF checks; not bitwise reproducibility |
| C20 | Public API and example documentation; current entry points, limits and release procedure | This report | Independent full API/documentation review and compile checks pending |

Historical maintainer acceptance is recorded by the merged PRs #21–#25;
the independent evidence and original campaign limitations are not replaced.
No new physical or independent qualification is claimed in this increment.

## Expected package inventory

Derived from the qualified Git tree and revised explicit Cargo include list,
not a measured Cargo archive inventory. Cargo may normalize the manifest and
generate Cargo.toml.orig and .cargo_vcs_info.json. Confirm the full actual
list from cargo package --list and extracted archive before acceptance.

- `CHANGELOG.md`
- `Cargo.lock`
- `Cargo.toml`
- `LICENSE`
- `README.md`
- `docs/architecture.md`
- `docs/esp-integration.md`
- `docs/esp-s3-uart-gpio.md`
- `docs/limitations.md`
- `docs/references.md`
- `docs/release.md`
- `docs/reproducible-builds.md`
- `docs/usage.md`
- `rust-toolchain.toml`
- `src/adapter/echo_capture.rs`
- `src/adapter/esp.rs`
- `src/adapter/mod.rs`
- `src/adapter/probe_frame.rs`
- `src/adapter/qualification.rs`
- `src/adapter/qualification_model.rs`
- `src/adapter/request.rs`
- `src/adapter/rx.rs`
- `src/adapter/tx.rs`
- `src/address.rs`
- `src/bus.rs`
- `src/config/mod.rs`
- `src/crc.rs`
- `src/datagram.rs`
- `src/decoder.rs`
- `src/diagnostics/mod.rs`
- `src/driver.rs`
- `src/helpers/current.rs`
- `src/helpers/microsteps.rs`
- `src/helpers/mod.rs`
- `src/helpers/timing.rs`
- `src/helpers/velocity.rs`
- `src/lib.rs`
- `src/registers/mod.rs`
- `src/transport.rs`
- `tests/config.rs`
- `tests/diagnostics.rs`
- `tests/esp_echo.rs`
- `tests/helpers.rs`
- `tests/independent_tmc24.rs`
- `tests/integration.rs`
- `tests/protocol.rs`
- `tests/registers.rs`
- `tests/tmc24_datasheet.rs`
- `tests/transport.rs`
- `tests/uart_qualification.rs`
- `tests/uart_request.rs`
- `tests/uart_rx.rs`
- `tests/uart_rx_reset.rs`
- `tests/uart_tx.rs`

## Qualification gate

| Control | Implementation status |
| --- | --- |
| A01 | BLOCKED — complete rights and transitive dependency license/notice review pending; direct optional release manifests verified |
| A02 | PASS decision — MIT only; copyright IOBEWI |
| A03 | Prepared; cargo metadata check pending |
| A04 | PASS observation — exact name absent in registry API on 2026-12-21; recheck before release |
| B01 | README revised against qualified source; independent review pending |
| B02 | Generic Markdown snippets submitted to the standalone consumer compile gate; pending execution |
| B03 | Existing Xtensa examples preserved; matrix pending |
| B04 | Strict Rustdoc pending |
| B05 | Relative paths checked by source inventory; external link verification pending |
| B06 | Limits documented; independent review pending |
| C01–C04 | Archive/license presence/extracted tests/consumer checks strengthened; execution pending |
| D01 | Driver source/lockfile identity to be checked by final commit comparison |
| D02–D03 | Historical 181 tests and existing GitHub CI must be replayed |
| E01–E03 | Twenty dispositions mapped; C17/C20 final closure pending |
| F01 | Root and nested publish = false retained; package gate includes check |

No local Rust/Cargo or Espressif compiler was available in the implementation
environment, and direct Git transport was unavailable. Existing CI must be
checked on the exact candidate; any unavailable execution means BLOCKED,
not PASS. No compiler, linker, package, hardware or independent result is
inferred from source inspection. Keep PR #26 Draft. No tag, release, upload,
IDLab, flash or motor movement. See [release procedure](../docs/release.md).
