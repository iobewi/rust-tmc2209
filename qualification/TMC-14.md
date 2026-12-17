# TMC-14 — one-shot motor motion bench

Base: da7334035f81b48a8966a68330977baabd089ed1 (TMC-13).
TMC-13 PASS: five runs, 260 application writes; readable register
verification and two-node isolation. Physical transport bounds remain
unqualified. This PR adds an optional example, not motion policy to the
generic driver. It does not change the adapter or its bounds.

## Hardware and authorization

Two 42SHDC3025-24B motors, nominal 1.8 degrees/full step, 0.9 A phase
rating, 4.4 ohm phase resistance and 3.96 V winding rating (user-provided
specification). VM 12 V, VIO 3.3 V, common ground, installed two-node BTT
TMC2209 V1.3 wiring as in the previous examples. Robot is lifted with
wheels free; secure it against falling and keep people, cables and
objects clear of rotating parts. Verify motor phase wiring while power
is off, and provide independent motor-power removal and current-limited
supply. Do not disconnect motor phases under power. Confirm that GPIO0
is the local active-low BOOT button; do not hold it during reset. Do not
flash/run this binary without explicit local authorization and supervision.
Deliver only through IDLab with target identity and image/partition checks.
No automatic activation after reset: the firmware waits for a new
release/press/release gesture. If the button is not available, do not
substitute a permanent low level or bypass the gate.

## Fixed register profile

The current estimates are nominal, not guaranteed measured currents.
Low VSENSE (180 mV) gives better quantization for the selected low
current than high VSENSE. Nominal requested limits are 400 mA run and
200 mA hold RMS, 110 mOhm sense resistors, internal reference, 12 MHz
clock model, single-edge STEP/DIR, 16 microsteps and interpolation,
StealthChop, no StallGuard or CoolStep. No nonzero VACTUAL or OTP.

| Register | Expected word |
| --- | --- |
| GCONF | 000001c0 |
| CHOPCONF | 14030053 |
| PWMCONF | c10d0024 |
| IHOLD_IRUN | 00020c05 |
| TPOWERDOWN | 00000003 |
| TPWMTHRS/TCOOLTHRS/SGTHRS/COOLCONF/VACTUAL | 0 |

Nominal IRUN=12, IHOLD=5: RMS upper ceilings 397748 and 183576 microamp.
Apply each with 13 confirmed writes and IFCNT delta modulo 256 of 13,
check readable register words, verify IOIN identity and inhibition.
Check diagnostic fault flags before arming and before/after each leg;
fault or transport failure prohibits any subsequent movement. Open load
indications at standstill are not proof of disconnected motor phases.

## One-shot motion plan

- With ENN high and STEP/DIR low, initialize the bus and apply both
  profiles. Verify Ready, identity and diagnostic status.
- ARM_WAIT: wait for a stable high (released), new stable low (press),
  then stable high (release), 30 samples each at >=1 ms intervals.
  An already held button cannot authorize motion. Timeout after 120000
  sample attempts leaves both drivers inhibited. No repeated sequence.
- Each leg starts inhibited, sets DIR, checks button, enables only
  requested node(s), waits 500 ms at standstill with abort polling,
  then requests 3200 rising STEP edges. The 5 us minimum-requested
  high period and low remainder are software timed; the symmetric
  period ramp uses 2500 us to 625 us over 400 intervals at each end.
  Cruise request 1600 pulses/s = 30 rpm nominal; actual timing includes
  software overhead. No UART or logging while enabled.
- Both drivers are inhibited and STEP/DIR returned low before logging
  completion or failure. 500 ms inhibited dwell between legs. Each
  nominal leg is one commanded revolution: Left DIR low/high, Right
  DIR low/high, Both DIR low/high. Per motor: four legs, 12800 commanded
  rising edges, zero signed net requested travel. Both-axis edges are
  written sequentially, not certified synchronous hardware edges.
- BOOT low is an abort request polled during enabled settling and
  between pulses, as well as inhibited dwell and immediately before
  enabling. A short tap during a UART/logging operation may not be
  observed. This is not an emergency stop; use independent power removal
  for danger. Clock regression, finite wait poll exhaustion, abort or
  configuration/diagnostic error halts without further enable or replay.
  In case of uncontrolled MCU failure, independent inhibition/power
  removal remains necessary.

## Acceptance evidence

Software: host CI, host motion plan tests (all 3200 intervals, balanced
direction plan, button held/bouncing/one-shot gate, fixed profile words
and current quantization), all four Xtensa binaries fmt/clippy/build
with locked dependencies, motion image with descriptor. The three
previous binaries, root crate and adapter remain identical to base.

Local hardware observer: verify safe lifted robot, confirm actual BOOT
mapping, verify no motion on boot and while waiting (including a reset
with no arm gesture), mark wheels to check approximate one-revolution
travel, both directions, peer remaining stationary during individual
legs, simultaneous movement on both axes, and stopped/inhibited final
state. Log six MOVE and six MOVE_DONE records for stages 2..7, each
3200 requested software pulses, plus two CONFIG records and driver/pin
diagnostics (four records per pair). No FAIL or PANIC; final
MOTION_FINISHED. On abort campaign verify MOTION_STOP, no later leg or
automatic replay, actual motion cessation and disabled outputs;
repeat only with local authorization. Video or direct physical
observation is necessary to claim rotor motion; log records alone do
not prove rotation, delivered pulse timing, current or position.
If there is no local observer, physical motion is BLOCKED. No claim
of calibrated current, torque, StealthChop tuning, hard real-time pulse
timing, electrical simultaneous edges, or production safety.
