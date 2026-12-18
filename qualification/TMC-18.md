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

## Follow-up (not implemented in phase A)

After assessment: dynamic VACTUAL updates while keeping ENN low, bounded
speed ramps and zero/reversal without release; two-node sequential UART
update latency. No claim that VACTUAL integrates to an exact position.
For CNC-like open-loop commanded position prefer STEP/DIR pulses; position
validity is lost on release/missed steps/reset unless independently verified.
