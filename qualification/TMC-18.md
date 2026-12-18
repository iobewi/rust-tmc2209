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
emit 803 pulses (same DIR low), wait 500 ms for settling. Release case
sets ENN high at that point. Both capture 1024 IMU samples, with release
reenabling immediately before sample index 512 (~1.2 s); hold keeps ENN
low. After capture wait 200 ms, emit the same 803 pulses, wait 500 ms and
inhibit. The other driver remains inhibited. Each leg starts and ends
with 3750 us nominal period and reaches 1875 us; high pulse 5 us. Fixed
803 pulses deliberately not a full electrical cycle. Total 1606 commanded
pulses; not a measured physical displacement. No reset/reconfiguration
between legs. No command remains armed; both ENN high at prompt.

Expect SESSION_BEGIN, WINDOW and six VIB stage=2 (min/max as well as RMS),
DIAG/SEQ stage=3 with both inhibited, SESSION_DONE legs=2 pulses=1606,
VIBRATION_FINISHED and new COMMAND_WAIT. Before/after SEQ records MSCNT,
MSCURACT, TSTEP; no UART while enabled, hence no exact midpoint MSCNT
readback. Recompute RMS independently and compare range/peaks; sample
timing/clipping checks remain in force. Whole-window metric can dilute
a short transient and cannot guarantee capture of its peak. Ask Lionel
separately about initial enable, release, re-enable, second start, actual
rotation and inactive wheel. Do not infer mechanical displacement from MSCNT
or average vibration. If the experiment does not reproduce a jump, say so.

One additional individually authorized hold session with STOP during the
first leg or pause; expect inhibition before any log; STOPPED,
COMMAND_ABORTED and new nonce, no SESSION_DONE. Then a nominal legacy
RUN with separate local authorization to demonstrate profile restoration.
Any RX activity requests abort (software only; independent cutoff always).
On any error inhibit before logging; no automatic continuation.
Physical timing/current/absolute position/production safety remain unqualified.

## Follow-up (not implemented in phase A)

After assessment: dynamic VACTUAL updates while keeping ENN low, bounded
speed ramps and zero/reversal without release; two-node sequential UART
update latency. No claim that VACTUAL integrates to an exact position.
For CNC-like open-loop commanded position prefer STEP/DIR pulses; position
validity is lost on release/missed steps/reset unless independently verified.
