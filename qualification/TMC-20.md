# TMC-20 — Basic usage example

Software-only collective independent review. Base: a7e073bf05d2d79f95fa20b724974906a222cd0b.
No flash, IDLab, motor movement or hardware campaign. No changes or merge
by reviewers. Audit only the new default example and documentation.
Verify unchanged library, existing binaries, timing profiles, dependencies
and locks. Check default-run=basic and 230400/full transcript regardless
of benchmark features; compare configuration, wiring, gate, budgets and
velocity conversion with TMC-14/18/19 qualified paths. Audit inhibition
before initialization, fresh authorization, preflight, bounded waits,
normal/abort/error cleanup, no logging while enabled, no retry after
uncertain writes, and explicit physical/panic/stop limitations.

Run root fmt, locked Clippy (-D warnings), debug/release tests and RISC-V
check; example fmt, locked Xtensa Clippy/build for basic and all default
binaries. No hardware evidence is claimed for the assembled example.
Report findings with severity, file/line, reproduction and PASS/FAIL/BLOCKED.
Consolidate independent reviews before maintainer decision.

## R1 — documentation-only correction

Initial collective review on 0c8daf728acd26d26e71a810b789a609aafa628e returned FAIL (B1): the historical probe procedure selected the new motion firmware through default-run. All software checks passed, including 116 tests and six Xtensa binaries using Espressif Rust 1.97.0.0. Espressif Rust 1.100.0.0 linker failure was also reproduced on the base probe and is not attributed to this PR.

Verify explicit --bin tmc2209-s3-probe for probe build/run, explicit --bin basic for an exclusive example build, and the distinction between cargo run default selection and cargo build all eligible binaries. Check nominal duration, external inhibition, STEP/SPREAD preconditions, BOOT polling and panic limitations. Verify only comments and documentation changed since the initial candidate. Replay the original software controls, including explicit builds of basic and probe; inspect Cargo metadata and runner statically, never execute cargo run or flash. No new hardware campaign.
