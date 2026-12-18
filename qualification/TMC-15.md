# TMC-15 — Interactive vibration bench

Experimental only. The physical guarantees of the UART transport are unchanged.
No automatic movement on power-up, reset, flash, or connection. The firmware
does not use BOOT or RESET buttons. Use IDLab on the existing physical UART0
(115200 8N1), with a local operator supervising the raised, securely supported
robot and an independent physical motor-supply cutoff. STOP is not an E-stop.

## Hardware

ESP32-S3, two BTT TMC2209 V1.3, VM 12 V, 42SHDC3025-24B motors.
UART1 TX GPIO9 through 1 kΩ to the common PDN_UART / RX GPIO8; GPIO17
monitors the same wire. LEFT=0, RIGHT=1. ENN GPIO7/13, DIR GPIO15/14,
STEP GPIO16/21. STEP and DIR remain low. UART0 GPIO43 TX / GPIO44 RX.
MinIMU-9 v5 (Pololu #2738): I2C0 SDA GPIO1, SCL GPIO2, 400 kHz, LSM6DS33
at 0x6B with WHO_AM_I=0x69. LIS3MDL unused. No rewiring.

## Operation

Build in examples/esp32-s3 with cargo +esp build --release --locked --bin vibration.
Deliver through IDLab, preserving bootloader and partition table; verify image SHA.
Do not start a motion command unless the local operator has explicitly authorized
that run and is able to disconnect motor power independently.

At boot both ENN are high. All UARTs are created before normal UART0 logging.
The firmware resets/configures the IMU, reads back CTRL1_XL/CTRL2_G/CTRL3_C
(60/60/44), initializes both TMC nodes and verifies an inhibited profile.
COMMAND_WAIT announces an eight-digit challenge. Send exactly a newline-terminated
command replacing the example nonce with the current one:

- BASE 12ab34cd — one stationary window, both ENN high.
- RUN 12ab34cd 0 16 30 — LEFT, 1/16, +30 nominal rpm.
- RUN 12ab34cd 1 256 -10 — RIGHT, 1/256, -10 nominal rpm.
- SWEEP 12ab34cd — baseline, 20 trials at nominal +30 rpm, final baseline.
- STOP — any received byte during a running command requests local inhibition.

Allowed node 0/1, microsteps 16/32/64/128/256, signed integer rpm with
magnitude 5..30. Each RUN is finite. A new nonce is issued after completion
or STOP; after 120 seconds idle a new challenge is issued with motors inhibited.
An invalid command or stale challenge never arms. This is an accidental-replay
guard, not authentication. There is deliberately no continuous motor mode,
no arbitrary register writes and no automatic restart. RX faults, transport
faults or IMU sample faults terminate the experiment inhibited. If an uncertain
VACTUAL write occurs, never repeat it blindly; ENN remains high.

## Comparison

StealthChop2, same 110 mΩ current model as TMC-14, nominal 398/184 mA RMS,
interpolation enabled, two individual motors. Two passes in opposite
resolution and motor order. Each trial applies an inhibited profile, checks 13
confirmed writes and the readback; enables briefly stationary for 500 ms,
inhibits, writes the selected VACTUAL and enables only the target. Starts
at fixed low speed (no acceleration profile), waits 500 ms, samples 1024
new pairs at nominal 416 Hz and inhibits both before commanding VACTUAL=0.
VACTUAL permits stable step timing independently of I2C sampling; this is
a different command path from TMC-14. Actual speed and current unmeasured.
On any normal error or STOP inhibit before logging and before UART cleanup.
A software hang/panic or hardware fault is not a safety guarantee.

The previous no_std lsm6ds33 0.5.0 driver configures the IMU using a local
embedded-hal 0.2 bridge. Because its read methods convert to floats, the
bench uses raw coherent 12-byte bursts after releasing the bus, with BDU
and IF_INC set. Gyro ±245 dps (axes 0..2), acceleration ±2 g (axes 3..5).
I2C timeout requested 5 ms/transaction. Require data-ready for both sensors,
reject clipping and software sample gaps outside 1..4 ms. Timestamps are
software observations, not proof against all sensor overwrites or aliasing.
No console output or motor UART when enabled; abort RX is polled.

WINDOW logs count/duration/min/max intersample gap. Six VIB lines expose
sum, sum of squares, min/max and mean-removed RMS in 0.001 raw LSB.
Independent oracle: floor(sqrt((n*sum_sq-sum^2)*10^6 / n^2)).
Compare accel and gyro separately; lower AC RMS means less measured chassis
vibration in this band, not guaranteed lower acoustic noise. Do not mix units.
Use both baselines to detect environmental changes. No spectral claim;
raw sample waveforms are not exported. The IMU must be rigidly attached to
the chassis; do not touch the robot during a window.

## Qualification

1. Root fmt, clippy, release tests, riscv32; example locked tree, fmt, clippy,
   build of all five binaries and flashable image with app descriptor.
2. Check IDLab UART0 capture, IMU identity/settings, no movement before an
   accepted command; wrong nonce/invalid bounds/oversized line rejected.
3. BASE, RUN each motor with different resolution and signs; verify exact
   counts, RMS recomputed from sums, no errors and ENN high after each.
4. STOP during a locally authorized trial; verify inhibition and confirmed
   zero before a fresh command. Run again without reflashing/reset.
5. SWEEP only when explicitly authorized by local operator. Validate all 22
   windows, 20 trials and 40 VACTUAL writes (each separately confirmed);
   verify all config deltas and diagnostics. Confirm motion physically and
   no unexpected motion; do not infer rotation from register codes or IMU.
6. Report vibration results per motor/resolution/repeat and stationary
   baselines, not a production safety or acoustics qualification. Preserve
   raw logs and hashes, do not modify or merge candidate during qualification.

## Differential requalification — A1 / A2

- A1: the eight challenge characters must all be ASCII hexadecimal digits.
  For challenge 02ab34cd, reject +2ab34cd; accept 02ab34cd and 02AB34CD.
  Verify the existing bounds, malformed and oversized line rejection.
- A2: a valid command followed by any byte already queued in UART0 RX is
  cancelled before dispatch. Expect COMMAND_REJECTED, ENN high and a new
  COMMAND_WAIT with a fresh challenge after bounded stale-input draining.
  Test LF+LF, CRLF+STOP, and two commands in one transmitted burst using
  BASE (no motor motion). On a physical UART the second line may arrive
  after the final queue check: in that case expect STOPPED/COMMAND_ABORTED
  instead of COMMAND_REJECTED. Both paths must leave ENN high and issue a
  new COMMAND_WAIT without a reset. Send a correct BASE with the new
  challenge. A single LF or CRLF remains valid. Bytes arriving after the
  final queue check remain abort requests as before. Real RX faults and
  sustained flooding still fail closed; this is not a continuous-stream
  framing guarantee.
- Recheck host fmt/clippy/tests/RISC-V, example locked fmt/clippy and the
  vibration binary build and app descriptor. The core, transport, configuration,
  velocity conversion, IMU sampling, RMS, sweep and dependency lock are unchanged.
- Flash only the newly built vibration image through IDLab, not historical
  qualification binaries. Run the existing physical protocol under the
  local operator's authorization; no need to repeat the other binaries' tests.
