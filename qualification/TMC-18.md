# TMC-18A — Controlled stop/restart comparison

## Scope

Investigate the observed C2 startup transient (TMC-17), not a claim that
the TMC2209 measures absolute rotor position. Compare two identical STEP/DIR
legs with a pause retaining phase current (hold) or releasing ENN (release).
This is a low-speed isolation experiment, not a reproduction of the 50 rpm
VACTUAL test. MSCNT is an internal electrical phase index, not measured
shaft position. No encoder; visual observation and IMU only. The IMU does
not measure absolute wheel position or prove absence of lost steps.
No changes to core, adapter, dependencies, other firmware or wiring.

## Build and independent audit

Root: cargo fmt --check; cargo clippy --all-targets -- -D warnings;
cargo test --release; cargo check --target riscv32imafc-unknown-none-elf.
Example: cargo +esp fmt --check; cargo +esp tree --locked;
cargo +esp clippy --release --locked --bin vibration -- -D warnings;
cargo +esp build --release --locked --bin vibration.
Generate vibration.bin with espflash save-image (esp32s3); verify descriptor,
target, partition, SHA via IDLab. No other image needs delivery. Preserve
qualified UART0/1 initialization order. Do not modify the candidate.

Check parser, one-shot gate, pulse plan, current/profile words and STOP/error
paths independently. Profile: GCONF 0x1c0, CHOPCONF 0x14030053,
PWMCONF 0xc10d0024, IRUN 8, IHOLD 3; 13 confirmed config writes. VACTUAL=0
in prepared configuration. No motor UART writes during either leg/pause.

## Local supervision and sequence

Robot lifted and securely fixed, wheels clear; 12 V with independent power
cutoff accessible to operator; IMU rigidly fixed. No physical button needed.
Do not start any rotation without Lionel's local authorization for that
specific command. Never auto-retry a motion command. Capture raw logs via
IDLab on UART0; no direct flash. No motion at startup or idle. Send exact
one-line command with fresh nonce from COMMAND_WAIT, no trailing bytes.

First check refusals invalid node/mode/nonce/trailing input. BASE for
stationary reference. Then separately authorized SESSION commands:
0 release, 0 hold, 0 hold, 0 release, then same reversed order on node 1.
Example: SESSION 12ab34cd 0 hold (replace nonce).
Observe initial enable separately; both trials enable initially, wait 500 ms,
emit 803 pulses (same DIR low), wait 500 ms for settling. Both start
capturing while ENN is low. **Trace revision:** 1024 samples at 416 Hz;
release sets ENN high immediately before sample index 256 and low immediately
before index 768. Hold does not change ENN, but records both time markers.
Thus 256 pre-release, 512 inter-event and 256 final nominal sample slots.
The complete sampling window and pulse sequence are otherwise identical. After capture wait 200 ms, emit the same 803 pulses, wait 500 ms and
inhibit. The other driver remains inhibited. Each leg starts and ends
with 3750 us nominal period and reaches 1875 us; high pulse 5 us. Fixed
803 pulses deliberately not a full electrical cycle. Total 1606 commanded
pulses; not a measured physical displacement. No reset/reconfiguration
between legs. No command remains armed; both ENN high at prompt.

Expect SESSION_BEGIN, WINDOW and six VIB stage=2 (min/max as well as RMS),
DIAG/SEQ stage=3 with both inhibited, TRACE_BEGIN / TRACE_EVENT (twice) /
TRACE_BLOCK (256 blocks) / TRACE_END, SESSION_DONE legs=2 pulses=1606,
VIBRATION_FINISHED and new COMMAND_WAIT. Before/after SEQ records MSCNT,
MSCURACT, TSTEP; no UART while enabled, hence no exact midpoint MSCNT
readback. Recompute RMS independently and compare range/peaks; sample
timing/clipping checks remain in force. Whole-window metric can dilute
a short transient and cannot guarantee capture of its peak. Ask Lionel
separately about initial enable, release, re-enable, second start, actual
rotation and inactive wheel. Do not infer mechanical displacement from MSCNT
or average vibration. If the experiment does not reproduce a jump, say so.

For the trace revision, repeat the S1–S8 order at least twice (16 sessions,
four per motor and mode), only as individually authorized. Keep all valid
traces including outliers. Compare each release to the adjacent hold reference,
report both time-localized absolute excursions from pre-event mean and
peak-to-peak values by axis, with individual traces and counts. Separate
release and re-enable windows (e.g. 32 samples before/after each marker,
then wider windows if needed); do not label a chassis peak as measured rotor
angle. Check whether isolated large shocks recur and report inconclusive
cases. Visual observations of actual wheel movement remain optional evidence
for the IMU comparison but necessary to assert physical rotation/no loss of
steps (an encoder would be needed for rigorous displacement verification).

One additional individually authorized hold session with STOP during the
first leg or pause; expect inhibition before any log; STOPPED,
COMMAND_ABORTED and new nonce, no SESSION_DONE. Then a nominal legacy
RUN with separate local authorization to demonstrate profile restoration.
Any RX activity requests abort (software only; independent cutoff always).
On any error inhibit before logging; no automatic continuation. Aborted or
failed sessions must not publish TRACE_BEGIN/BLOCK/END or SESSION_DONE;
partial buffer data cannot become a completed trace. Confirm a subsequent
valid session does not include stale samples.
Physical timing/current/absolute position/production safety remain unqualified.

## Trace wire format v1 and acceptance

Only the SESSION path exports a trace. The other bench commands keep their
existing statistics and output. All trace output is after both drivers are
inhibited, and after the final diagnostics. No logging or transmission of
trace data during actual acquisition or motion. No new heap allocation,
dependencies, or large stack buffer: 16 KiB raw storage in a single static
atomic-word array protected by a single recorder lease.

- TRACE_BEGIN v=1 node=<0|1> mode=<Hold|Release> count=1024 origin_us=<u64> odr=416.
- TRACE_EVENT index=<256|768> before_us=<u64> after_us=<u64>
  enn_before=<0|1> enn_after=<0|1>. These are software timestamps immediately
  before and after the GPIO API call (or no-op in hold mode), not independently
  measured pin edge times. Use the same monotonic clock as the IMU sample
  read-completion timestamps. Expected release markers 0->1 then 1->0; hold
  0->0 twice. Verify t[index-1] <= before <= after <= t[index].
- TRACE_BLOCK start=<0,4,...,1020> count=4 data=<128 hex digits> crc32=<8 hex digits>.
  Frames are 16 bytes each, in increasing sample-index order: u32 little-endian
  microseconds relative to origin_us, then 6 signed i16 little-endian raw
  channels (gyro X/Y/Z, accel X/Y/Z). Read-completion timestamps do not
  guarantee exact sensor conversion time. CRC-32/ISO-HDLC over the 64
  decoded bytes in each block (polynomial reflected 0xedb88320, initial
  0xffffffff, final complement; "123456789" -> 0xcbf43926).
- TRACE_END count=1024 crc32=<8 hex digits>: CRC over the concatenation of
  all 16,384 frame bytes (not text or metadata).
  Metadata/event lines are validated separately against the known plan
  and time brackets. Logs may have the normal logger prefix on the
  metadata lines; raw block records have no prefix.

Independent verifier: require all 256 blocks exactly once, in order, and
both events in order, decode all samples, check both CRC levels, reconstruct
absolute timestamps, validate 1000..4000 us intersample gaps, clipping
limits and marker brackets. Recompute the six original VIB statistics and
WINDOW duration/gaps from this same data, compare exactly. Reject truncated,
corrupted, duplicated, reordered or incomplete traces. Verify the verifier
by mutations (CRC, sample, index, marker, missing block). Allow several
seconds for UART export at 115200 baud; wait for TRACE_END, SESSION_DONE and
fresh COMMAND_WAIT. Do not retry motion if capture is incomplete.

416 Hz ODR remains unchanged for comparability; a short impulse can be
undersampled or missed. Relative comparisons are observational, not
calibrated physical peak measurements. No increase to IMU rate or I2C
clock in this revision. Initial enable and the second leg remain outside
the pause trace; the protocol does not claim their transient is recorded.

## TMC-18A result (independent report, 49e9b22)

16/16 complete traces, both CRC levels and statistics independently verified.
STOP and clean subsequent acquisition passed. The smallest release peak
exceeded the largest hold peak at both markers on both motors. Acceleration
X excursion (32 samples after the marker relative to the preceding mean):

| Motor | Event | Release range (mg) | Hold range (mg) |
| --- | --- | ---: | ---: |
| LEFT | release | 15.3–24.4 | 8.8–10.1 |
| LEFT | re-enable | 25.8–44.9 | 9.7–13.0 |
| RIGHT | release | 13.7–50.7 | 8.2–9.7 |
| RIGHT | re-enable | 22.3–97.7 | 8.8–10.1 |

Release peaks occurred 7–19 ms after the software marker; re-enable peaks
were larger in all eight release sessions. The earlier isolated large shock
was not reproduced. Retain ENN low during a normal commanded stop where
the application requires holding torque; inhibition remains mandatory on
abort/fault. These chassis measurements do not measure shaft position or
prove absence of lost steps. Source: independent TMC-18A differential
qualification supplied by the operator.

## TMC-18B — Dynamic internal-velocity experiment

Reuse vibration, only one targeted motor. No new adapter, dependencies,
locks, wiring or firmware binaries. This phase deliberately exercises the
qualified software Bus::write VACTUAL API while ENN is low; the experimental
adapter's physical timing and cancellation guarantees remain unqualified.
Configuration and initialization still require both drivers inhibited.
This is not a hard-real-time motion controller or a production safety path.

Command: DYNAMIC <nonce> <0|1>. Exact node token, current eight-hex-digit
nonce and final LF; no additional fields or arbitrary speeds. Same one-shot
gate and STOP behavior. No automatic replay. Authorize each command locally
with wheels raised, robot secured and independent power cutoff accessible.
A normal DYNAMIC session keeps the selected driver enabled from initial
activation through final zero plateau, including the stationary pause.
The other motor remains inhibited. No STEP pulses; DIR low; profile at
1/16 interpolated, StealthChop2, requested 300 mA, IRUN=8, IHOLD=3,
GCONF=000000e0, CHOPCONF=14030053, PWMCONF=c10d0024. 13 writes on target
during configuration (including VACTUAL=0); then exactly 12 verified
VACTUAL writes without reconfiguration or intermediate ENN changes.

| Index | Nominal rpm | Code |
| ---: | ---: | ---: |
| 0 | 0 | 0 |
| 1 | 5 | 373 |
| 2 | 10 | 746 |
| 3 | 20 | 1491 |
| 4 | 30 | 2237 |
| 5 | 20 | 1491 |
| 6 | 10 | 746 |
| 7 | 5 | 373 |
| 8 | 0 | 0 |
| 9 | 5 | 373 |
| 10 | 10 | 746 |
| 11 | 0 | 0 |

Discrete plateaus, not a velocity ramp. Initial 500 ms stationary tuning;
after each confirmed write (even zero), 1024 IMU samples at 416 Hz and two
read-only live observations (IOIN and TSTEP). A nominal session lasts
roughly 30–40 seconds; actual durations depend on UART/acquisition timing.
No console output during the energized period. The single active-path
write/read budget is 200000 us absolute deadline from start, stage_polls
200000, total_polls 20000000; no renewal within a transaction. STOP checked
before and after each bus call and during IMU sampling. UART is blocking:
STOP received during a call is processed once the call returns; physical
latency is not guaranteed by the experimental adapter. Independent power
cutoff required. Never claim hard 200 ms emergency-stop bound.

On any active-path failure: inhibit first, then report. A bus failure
halts without a second write or recovery, even if acceptance was uncertain.
On STOP or non-bus error with known Ready bus, after inhibition only,
explicitly confirm VACTUAL=0 (one new cleanup write; no retry), then abort
or halt as appropriate. If cleanup fails, halt inhibited. Normal final
zero is confirmed before inhibition; VACTUAL=0 alone selects external
STEP and does not guarantee safety. No torque hold at COMMAND_WAIT.

The 12 per-step summaries are stored locally until inhibition. DYNAMIC_STEP
records include index, rpm, code, software start/confirmation timestamps,
first sample read-completion time, raw IOIN and raw TSTEP. WINDOW and six
VIB lines per step use the original capture path. The writes/reads are not
concurrent with IMU capture: there is an unobserved interval during each
verified UART transaction plus the discarded pre-window sample. The data
describe settled/post-confirmation response and possibly later transients;
they cannot exclude a short transient during the write or establish exact
physical timing. No absolute rotor-position or acoustic/couple claims.

### TMC-18B independent qualification

- Candidate: final PR #18 head, build only vibration as phase A. Host fmt,
  clippy, tests, RISC-V; Xtensa fmt, tree, clippy, locked build, descriptor,
  image and verified IDLab delivery. No direct flash.
- Independently audit plan, current/profile, parser, budget, state/error
  paths: no must/require/logging between enable and inhibit, no retry of
  uncertain write; exactly one zero cleanup after inhibition on known
  Ready abort. Confirm no changes to historical command behavior except
  additional internal timestamp. Verify A trace regressions by host tests.
- Reject invalid nonce/node/extra fields and trailing byte (exercise with
  BASE, no movement). Verify startup and command waiting inhibited.
- Separately authorized DYNAMIC on LEFT then RIGHT, repeat each once if
  authorized. Wait until DYNAMIC_DONE and fresh nonce; never retry due to
  incomplete log. Expect CONFIG and diagnostics, DYNAMIC_BEGIN, then after
  inhibition DYNAMIC_IFCNT target delta 12 modulo 256 / peer unchanged,
  final diagnostics ENN high and no faults, exactly 12 DYNAMIC_STEP +
  WINDOW + 6 VIB per step in order, then DONE. Each live IOIN must show
  ENN=0, STEP/DIR=0, SPREAD=0, correct identity/address. TSTEP is evidence
  of internal sequencer behavior only; do not equate to measured rpm.
  Confirm code list, sample count, each write duration <=200000 us, first
  sample >= confirmation, WINDOW gaps 1000..4000 us, RMS recomputed.
  Compare stationary index 0 / 8 / 11 with moving plateaus and note any
  load/current/IMU anomalies. Operator observes physical rotation/stop/
  restart where possible; absence of observation does not invalidate
  software dialogue but leaves physical motion unverified.
- Separately authorized STOP during a nonzero plateau: expect inhibition
  then DYNAMIC_CLEANUP with confirmed zero, STOPPED, DYNAMIC_IFCNT with
  target delta equal to confirmed writes including cleanup, peer unchanged,
  no DYNAMIC_DONE/STEP, COMMAND_ABORTED, fresh nonce. Then authorized
  DYNAMIC without reset, followed by legacy RUN if authorized. No induced
  bus fault on energized hardware in this protocol; review fault path
  independently and rely on prior host fault-injection for bus core.
- Distinguish software/hardware dialogue, IMU observations, and observed
  physical motion. Do not claim physical transport timing, position
  retention or production safety. No firmware changes by qualifier.

## TMC-18B result (independent report, ae71fd8)

PASS: five complete 12-write sessions, target IFCNT +12 modulo 256,
peer counter unchanged, live IOIN ENN low and final ENN high. STOP
confirmed four preceding writes plus explicit zero cleanup; subsequent
DYNAMIC and legacy RUN passed. Verified writes took 109.4–109.6 ms.
TSTEP at 5/10/20/30 rpm was 2811/1405/703/468, saturated at zero.
Post-confirmation IMU windows showed repeatable vibrations: LEFT 20 rpm
20.9–21.8 mg, 30 rpm 98.1–99.5 mg; RIGHT 20 rpm 26.5–26.9 mg, 30 rpm
131.8 mg. Maintained zero and restart at 5 rpm were near the baseline.
The 109 ms write and first 2.4–3.0 ms after confirmation were not sampled.
No conclusion on absence of a short transient or physical rotor position.
Source: operator-supplied independent TMC-18B report.

## TMC-18C — Bounded stepped acceleration/deceleration

Same vibration binary, profile and safety requirements as B. One motor at a
time, same request (300 mA), 1/16, StealthChop2, no external STEP pulses.
Command: RAMP <nonce> <0|1>, exact node token, no arbitrary velocities.
Configure once inhibited (13 confirmed writes). Both ENN high at prompt
and while configuring. Enable only the target, wait 500 ms, then read
live IOIN and TSTEP before first velocity write.

Fixed 31 VACTUAL values: 0, 2, 4, ..., 28, 30, 28, ..., 4, 2, 0 rpm.
The signed code is the same validated conversion as B at every step.
Nominal increment 2 rpm every 200000 us (10 rpm/s); index 15 (30 rpm) and
index 30 (zero) instead hold for 2000000 us measured from write start.
Total nominal write-start-to-end interval: 9800000 us. No restart,
negative velocity, simultaneous dual-motor motion or automatic retry.
The actual motor speed and acceleration are not measured.

The 200 ms interval is between software write starts, not between
completions. Each write uses B's 200 ms transaction budget. Wait
interruptibly until previous actual start + its dwell; allow only
0..1000 us lateness, checked again before the next write or final end.
No catch-up or skipped steps. A missed deadline is an error: inhibit
first, explicit confirmed zero only on a known Ready bus, then halt.
Any uncertain bus failure inhibits and halts with no retry. STOP checked
before/after bus calls, during IMU sampling and while waiting; on STOP
inhibit first, then explicit zero cleanup if Ready, new nonce. The
blocking adapter's physical response/stop latency is still unqualified.

IMU after each verified write, same raw coherent reads and clipping/gap
checks as A/B: 24 samples after each short step (~55 ms from first to last),
512 after each long hold (~1.23 s). Capture drops pending pre-window pair.
The write itself and time outside the window are **not sampled**; no
continuous acquisition claim. Compact bounded records store per-axis
mean-removed RMS (milli-LSB) and peak-to-peak raw LSB, timestamps and
capture timing. Unlike A, no raw trace or sums exported, so independent
recalculation of individual observed RMS values is not possible. Audit
the shared integer RMS and compact conversion independently. Compare
acceleration vs deceleration using the same short window lengths, not
directly against B's longer steady windows without this limitation.
Read live IOIN/TSTEP only before first write and at the two long holds,
after capture, to avoid exceeding the 200 ms cadence. No console while
enabled; all records exported after final inhibition. Normal path
confirms zero at last step, holds two seconds without releasing, then
inhibits both drivers.

### TMC-18C independent qualification

- Audit the differential since ae71fd8: unchanged core, adapter, locks,
  other binaries, A trace and B command behavior. Run all standard root
  checks and Xtensa fmt/tree/clippy/build for vibration only, image descriptor
  and verified IDLab delivery. No manual/direct flash.
- Independent oracle for ramp code conversion, 31 positive/nonnegative
  commands with symmetric 2 rpm increments, long holds, budget, freshness,
  no skip/retry, and deadline boundary (early rejected, target..target+1000
  accepted, later rejected). Audit storage and compact RMS/peak arithmetic.
- Startup inhibited and invalid RAMP node/nonce/extra fields rejected;
  test trailing byte with BASE only. No actuation without explicit local
  authorization for each command; no auto resend on missing output.
- C1 LEFT and C2 RIGHT, one individually authorized RAMP each. Repeat
  each once (C3/C4) only if authorized. Robot raised, wheels clear,
  independent motor power cutoff accessible. Observe smooth rotation
  and stop where possible. Do not equate the internal sequence with
  measured speed or rotor displacement.
- Expect CONFIG, RAMP_BEGIN, then after inhibition RAMP_IFCNT with target
  +31 modulo 256 and peer unchanged, final diagnostics, 31 ordered
  RAMP_STEP and six RAMP_VIB records each, RAMP_OBS points 0/1/2, RAMP_DONE,
  VIBRATION_FINISHED and new COMMAND_WAIT. Check codes and start/confirmation
  times (write <=200000 us), each next start in previous start + dwell
  through +1000 us, actual final end_us similarly. Each first sample >=
  confirmation and last sample < next write start (or end_us); count
  24 or 512, gaps 1000..4000 us, duration within intersample bounds.
  IOIN ENN=0, correct address, STEP/DIR/SPREAD=0 at all three observations.
  TSTEP at 30 rpm consistent with B, saturated at zero; record differences
  rather than claiming physical speed.
- C5 individually authorized STOP during acceleration; expect local
  inhibition, RAMP_CLEANUP code=0 confirmed, STOPPED, target delta equal
  to confirmed count including cleanup and no peer delta, no RAMP_STEP,
  RAMP_DONE or VIBRATION_FINISHED, COMMAND_ABORTED and fresh nonce.
  C6 individually authorized RAMP after STOP (no reset). Legacy DYNAMIC
  or RUN only if authorized. No energized fault injection. Audit overrun
  and bus-error path; no measured emergency-stop guarantee.
- Deliver independent result with actual cadence min/max, transactions,
  comparative short-window vibration, long holds and limitations.
  No modification or merge by qualifier.

### Independent TMC-18C result (2026-12-18)

PASS on 11e7d36: 94 tests (including negative compile doctest), Xtensa
build and verified delivery via IDLab. Five complete ramps (C1-C4/C6),
31 confirmed writes each; peer IFCNT unchanged. Short cadence 200005..200118
us, long cadence 2000012..2000109 us, write duration 109470..109600 us.
C5 STOP and C6 restart without reset passed. Chassis vibration rises
sharply between 20 and 24 rpm on both motors; no mechanical speed or
position measurement, no sampling during writes. Physical transport and
stop latency remain unqualified.

## TMC-18D — Signed reversal through a stationary hold

Same vibration binary, `REVERSE <nonce> <0|1>`. One fixed signed
sequence (rpm): 0, 2, 4, 6, 8, 10, 8, 6, 4, 2, 0, -2, -4, -6, -8,
-10, -8, -6, -4, -2, 0. No arbitrary velocity or continuous command.
21 verified VACTUAL writes, at 1/16 interpolated, 300 mA requested,
StealthChop2, unchanged GCONF e0 / CHOPCONF 14030053 / PWMCONF c10d0024,
IRUN 8 / IHOLD 3. STEP and DIR remain low; signed VACTUAL determines
the commanded direction. VACTUAL=0 selects external STEP input; with STEP
inhibited, the motor can retain phase current without further steps.
No change to the driver library or physical connections.

Same scheduler and error paths as C; all 17 short plateaus use 200000 us
and 24 IMU samples, indices 5, 10, 15, 20 use 2000000 us and 512 samples.
The central zero hold must complete before any negative write. Total
nominal write-start-to-end 11400000 us, excluding preparation/initial
settling. No release or reconfiguration at the reversal. Both drivers
inhibited after the final zero hold or any abort. Verified writes use
one bounded transaction each; signed words are encoded in 24-bit two's
complement. The actual command execution on the wire and the physical
velocity are not directly measured. No samples during writes; short
windows and post-confirmation summaries cannot exclude transient shocks.
No raw samples exported. Diagnostic observations before first write and
after sampling each of the four long holds (five observations total).
The usual fail-closed deadline, STOP, no retry and independent cutoff
restrictions remain applicable.

### TMC-18D independent qualification

- Audit the differential against 11e7d36; only example vibration plan,
  firmware, host tests, README and this protocol may change. Verify the
  shared runner preserves C's existing 31-step plan and log schema.
  Root locked fmt/clippy/tree/debug/release/check/build RISC-V/doc as
  before. Example cargo +esp fmt/tree --locked/clippy --release --locked
  --bin vibration -- -D warnings/build --release --locked --bin vibration.
  Generate verified flashable image with descriptor; deliver only
  vibration via IDLab, no direct flash. No code change by qualifier.
- Independent oracle for signed 24-bit words (including negative codes),
  every plateau and dwell, observation count, sample lengths, timing,
  bounded storage and error paths. Expected signed codes:
  0, 149, 298, 447, 597, 746, 597, 447, 298, 149, 0, -149, -298,
  -447, -597, -746, -597, -447, -298, -149, 0.
  Nonzero consecutive steps differ by 2 rpm; no direct sign crossing.
  Check the encoding against the datasheet, not just the printed code.
- Inhibited startup, invalid nonce/node/extra fields rejected, BASE
  trailing-input rejection. No rotation without explicit local permission
  per command. No automatic resend. Raised robot, wheels free, independent
  cutoff accessible; operator can abort at any time.
- D1 LEFT, D2 RIGHT: one individually authorized REVERSE each. Check
  REVERSE_IFCNT target +21 modulo 256, peer unchanged, final diagnostics
  ENN high; 21 REVERSE_STEP records, 126 REVERSE_VIB, five REVERSE_OBS
  points 0..4, REVERSE_DONE final_code=0, VIBRATION_FINISHED, fresh nonce.
  All logs exported after inhibition except BEGIN/configuration.
  Match each expected signed code, write <=200000 us and cadence
  (previous actual start + dwell, lateness 0..1000 us). Same IMU gap
  and duration rules as C; windows do not overlap subsequent writes.
  IOIN ENN=0, STEP/DIR/SPREAD=0, correct address at each observation;
  TSTEP saturated at initial/intermediate/final zero and consistent with
  magnitude at +10 and -10 rpm (around 1405). Do not infer direction from
  TSTEP. Report observed signed direction separately if operator confirms.
  Compare +10/-10 and central/final zero IMU windows, no acceptance
  threshold for mechanical displacement or unobserved transients.
- D3: authorize LEFT REVERSE and STOP during negative long hold
  (approximately 8 s after BEGIN; check actual confirmed count in logs).
  Expect inhibit first, REVERSE_CLEANUP confirmed zero on Ready bus,
  STOPPED, target delta equal to confirmed writes including cleanup,
  peer unchanged, no completed trace/REVERSE_DONE/VIBRATION_FINISHED,
  COMMAND_ABORTED and new nonce. If STOP misses the negative segment,
  report actual stage and request fresh authorization before another run.
  No energized fault injection.
- D4: individually authorized REVERSE after STOP without reset.
  D5: individually authorized original RAMP for shared-runner regression;
  validate C's original schema, count and timing. Abort if any fault.
  No claim of absence of lost steps or measured physical reversal/stop
  latency. Report software/console/sensor and visual evidence separately.

### Independent TMC-18D result (2026-12-18)

PASS on 5da0683. 96 host tests, Xtensa build and verified IDLab delivery.
Three complete reversals (D1/D2/D4), 21 confirmed writes on target, peer
unchanged; central zero held 2000030..2000100 us before negative write.
TSTEP magnitude 1405 in either direction, saturated at zero. D3 STOP
during negative hold: 16 writes plus one confirmed cleanup, modulo IFCNT
wrap; D4 restart and D5 RAMP regression passed. IMU windows at +/-10 rpm
and zero near baseline (8.45..8.91 mg). No visual direction confirmation,
no samples during writes, no mechanical position or physical stop claim.

## TMC-18E — Two-node differential velocity update latency

`DUAL <nonce> <lr|rl>` executes nine fixed velocity pairs (left/right rpm):
0/0, 10/10, 10/5, 5/10, 0/0, 10/-10, 0/0, -10/10, 0/0.
An extra zero pair between opposite-sign pairs prevents direct reversal.
Each pair contains one confirmed write to each node, even if unchanged.
The order is fixed throughout the session, either LEFT then RIGHT (lr)
or RIGHT then LEFT (rl). These are discrete low-speed commands, not a
continuous ramp. Both drivers use the same prepared profile as B-D:
requested 300 mA StealthChop2, 1/16 interpolated, GCONF e0, CHOPCONF
14030053, PWMCONF c10d0024, IRUN 8 / IHOLD 3. Both configurations are
applied while inhibited, with VACTUAL=0, then both enabled; STEP/DIR low.
No synchronized enable/disable or simultaneous UART writes claim.

Nine 2 s plateaus, 18 s nominal from first pair write-start to final
end, excluding initial setup and settling. First write start at previous
actual pair start + 2000000 us (lateness 0..1000 us); second write starts
within 0..1000 us of first confirmation. Both use a separate 200000 us
software transaction budget with no retries. No missed-deadline catch-up.
After the second confirmation capture 256 IMU samples, then observe
IOIN/TSTEP of each node; the rest of the dwell is interruptible. The
IMU is not sampled during the two writes. Record start and confirmation
timestamps for both writes, then report first-to-second start skew,
confirmation skew and total pair latency independently; these are
software observations, not the physical actuation timestamps.
All records are bounded in memory and exported only after inhibition.
No raw samples/sums; no independent recomputation of individual RMS.
On normal completion both zeros are confirmed and held to final end.

On STOP or non-bus fault inhibit both drivers first. On Ready bus only,
issue one explicit confirmed zero to each node in the selected order;
if a cleanup fails, halt without attempting another write. STOP can
interrupt between the two writes (partial pair); count each accepted
write independently, including cleanup. Confirmed normal write timestamps
are exported even on STOP, but no DUAL_PAIR/VIB/OBS/DONE/FINISHED.
Any bus error/uncertainty inhibits both and halts with no retry or further
traffic. STOP checked before and after each blocking call and throughout
capture/wait; no hard physical stop or simultaneous inhibition guarantee.
Independent motor power cutoff mandatory. No unattended operation.

### TMC-18E independent qualification

- Audit differential against 5da0683: unchanged library, adapter, locks,
  CI and other example commands. Run standard Cargo checks at root
  (locked debug/release, fmt, clippy, RISC-V, docs) and example fmt, tree,
  clippy/build --release --locked --bin vibration, flashable descriptor,
  verified delivery through IDLab only. Do not modify candidate.
- Independent plan/command/encoding oracle, strict lr/rl, exact signed
  codes 0, 373, 746, -746; check full zero pairs, order, no duplicates
  except intentional repeated commands, entrywise counters and STOP/error
  paths even between two writes. Verify timing, bounded storage and
  summary arithmetic. Invalid commands and stale nonce rejected; trailing
  byte test with BASE only; no automatic resend.
- E1 DUAL lr, E2 DUAL rl, individually authorized, robot raised and
  secured, both wheels clear, independent cutoff accessible. Each
  completed command: DUAL_IFCNT +9 modulo 256 per node; 18 DUAL_WRITE
  records ordered by pair and selected node order, 9 DUAL_PAIR, 54
  DUAL_VIB, 18 DUAL_OBS, DUAL_DONE, VIBRATION_FINISHED, fresh nonce.
  Check expected code/order, individual write duration <=200000 us,
  second start within first confirmation..+1000 us; each next pair
  start within previous first start +2000000..2001000 us, final end
  similarly. IMU begins after second confirmation, ends before next
  pair start/end, 256 samples with C/D gap and duration rules. At each
  observation both IOIN ENN=0, STEP/DIR/SPREAD=0, correct address;
  TSTEP saturated at zero, ~2811 at 5 rpm, ~1405 at +/-10 rpm. Final
  diagnostics ENN high and no faults. Report pair start skew,
  confirmation skew and total pair duration min/median/max for both
  orders. No claim that these equal mechanical synchronization.
- E3 individually authorized DUAL lr and STOP during a nonzero pair
  (e.g. 10/-10); verify both inhibited, one cleanup zero per node,
  STOPPED, DUAL_IFCNT delta equals per-node DUAL_WRITE count plus one,
  no completed pair summaries/DONE/FINISHED, COMMAND_ABORTED and
  fresh nonce. A partial write pair is allowed, but do not claim to
  have observed it unless captured. No retries or energized fault
  injection. E4 individually authorized DUAL rl after STOP, no reset.
  E5 individually authorized REVERSE on one node for regression/peer
  isolation. Record visual observations only if supplied.
- Preserve logs, hashes and oracle; report software/electrical/IMU
  findings separately from physical direction, motion and stop timing.
  Do not merge. No physical transport, absolute position, current or
  production safety qualification.

### Independent TMC-18E result (2026-12-18)

Functional PASS with an IMU reservation on E5, on candidate 187e01c
(187e01c9269b15b8441ff5c28f12f1c49783c1ca). Independent report:
98 host tests, Xtensa vibration build, IDLab delivery (image SHA prefix
d1677b82), invalid commands, oracle and error-path audit PASS.

- E1 (lr), E2/E4 (rl): all three full sessions passed, 18 confirmed
  writes (IFCNT +9 per node, modulo 256), nine pairs, correct signed
  words, order, zero plateaus, 18 live observations with ENN low and
  expected TSTEP, final ENN high and no reported fault.
- Measured start skew 109.481..109.627 ms; confirmation skew
  109.450..109.491 ms, about 109.5 ms per write. Pair latency about
  219 ms (E1 218.925/218.937/219.090 ms min/median/max).
  Pair cadence 2000.015..2000.113 ms. No significant order effect
  observed in the tested sessions. Software timestamps only.
- E3 STOP during a completed 10/-10 pair: both inhibited first,
  confirmed zero cleanup per node, IFCNT +7 each (six normal writes
  plus cleanup), no complete summary or DONE, fresh nonce. Partial
  pair cancellation was audited in software but not exercised on
  the physical bench. E4 restart without reset PASS.
- E5 REVERSE regression: electrical and software checks PASS, but the
  final held-zero IMU window showed 34 mg RMS and 364 mg peak-to-peak
  on acceleration Z, with gyro 1.5 deg/s. Cause unknown; external
  disturbance is a hypothesis, not established. Prior windows were
  nominal; IOIN/TSTEP/DRV_STATUS were consistent with the commanded
  stop and no reported fault. No repeat or visual confirmation was
  supplied before the maintainer accepted functional closure.

IDLab campaigns c24753cd... and 3ecfcf6b... closed; the independent
report states board_1 waiting, drivers inhibited, control released.
Evidence retained by the independent qualifier (uart_stepE1..E5,
out_E*.md, dv.rs, rv.rs, SHA256SUMS); paths in the report refer to
the qualifier's workspace, not files checked into this repository.
Closure documents, rather than resolves, the E5 observation.
No change to the tested firmware for this documentation closure.

## Functional campaign limits

No claim that VACTUAL integrates to an exact position.
For CNC-like open-loop commanded position prefer STEP/DIR pulses; position
validity is lost on release/missed steps/reset unless independently verified.
