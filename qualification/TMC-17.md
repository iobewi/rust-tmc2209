# TMC-17 — Audible noise investigation

## Purpose

Investigate the audible whistle reported during TMC-16 and determine whether
it follows the regulation mode, speed or requested current. Use Lionel's
direct hearing as the acceptance observation; no microphone, spectrum
analyzer or new hardware is required for this initial subjective comparison.
An ear-only comparison cannot establish the exact frequency, sound pressure,
or prove the microscopic acoustic mechanism. Current-chopper induced motor
noise is a hypothesis, not a finding (see ADI [AN-015](https://www.analog.com/en/resources/app-notes/an-015.html)
and [AN-001](https://www.analog.com/en/resources/app-notes/an-001.html)).

## A — Diagnosis with the already-qualified TMC-16 image

Use the existing vibration firmware from TMC-16 (qualified source
378c42f493c936b2b8558e126a211462db5438b1). Do not build, flash, reset or
change configuration outside the existing commands if the current image
identity and state can be verified. Otherwise stop and report the blocker.
Keep the TMC-16 wiring, 12 V motor supply, current envelope, safety rules
and IMU settings. Robot raised, secured, wheels clear, operator present
with independent motor power cutoff. See [TMC-16](TMC-16.md).

Claude uses IDLab physical UART0 at 115200 baud. Before each individual
motion command, announce the exact point and obtain Lionel's permission;
send exactly one line with the fresh nonce and no trailing input after LF.
Do not use COMPARE or SWEEP, do not pipeline commands, and do not replay a
failed command automatically. Wait for the complete result and
COMMAND_WAIT with both drivers inhibited, then ask for Lionel's observation.
Do not send the next action until he responds and authorizes it. The operator
may stop at any time; STOP is not an emergency stop. Abort if unexpected motion,
stall, abnormal heating, fault, or an incomplete capture is observed.

First establish an inhibited baseline (BASE). Listen from a fixed position
at comparable distance with the same surroundings. Distinguish the brief
500 ms energized stationary interval, the running interval and the fully
inhibited interval if perceptible. The stationary interval is too short
to conclude absence of noise when not heard. Do not touch the apparatus
or change its mounting during motion.

### A1 — Controlled comparison (one row at a time)

All RUN commands below insert the current nonce immediately after RUN.
They are listed in order, not an unattended script. Node 0 is LEFT, node 1
is RIGHT. Every RUN uses 1/16 interpolated, with the qualified
CHOPCONF 0x14030053 and PWMCONF 0xc10d0024. Current values are requested
RMS levels, not measured current.

| ID | Command (nonce omitted) | Purpose |
| --- | --- | --- |
| A0 | BASE | Inhibited acoustic/environmental reference |
| A1 | RUN 0 16 10 stealth 300 | Reference |
| A2 | RUN 0 16 10 spread 300 | Change only regulation |
| A3 | RUN 0 16 10 stealth 300 | Return to reference |
| A4 | RUN 0 16 5 spread 300 | Low-speed whistle |
| A5 | RUN 0 16 20 spread 300 | Change only speed relative to A2/A4 |
| A6 | RUN 0 16 30 spread 300 | Higher-speed comparison |
| A7 | RUN 0 16 30 stealth 300 | Change only mode at 30 rpm |
| A8 | RUN 0 16 10 spread 200 | Change only current relative to A2 |
| A9 | RUN 0 16 10 spread 400 | Change only current relative to A2 |
| A10 | RUN 1 16 10 stealth 300 | Other motor reference |
| A11 | RUN 1 16 10 spread 300 | Replicate A2 on other motor |
| A12 | RUN 1 16 10 stealth 300 | Return to reference |

At every point record the command, nonce/capture reference, actual observed
rotation, non-target motor stationary, result (finished/aborted/fault),
whistle verdict (none / faint / clear / strong / uncertain), perceived
pitch change (higher / lower / same / uncertain), occurrence (stationary
interval / running / stopped / uncertain), and perceived source (motor /
module / supply / uncertain). Record any abnormal sound, jerk or heating
separately. Do not equate vibration RMS with acoustic loudness. If an
observation is missing, record it as unknown rather than inventing it.

Check the same POINT, CONFIG, VACTUAL, IFCNT, diagnostics and WINDOW/VIB
invariants as TMC-16 for each single RUN. Maintain existing speed/current
bounds. Preserve console and reported observations with timestamps and hashes.
Report reproducible associations, and alternatives not ruled out; do not
infer a definite electrical or mechanical origin without supporting evidence.

## B — Conditional tuning (not implemented in phase A)

After the A report, the maintainer decides whether a tuning experiment is
needed. If a SpreadCycle-dependent whistle is reproduced, a separate
reviewed implementation/addendum on this PR may extend the existing vibration
binary to select a small allowlist of chopper profiles, with one parameter
changed per trial (TOFF, HSTRT or HEND), retaining the validated current
and speed envelope and comparing against the original profile before/after.
No arbitrary register writes, no tuning while enabled, no unbounded
energization, no new binary. A longer stationary test, if genuinely needed,
requires an explicit bounded command and independent qualification; zero
speed must not be sent to the existing RUN parser.
No new physical tests for B before the revised candidate and protocol are
reviewed. Lower noise alone does not establish improved current regulation,
torque or thermal behavior; reject abnormal motion and verify diagnostics
and vibration. Current and temperature instrumentation remain outside the
scope unless separately agreed.

## Closure

Document the audible comparison in A. If tuning is required, complete B
and report the resulting subjective improvement or remaining limitation.
The target is a useful, repeatable acoustic observation and documented
recommendation, not an objective acoustic or production certification.
No merge by the independent qualifier. No code change in phase A.
