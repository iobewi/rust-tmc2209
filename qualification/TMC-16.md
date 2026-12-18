# TMC-16 — Regulation, current and speed comparison

## Scope and prerequisites

The last experimental functional motor-drive comparison on the TMC-15 bench.
Use the same ESP32-S3, two BTT TMC2209 V1.3, 42SHDC3025-24B motors,
12 V bus, MinIMU-9 v5, GPIO and IDLab wiring defined in [TMC-15](TMC-15.md).
Raised and secured robot, unobstructed wheels, local operator and independent
motor supply cutoff. Explicit authorization before every motion command. No
automatic motion, no BOOT/RESET button use, no unattended tests. STOP is not
an emergency stop. No production transport/safety/current/thermal/acoustic
qualification. A stall or uncertain torque at reduced current means stop,
do not increase current without authorization.

The existing vibration binary is extended; no other firmware is added.
Historical BASE, RUN (without optional arguments), SWEEP, STOP semantics and
1024-pair sampling are preserved. No TMC core, adapter or dependency changes.

## Commands

Use the current eight-digit challenge from COMMAND_WAIT, physical UART0
115200 8N1 with LF or CRLF.

- BASE 12ab34cd: stationary reference, both motors inhibited.
- RUN 12ab34cd 0 16 30: legacy StealthChop, requested 400 mA; 1024 pairs.
- RUN 12ab34cd 0 16 10 stealth 200: 200 mA requested, StealthChop2.
- RUN 12ab34cd 1 16 -20 spread 300: 300 mA requested, SpreadCycle.
- COMPARE 12ab34cd 0 fwd: 24 trials for LEFT, plus two stationary references.
- COMPARE 12ab34cd 1 rev: 24 trials for RIGHT, in the reverse parameter order.
- STOP: any RX byte while active requests inhibition; no automatic replay.

Extended RUN accepts legacy node 0/1, microsteps 16/32/64/128/256 and signed
integer speed magnitude 5..30 rpm. Its two optional fields must either both
be absent, or be exactly one of stealth/spread and 200/300/400 (mA).
COMPARE requires node and fwd/rev. No arbitrary register writes, no speed
or current increase beyond the previously qualified experimental envelope.
Each command has a fresh challenge; the existing A1/A2 checks apply.

## Full factorial comparison

For each individually authorized COMPARE, only the indicated motor moves.
Microsteps 1/16, interpolation enabled, same 110 mΩ current model and
12 MHz nominal clock. Four speeds (5, 10, 20, 30 rpm) × three requested
currents × two regulation modes = 24 combinations. In forward order,
speed outermost, current middle, mode innermost (Stealth then Spread).
Reverse order reverses all 24 cases, not the physical direction.
One pass per command, explicit authorization for additional passes.
Recommended repeat: LEFT fwd, RIGHT rev, RIGHT fwd, LEFT rev, with stable
support, supply and temperature. Stop any command if motion is abnormal.

| Requested run RMS (mA) | IRUN | Model run upper (µA) | IHOLD | Model hold upper (µA) |
| --- | --- | --- | --- | --- |
| 200 | 5 | 183576 | 2 | 91788 |
| 300 | 8 | 275364 | 3 | 122384 |
| 400 | 12 | 397748 | 5 | 183576 |

Requested hold is half the requested run current. The quantized nominal
upper estimates are not actual measured current limits. The same CHOPCONF
0x14030053, PWMCONF 0xc10d0024 and disabled StallGuard/CoolStep are used;
GCONF is 0xe0 for StealthChop2 and 0xe4 for SpreadCycle (SPREAD pin low).
These are fixed comparison profiles, not an independently optimized
SpreadCycle or StealthChop tuning. VACTUAL remains the step source.

For the additional RUN/COMPARE points, use N = max(1024,
ceil(416 * 72 / abs(rpm)) + 1) fresh pairs (416 Hz nominal) to span at least
about 1.2 nominal revolutions. This is not mechanical feedback; actual speed
and sensor sampling frequency are not guaranteed. Bound N to 6000.
Requested counts: 5992 / 2997 / 1499 / 1024 at 5/10/20/30 rpm respectively.
Baseline uses 1024 pairs. Per-sample timing, clipping, timeout and integer
RMS checks remain unchanged. As before, 500 ms stationary tuning interval,
500 ms running settling, then capture; ENN high before each UART speed
write, and before stopping, logging or handling errors. Finite run;
no TMC UART traffic or logging with an ENN low. STOP is polled during
capture and settling, but is not a physical safety guarantee.

POINT line records mode, requested current, IRUN, IHOLD, modeled RMS
upper estimates and sample count. TRIAL reports nominal speed/code.
COMPARE_BEGIN records node, order and 24 trials. Successful pass has
26 windows (including two baselines), 24 POINT/TRIAL, 48 confirmed VACTUAL
writes, 24 configurations and 96 node diagnostics. Each window has six
VIB lines with exact integer statistics. Compare gyro and accel separately,
using mean-removed RMS; do not infer acoustic loudness or spectrum.

## Qualification

1. Root fmt, clippy, tests, RISC-V; example locked tree, fmt, clippy and
   Xtensa build only vibration. Produce flashable image with app descriptor.
   Confirm other binaries, core, adapter and exact lockfile unchanged.
2. Independent host oracle covers the 24 Cartesian combinations, exact
   reversal, nominal VACTUAL/current quantization and GCONF mode bit,
   adaptive counts including signed speed and boundary rejection, 6000
   sample bound, RMS on expanded windows, parser and trailing-byte gate.
3. Flash only vibration via IDLab after checking target, partition and SHA.
   Check boot, IMU identity/settings, COMMAND_WAIT, all ENN high and no
   movement. Test invalid mode/current/order/node/rpm and stale nonce:
   no movement, no arming. BASE reference.
4. With local operator authorization, exercise extended RUN for each mode
   at an approved low speed/current, check POINT vs independent oracle
   and actual observed movement. Verify that STOP during a longer capture
   inhibits first, then confirms VACTUAL zero, returns to command waiting,
   and allows a subsequent command without reset. Repeat legacy RUN.
5. Subject to local operator's express authorization, one COMPARE pass
   for each motor; request reverse passes separately. Validate all records,
   counts, order, IFCNT/readbacks and RMS. Verify actual motion and no
   unexpected motion, abnormal noise or overheating. Logs alone do not
   prove rotation. Never treat a lower measured RMS from a stalled motor
   as an improvement. Report incomplete/unobserved passes as such.
6. Report per-motor per-point RMS and across repeat variation relative to
   the two baselines, with settings and timestamps. Do not mix gyro and
   acceleration units or rank physical safety/acoustics from vibration
   alone. Preserve captures, oracle and hashes; do not modify or merge
   candidate during qualification.
