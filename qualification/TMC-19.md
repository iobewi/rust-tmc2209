# TMC-19 — UART performance qualification (planned)

## Baseline and scope

Start from main ef90a0b98d8d21bf58a5c4cb378a338b89f45daa (TMC-18 merged). The last qualified
functional firmware was 187e01c at 19200 baud, on board_1 ESP32-S3,
two BTT TMC2209 V1.3 nodes (0 and 1), UART1 GPIO9 TX through 1 kOhm
to GPIO8 RX/PDN_UART, GPIO17 bus monitor. UART0 console stays at
115200 baud. TMC-18E measured ~109.5 ms per verified VACTUAL write
and ~219 ms per confirmed two-node pair, not physical actuation
latency. E5 IMU disturbance remains unexplained; UART performance
work does not resolve it.

The objective is to increase communication throughput without
weakening CRC, IFCNT, GSTAT, echo separation, bounded waits,
exclusive master ownership, failure invalidation or no-replay
semantics. No public API change is planned; do not modify pinout,
motor profiles, clocks during transactions, or other hardware.
19200 remains the reference until a higher-rate profile is qualified.

## Baseline timing analysis

At 19200 baud (8N1), the verified VACTUAL path transmits four
4-byte read requests (GSTAT, IFCNT before/after, GSTAT final) and
one 8-byte write request: 240 transmitted bits, ~12.5 ms nominal.
Responses and releases are covered by the guard following each
request. The existing experimental bounds are bit=60 us,
gaps=2000 us, margin=500 us, delivery=40 us. The guard recovery
window is 280*60+2000+500+40 = 19340 us per transaction. Five
guards total 96.7 ms, explaining the measured ~109.5 ms with
request transmission. This arithmetic is not a measured physical
bound or a promise of throughput at other rates.

## Qualification sequence

| Phase | Nominal baud | Goal |
|---|---:|---|
| TMC-19A | 57600 | first increased-rate inhibited dialogue |
| TMC-19B | 115200 | proposed nominal profile, contingent on A |
| TMC-19C | 230400 | optional high-rate qualification |
| TMC-19D | 500000 | optional limit exploration only if justified |

Reference: [TMC2209 datasheet rev 1.09](https://www.analog.com/media/en/technical-documentation/data-sheets/TMC2209_datasheet_rev1.09.pdf),
sections 1.2.1, 4.1.2 and SLAVECONF. Autobaud supports nominal
9600..500000 baud with the internal clock per datasheet.
SENDDELAY 2/3 corresponds to 24 bit times; multi-node operation
uses at least 2. A reset can return to 8 bit turnaround (0/1).
The current initialization bootstraps SENDDELAY=2; do not assume
that value before bootstrap or following an unexpected reset.

## Phase A implementation and acceptance plan

- Audit the existing ESP adapter and timing model. Establish a feasible
  conservative echo capture interval for 57600, including request
  earliest transmission, default 8-bit response turnaround, maximum
  RX delivery, snapshot, TxDone guard, clock quantization/tolerance
  and scheduling. Test cutoff boundary and arithmetic independently.
  In particular, keep the current fail-closed behavior when a boundary
  cannot be established. Do not simply scale all timing constants by
  baud, reduce SENDDELAY below the multidrop requirement, or count
  echoed bytes as proof of the response boundary.
- Keep the existing 19200 profile and select a distinct candidate
  rate before constructing an adapter (never reconfigure an active
  bus). Log the chosen rate and full timing bounds while inhibited.
  Use the existing example/probe where feasible, rather than a new
  crate. Any profile bounds not measured on wire are experimental.
- First execute standard locked host tests, fmt/clippy/docs/RISC-V
  checks, and Xtensa checks/build for the candidate example only.
  No direct flashing: verified IDLab delivery, with ENN high and
  STEP inhibited independently, no motor movement in the first
  high-rate campaign.
- Compare both node identities, CRC-checked reads and conservative
  write confirmation against 19200. Use only a fixed safe, typed
  register write while inhibited; verify IFCNT delta modulo 256,
  peer isolation, reset detection and state invalidation, no retry
  of uncertain writes. Test cold starts/reinitialization and repeated
  transactions across both nodes; collect at least 100 successful
  reads and 100 verified writes per node once viable. Stop on first
  unexplained transport error; report any rejected boundary rather
  than adjusting bounds opportunistically or auto-falling back.
- Measure min/median/max verified transaction latency, dual pair
  latency and observable echo timing/error counts. Compare with
  baseline, keeping separate physical wire evidence and software
  timestamps. Without a logic analyzer, physical timing guarantees
  remain BLOCKED even if dialogue passes.
- Only after a separate approval and an inhibited PASS, replay bounded
  TMC-18 commands if needed. No unattended/automatic motion, no
  energized fault injection. Hardware cutoff remains independent.
  An increased-rate functional PASS does not prove hard real-time
  stop latency, absolute rotor position or production safety.

Proceed to 115200 only after reviewing A. Higher phases must establish
their own echo separation feasibility, including reset turnaround,
and are not automatic. Do not merge a rate profile solely because
the compiler succeeds or some frames are received.

This document is the initial plan, not an implementation or a
qualification report. No baud rate or timing bounds are changed
in this initial commit.
