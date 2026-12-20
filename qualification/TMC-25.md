# TMC-25 — Cargo package integrity and reproducible ESP32-S3 builds

**Implementation candidate; independent qualification and maintainer acceptance pending. PR #25 remains Draft.**

Base: `9e2eac6ffb786f99bb8584c083d0ed51d34940ed` (main after TMC-24).
Original PR head: `21f90879a461adb6ce04d9701eba432f586c52ae`.
Updated with main before implementation. C18, C19 and TMC-24 M13/M14 only.

## C18 — package

Local baseline Cargo 1.100.1 package verification passed (111 files),
but `cargo test --locked --offline` in the extracted archive failed to
compile motion_plan and console_order because Cargo excludes the nested
ESP32-S3 package. See [baseline generation](tmc-25/baseline-package.txt),
[contents](tmc-25/baseline-package-list.txt) and [failure](tmc-25/baseline-tests.txt).

The package uses an explicit inclusion policy, retaining source, Cargo
manifest/lock, README, user docs, toolchain selector and autonomous tests.
Qualification archives, CI files and nested ESP32-S3 sources remain in
Git. Seven repository-only test files remain in the root Cargo test
suite but are excluded from the archive: basic_session, bench_profiles,
console_order, motion_plan, uart_profile, uart_request_profiles and
vibration_plan. The original uart_request.rs was split: two standalone
parser tests are distributed; seven tests dependent on actual ESP UART
profiles stay in Git. All nine names and assertions are preserved.
No driver source or lockfile changes. No change to version/license/publication.

[Archive manifest](tmc-25/package-list.txt) lists 52 files;
[tracked baseline exclusions](tmc-25/excluded-tracked-baseline.txt) lists
the files tracked before evidence was added which are not distributed.
Cargo generated its normalized manifest and VCS metadata.
The archive is 475.8 KiB uncompressed / 103.7 KiB compressed in the
local run; metadata paths may change sizes slightly. The package
contains no qualification capture or example dependency.
[Isolated validation](tmc-25/package-checks.txt) ran debug/release
(133/133 each), RISC-V check/build, strict rustdoc, independent no_std
consumer check on host and RISC-V. Cargo emits seven intentional
repository-only test exclusion warnings and the existing missing-license/
metadata warning (publication decisions are TMC-26).

## M13/M14 — source provenance

Original independent oracle `independent_tmc24.rs` recovered from the
TMC-24 independent qualifier's evidence directory, SHA-256
`638a675b9aeb3c7bdf9a2a72c754ac6cfad7e2ce308647a49570347c09b7de27`.
The historical report records its four-node lifecycle and both mutations.
The file is integrated in tests/independent_tmc24.rs with formatting,
comment correction (four nodes) and unused imports removed; no oracle
assertions changed. It uses public contracts and independent CRC.
M13 aliases addresses 2/3 to 0/1 when reading shadow; M14 skips node 3
when resetting mirrors during initialize. Both detected by the original
four-node regression through expected assertion failures, not compiler
errors. [Replay evidence](tmc-25/mutations.txt). The replay script applies
each mutation only in a temporary copy. Neither mutation is present in
the final candidate. All 180 historical tests + one new scenario pass
in [debug](tmc-25/host-debug.txt) and [release](tmc-25/host-release.txt).

## C19 — toolchain and CI

See [reproducible builds](../docs/reproducible-builds.md). Installation
pins Espressif Rust 1.97.0.0 (rustc 8ea53bcd7), rust-src, and GNU Xtensa
esp-16.1.0_20260609 via exact release asset hashes. Root and archive
use Rust/Cargo 1.100.1; both locks unchanged. The CI builds and links
six historical binaries, explicitly selects basic and the probe,
and includes ten historical profile/qualification configurations.
Cargo artifact ledgers and readelf enforce expected ELF targets and
qualification-bin isolation. No build cache used on GitHub Actions.
Functional reproducibility is required; bitwise reproducibility has not
been established.

Local toolchain installation and Xtensa matrix evidence are in progress
at the time of this implementation commit. Clean hosted CI and
independent qualification are not yet claimed.

## Qualification ledger

| IDs | Implementation evidence |
|---|---|
| A01–A08 | PASS local, see isolated package report |
| A09 | PASS, complete checkout 181 tests debug/release |
| B01–B08 | Pending complete clean installation, matrix, and hosted CI |
| C01–C04 | PASS local, original oracle and two assertion-failing mutations |
| D01–D03 | PASS local, no production source change; 180 retained; publish=false |

No flash, run, IDLab, or physical validation. D6 historical reserve unchanged.
No publication, merge, or TMC-26.
