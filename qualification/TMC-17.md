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

## A — Report received (2026-12-18)

Independent qualifier reported 12/12 conforming running trials,
78/78 RMS lines, with the original TMC-16 image and its IDLab history
(no new flash readback). Campaign 34533a22c33a4bb599388f7ff3882788.
The operator heard a whistle in 7/7 SpreadCycle trials, and in 0/5
StealthChop trials, including the A-B-A comparisons on both motors.
At 30 rpm LEFT, 300 mA, SpreadCycle measured 22.34 mg while StealthChop
measured 97.88 mg without the whistle. Absolute acoustic level, pitch,
source, onset and per-trial rotation observations were not recorded;
A0 acoustic verdict unknown. The report also notes open-load indicators
at low speed/standstill in SpreadCycle (not conclusive of an open circuit).
Raw evidence remains in the qualifier's workspace and has not been
independently copied into this repository.

## B — Controlled SpreadCycle tuning

The existing vibration binary adds a single trial command:

    LISTEN <nonce> <node> <rpm> <profile>

Node 0 or 1, positive 10 or 30 rpm only, fixed 1/16 interpolated and
300 mA requested run RMS (150 mA requested hold). IRUN=8, IHOLD=3,
GCONF=0xe4, PWMCONF=0xc10d0024. No arbitrary register access, profile
combinations, speed zero or additional current field. The selected profile
is not persistent: every subsequent motion command explicitly applies its
own configuration. A BASE command does not move or reconfigure either node.

| Token | Raw TOFF | Raw HSTRT | Raw HEND | Final CHOPCONF |
| --- | ---: | ---: | ---: | --- |
| ref | 3 | 5 | 0 | 0x14030053 |
| toff2 | 2 | 5 | 0 | 0x14030052 |
| toff4 | 4 | 5 | 0 | 0x14030054 |
| hstrt3 | 3 | 3 | 0 | 0x14030033 |
| hstrt7 | 3 | 7 | 0 | 0x14030073 |
| hend2 | 3 | 5 | 2 | 0x14030153 |

HSTRT is the register code (effective increment = code+1), HEND is
the register code (effective end = code-3). TOFF=2/3/4 corresponds to
about 7.33/10/12.67 microseconds of slow decay at nominal 12 MHz; not
a predicted or measured chopping period. See datasheet rev 1.09 section
7 and ADI AN-001. These are experimental adjacent settings, not tuned
or guaranteed electrical profiles. All other register fields and
protection settings remain unchanged. Current ripple and real peak current,
losses, and thermal behavior may change and are not measured here.

The original TMC-16 motion lifecycle is reused: apply config and verify
readback inhibited; 500 ms stationary, then confirmed VACTUAL and 500 ms
running settling, 2997 pairs at 10 rpm or 1024 at 30 rpm; inhibit first
on completion or interruption, confirm VACTUAL zero and report. No PWM
or UART polling changes. ACOUSTIC records the profile and raw field
codes, in addition to original POINT, TRIAL, CONFIG, diagnostics and
statistics. Legacy commands keep their original profile semantics.

### B1 — Software and inhibited qualification

1. Root fmt, clippy, tests and RISC-V. Example locked tree, fmt, clippy,
   Xtensa build of vibration and image descriptor. Verify no change in
   core, adapter, locks or other binaries.
2. Independent oracle verifies all six exact CHOPCONF words, one-field
   difference, equal remaining prepared configuration, fixed current,
   24 valid command combinations, rejects (zero/negative/other speed,
   unknown or combined profile, arbitrary word, invalid node/nonce,
   extra fields and trailing byte) and no automatic replay.
3. Deliver only vibration via IDLab after usual target/partition/hash
   checks and operator permission. Confirm boot and idle inhibition.
   Test invalid LISTEN commands (no arming) and BASE.

### B2 — Interactive screen

Exactly one command per operator authorization, exactly one observation
before proceeding; same precautions as A. Use node 0, 10 rpm, all at
300 mA. Begin with reference, then bracket each variant with references:

    ref, toff2, ref, toff4, ref, hstrt3, ref, hstrt7, ref, hend2, ref

Do not automate this list. Stop on abnormal motion, unexpected sound,
overheating, diagnostics fault, or missing/incomplete capture. Report
acoustic change relative to adjacent reference: less / same / more /
uncertain; also whistle present/absent and actual observed rotation.
If no convincing improvement, report that rather than choosing a winner.
If a promising profile is found, request further individual authorization
to repeat reference / candidate / reference on node 1 at 10 rpm and on
both motors at 30 rpm, with valid motion and diagnostics. Verify STOP
during one authorized trial, then a later legacy RUN to demonstrate
the original configuration is restored when reapplied. Do not select
an optimum solely from subjective sound or IMU RMS; retain both results.

Any additional settings or combined profiles require a revised protocol
and maintainer change. No automatic sweep, no new binary, no direct
bare-register commands. Physical current, acoustic frequency, thermal and
under-load validation remain outside this campaign. No claim that a
whistle-free profile is production-ready.

## Final report and closure

Phase B2 report received from the independent qualifier, candidate
`af34b016ba9065a30aa9c26d45a340c82fef4492`. All 12 reported completed
executions were conforming for the profile readback, 13 configuration
writes/IFCNT, POINT, TRIAL, VACTUAL 746 then zero, SpreadCycle mode,
diagnostics and recalculated RMS. No raw captures were transferred to
this repository. B2 was conducted on LEFT at 10 rpm, 300 mA requested.

| Variant | CHOPCONF | Subjective result relative to neighboring reference |
| --- | --- | --- |
| toff2 | 0x14030052 | No audible improvement |
| toff4 | 0x14030054 | No audible improvement |
| hstrt3 | 0x14030033 | No audible improvement (two executions) |
| hstrt7 | 0x14030073 | No audible improvement |
| hend2 | 0x14030153 | No audible improvement |

Six reference acceleration RMS results were reported within 19.86–20.85 mg;
no convincing difference in chassis vibration was found for the variants.
The corrected hstrt3 results were 20.27 and 19.99 mg. The operator's final
global observation was that the whistle remained present. The individual
B2-11 rotation and detailed acoustic observation were not separately
recorded. The exact acoustic source/frequency and current waveform remain
unmeasured.

Process deviation: the qualifier's script transmitted B2-6 a second time
without separate local authorization. Both completed logs were reported
conforming; the qualifier reports removing automatic resend before B2-7.
This is a test-execution deviation, not an observed driver fault.

| Item | Disposition |
| --- | --- |
| Phase A mode association | Reproduced: 7/7 SpreadCycle, 0/5 StealthChop2 |
| Phase B2 completed executions | 12/12 reported conforming logs |
| Acoustic improvement | None demonstrated; no winning profile |
| Candidate retest at 30 rpm and on RIGHT | Not applicable: no winner |
| B2-12 LISTEN interruption via STOP | Not run; campaign ended by operator |
| B2-13 subsequent legacy RUN / profile restoration | Not run; campaign ended by operator |
| Production transport, current waveform, acoustic level, torque and thermal qualification | Not established |

**Decision (operator, 2026-12-18): end TMC-17 without further physical tests.**
The acoustic investigation is concluded with a negative tuning result;
this is not a full B2 PASS. The original TMC-16 profile remains unchanged,
no tuning recommendation is made, and LISTEN remains an experimental bench
command. Prior TMC-16 STOP observations do not constitute a new physical
qualification of LISTEN interruption or subsequent restoration.

**Known limitation:** SpreadCycle can produce an audible whistle with the
tested motors/driver assembly, even when the rotation is smooth. Prefer
StealthChop2 for quiet low-speed operation when other application constraints
allow it. Do not generalize the observation to all hardware or all settings.
The target was a useful subjective observation, not an objective acoustic
or production certification. No merge by the independent qualifier.

## C — Final speed-only acoustic check (authorized extension)

After phase B closure, the operator requested one last check to find out
whether the audible SpreadCycle whistle disappears with increasing speed,
and approved a maximum of 60 rpm. This is a separate narrow extension of
the test envelope, not reopening the chopper parameter optimization.
No further tuning profiles or full sweeps.

Extend LISTEN only for `node=0`, `profile=ref`, at exactly 40, 50 and
60 positive rpm. Keep 300 mA requested run RMS, 1/16 interpolation,
CHOPCONF 0x14030053, GCONF 0xe4, PWMCONF 0xc10d0024. Both original
LISTEN speeds (10, 30) and profiles remain unchanged, and RUN / COMPARE
remain limited to their previous bounds. No new firmware binary.
A higher-speed acoustic trial uses the original minimum 1024 fresh pairs
(~2.46 s at nominal 416 Hz), giving more than one nominal revolution
at these speeds, plus the same stationary/running settling and inhibition
lifecycle. No acceleration ramp, no mechanical speed feedback; nominal
velocity is not proof of actual rotation or absence of lost steps.

| ID | Command (nonce omitted) | Nominal VACTUAL | Pairs |
| --- | --- | ---: | ---: |
| C0 | LISTEN 0 30 ref | 2237 | 1024 |
| C1 | LISTEN 0 40 ref | 2983 | 1024 |
| C2 | LISTEN 0 50 ref | 3728 | 1024 |
| C3 | LISTEN 0 60 ref | 4474 | 1024 |

Before delivery: verify diff scope, root fmt/clippy/tests/RISC-V, locked
example fmt/clippy/Xtensa build of vibration and image descriptor.
Independent oracle: exact accepted speeds and codes, profile/node
restriction at >30 rpm, unchanged former commands, counts and gate.
Invalid LISTEN 61/100 rpm, negative speed, right node at high speed,
non-reference profile at high speed, and ordinary RUN >30 rpm must be
rejected with no motion. Check idle inhibition after approved IDLab
delivery; use the existing precautions in phases A/B.

Proceed C0, C1, C2, C3 only while local operator confirms robot secured,
wheels clear, independent motor supply cutoff reachable, no abnormal
motion/heating/noise, and authorizes each individual command. A failed
rotation or apparent stall is not an acoustic improvement and ends the
trial. Do not execute automatically or retry; confirm return to inhibited
COMMAND_WAIT, diagnostics and valid captured data after every run.
Ask for audible whistle absent / present / uncertain, whether it is
less/same/more apparent than C0, and actual motion. If no whistle is heard,
report the tested point and, if authorized, repeat the adjacent last
audible point and first apparently inaudible point; no new intermediate
speed or >60 rpm without a separate decision and reviewed code.
If it remains audible at all tested speeds, record that it did not
disappear within 30–60 rpm. Hearing alone cannot distinguish true acoustic
cessation from masking by other noise. Do not infer a universal
transition speed or guarantee silence. End investigation after reporting.
The previous B2-12/B2-13 disposition remains not run.

### C — Final results and disposition

Independent qualifier reported four conforming completed logs on candidate
`01613fa39e7a760c5a87c0c28a0e9ffe940465be` (image b99a84f6…).
All four VACTUAL values and subsequent zero, CHOPCONF 0x14030053, GCONF
0xe4, 13 configuration writes, POINT/TRIAL, 1024 samples, final inhibition
and diagnostics were reported conforming. RMS was independently recalculated
on 24/24 VIB lines. One command per trial was reported. Evidence remains
in the qualifier's workspace; raw captures were not transferred here.

| ID | Nominal rpm | VACTUAL | Whistle (operator) | Accel. RMS (mg) | Gyro RMS (deg/s) |
| --- | ---: | ---: | --- | ---: | ---: |
| C0 | 30 | 2237 | Present | 23.7 | 0.300 |
| C1 | 40 | 2983 | Present | 56.3 | 0.480 |
| C2 | 50 | 3728 | Present | 103.1 | 0.690 |
| C3 | 60 | 4474 | Present | 56.0 | 0.415 |

No disappearance of the audible whistle in the tested range; do not
extrapolate beyond 60 rpm or infer a universal transition speed.
Phase C is concluded by the operator without further acoustic tests.
No tuning winner. The previous physical LISTEN STOP/reapply omissions
(B2-12/B2-13) remain documented, and no new full production PASS is claimed.
The qualifier additionally reported that a B1.3 valid command with a
trailing octet was rejected with no movement; the corrected B2-6 numbers
and duplicate execution are already recorded above.

### Separate finding: startup position transient (open)

The operator explicitly observed a jump at startup in C2, resembling
rotor realignment. C1/C3 regular rotation and heating were not separately
confirmed. C2's higher RMS is an association only: the acquisition
starts after the running settling interval and its summary cannot
identify a transient at startup, measure rotor angle, establish resonance
or prove a causal mechanism.

The bench applies configuration on each trial; it briefly enables the
target at zero velocity, inhibits, writes VACTUAL, then re-enables; after
a trial it inhibits before the zero-velocity write. This deliberately
prioritizes bench inhibition, not position continuity. Loss of holding
torque, possible electrical phase advancement during inhibition, and
abrupt acceleration are separate hypotheses. No source-level proof of
the cause or mechanical displacement magnitude currently exists.

This finding is outside acoustic closure but is relevant to CNC/open-loop
positioning. Before claiming position retention, qualify a separately
authorized STEP/DIR session with a single initial configuration, stopped
STEP generation while keeping ENN low and nonzero IHOLD during normal
idle, and controlled restart without reapplying configuration or
toggling ENN. Compare to inhibited restart at the same electrical
position; log MSCNT, MSCURACT, relevant diagnostics and commanded steps,
and use independent physical position observation/measurement. Test
normal hold separately from release, reset and fault paths. A driver
readback or step count is not actual rotor feedback. Do not retain or
resume an absolute position after unverified motion; re-home or use
independent position feedback. The existing independent motor cutoff
and fault inhibition must not be weakened. See TMC2209 datasheet rev
1.09 section 3.6.1 (position recovery) and section 5.3 (sequencer reads).
No implementation or new motion authorized by this report.
