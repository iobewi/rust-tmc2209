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
