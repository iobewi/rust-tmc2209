# TMC-23: Clarify motor startup, register semantics and bus state

**Draft — implementation not started.**

Independent pre-publication audit follow-up: **C08, C10, C11, C12, C13, C14**.

## Objective
Correct startup and API contract gaps identified in the blind audit. Preserve the separation of communications state and physical motor safety.

## Work
- **C08 (open question):** verify IOIN.VERSION, address straps and initialization ordering; distinguish observed identities from proof of physical uniqueness.
- **C10 (major):** review StealthChop2 AT1 requirements before first movement in basic. Establish a documented stationary initialization sequence consistent with the datasheet (including current and dwell requirements); avoid claiming physical tuning merely from a software delay. Keep the example minimal and explicit.
- **C11 (minor):** document BOOT/STOP sampling between transactions, missed brief presses, and absence of physical emergency-stop guarantees. Review bounded stop behavior and independent inhibition.
- **C12 (minor):** clarify DEDGE conversion units and hysteresis/threshold conventions; add independent arithmetic boundary vectors.
- **C13 (minor):** review FactoryConf expert write, GSTAT write-one-to-clear semantics (accepted write versus observed cleared state) and masked GCONF/SPREAD readback; document or correct as appropriate.
- **C14 (minor):** review faulted bus transport ownership/recovery and make Ready explicitly a communications state, not proof of motion readiness; provide a safe ownership/recovery path if justified.

## Acceptance
- Independent datasheet-based register/conversion cases and tests for startup ordering, failure before activation, zero/STOP cleanup, reset-induced loss of confidence, W1C and readback semantics.
- Example builds at 230400 baud, retains the explicit fresh BOOT authorization and does not issue nonzero motion on any failed precondition.
- No claim about rotor position, AT1 success, physical synchronism or stop latency based solely on software. If motor validation is necessary, propose a separate supervised mandate first.

## Common constraints
- Audit baseline: `d8035dc93efcd97a9b40158bd5bb89fc45f394bf` (main, after TMC-20). Finding IDs refer to the independent pre-publication audit, not the historical qualification verdicts.
- This is a planning-only draft. No implementation or validation is claimed yet. Rebase onto the then-current main before implementation; do not merge on the basis of this document.
- Preserve no_std, allocation-free core and existing qualified behavior unless a specific documented contract change is needed. No unrelated refactor or silent weakening of checks.
- For code changes: independent regression oracle/reproducer (fails before, passes after), format, strict Clippy, debug/release tests, RISC-V check; build affected ESP32-S3 binaries with the pinned/known-working toolchain. Record exact candidate SHA and results. Independent review before ready-for-review/merge.
- No flash, IDLab access, movement or physical qualification without separate authorization. Distinguish software evidence from hardware evidence; D6 remains BLOCKED until measured/proven.

