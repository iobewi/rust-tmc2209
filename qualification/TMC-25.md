# TMC-25 — Cargo package integrity and reproducible ESP32-S3 builds

**Implementation candidate; independent qualification and maintainer acceptance pending. PR #25 remains Draft.**

Base: `9e2eac6ffb786f99bb8584c083d0ed51d34940ed` (main after TMC-24).
Original PR head: `21f90879a461adb6ce04d9701eba432f586c52ae`.
Updated with main before implementation. C18, C19 and TMC-24 M13/M14 only.
Code candidate remote: `fc3a45dc6bb83c10f78d78ff9ba36b45957a4a30`.
Local tested commit: `1758675db2b316b98ef0beab74f130d64d700583`.
Both full Git trees: `ee04aa5d68f013f2db05bb1bb144e531289b53c4`.
Remote fetched and verified identical by git diff. The subsequent
documentation/evidence-only commit changes no build or test input.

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

[Archive contents](tmc-25/package-list.txt) list 52 files;
[normalized Cargo manifest](tmc-25/package-normalized-Cargo.toml) confirms publish=false;
[tracked exclusions](tmc-25/excluded-tracked-baseline.txt) lists
the tracked files (including evidence) which are not distributed.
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

Clean local installation from the three pinned, SHA-256 verified
release archives into an empty directory with an isolated rustup home:
PASS, [installation log](tmc-25/install-clean.txt). Offline installation
took about 1 min 43 s. The full [Xtensa matrix](tmc-25/xtensa-checks.txt)
ran from fresh build directories using the same qualified tools; 71 ELF
artifact validations across all configurations, including the two
explicit selections and nine bins in uart-qualification. All strict
Clippy checks passed. The 71 historical RWX linker warnings were retained
and no linker error occurred. Local elapsed time approximately 4 min 41 s
for the entire matrix, including initial dependency compilation; one job
uses the same Cargo target directory for compatible dependencies rather
than rebuilding the full dependency graph for every feature. Each Cargo
artifact ledger is checked independently; dedicated bins are absent
from normal configurations. GitHub clean CI run
[317](https://github.com/iobewi/rust-tmc2209/actions/runs/50659083826)
on the exact code candidate: both jobs completed SUCCESS.
[Host/package job](https://github.com/iobewi/rust-tmc2209/actions/runs/50659083826/job/156317607446)
completed in about 26 s including both mutation detections;
[Xtensa job](https://github.com/iobewi/rust-tmc2209/actions/runs/50659083826/job/156317607195)
completed in about 4 min 7 s including clean toolchain installation,
71 linked ELF checks, ten feature profiles and 71 historical RWX
warnings. Both jobs emitted a GitHub runner Node.js 20 deprecation
warning for the SHA-pinned checkout v4 action; the runner used Node 24.
This did not prevent success. The report-only commit may trigger a
further CI run; it does not change compiled inputs. Independent
qualification is pending.

## Qualification ledger

| IDs | Implementation evidence |
|---|---|
| A01–A08 | PASS local, see isolated package report |
| A09 | PASS, complete checkout 181 tests debug/release |
| B01–B07 | PASS local, fresh installation and all builds/ELF checks |
| B08 | PASS, clean hosted CI run 317, both jobs successful |
| C01–C04 | PASS local, original oracle and two assertion-failing mutations |
| D01–D03 | PASS local, no production source change; 180 retained; publish=false |

No flash, run, IDLab, or physical validation. D6 historical reserve unchanged.
No publication, merge, or TMC-26.
