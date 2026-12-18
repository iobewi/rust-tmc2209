# TMC-19 — UART performance qualification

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

## Phase A candidate implementation

Build-time example-only features: `uart-bench` selects the inhibited
benchmark at 19200; `uart-57600` includes uart-bench and selects 57600
before the bus UART is created. No runtime rate switching or fallback.
The motion binaries and generic crate/ESP adapter remain unchanged.
Default integration keeps its original 19200 behavior and logs.

| Bound (us unless baud) | 19200 | 57600 candidate |
|---|---:|---:|
| maximum bit | 60 | 20 |
| minimum master bit | 50 | 17 |
| minimum slave bit | 45 | 15 |
| gaps | 2000 | 2000 |
| margin | 500 | 500 |
| delivery | 40 | 40 |
| TxDone guard | 5 | 5 |
| snapshot | 50 | 20 |
| GPIO guard | 10 | 10 |

The shorter snapshot is an explicit hypothesis, enforced by the existing
adapter's measured before/after timestamp and strict cutoff checks. It is
not an assertion that the HAL has a physically proven 20 us upper bound.
No shortening of absolute gap, delivery, TxDone or GPIO guards. With
master max 17.5 us, assumed combined submission/TxDone observation,
scheduling and rounding overhead <=12 us, and minimum reset turnaround
8*15 us, the checked feasibility model yields:

- 4-byte request: earliest 800 us, latest 777 us, 23 us modelled slack.
- 8-byte write: earliest 1480 us, latest 1477 us, only 3 us modelled slack.

These are deliberately disclosed unmeasured assumptions, not guaranteed
bounds. A missed window or snapshot overrun is a qualification failure
and must not be bypassed. The longer programmed SENDDELAY is not assumed
in this model. No claim that software observations establish wire timing.
Model is host tested including equality and overflow rejection.

The recovery guard becomes 8140 us and modelled verified VACTUAL
transaction time about 44.9 ms (5 guards plus 240 bits at 57600).
The timed benchmark measures actual intervals and no acceptance is
based on this estimate alone.

## Phase A exact independent mandate

1. Check locked host tree, fmt, clippy, debug/release tests, RISC-V
   check/build and strict docs. Compare with cb946c2 (initial plan).
   Existing root and example locks, core, adapter, wiring and motion
   commands unchanged. Inspect the 20 us snapshot assumption and
   actual fail-closed adapter logic; do not infer physical qualification.
2. Build/check/fmt the existing probe and integration binaries using
   `cargo +esp clippy --release --locked --bin <binary> --features <feature> -- -D warnings`
   and `cargo +esp build --release --locked --bin <binary> --features <feature>`.
   Probe binary name tmc2209-s3-probe. Features uart-bench (19200) and
   uart-57600 (57600). Build/label each image separately, verify its
   descriptor and SHA; no newly introduced firmware binary.
3. Before any delivery confirm independent motor inhibition/power
   isolation, robot secured, no STEP, ENN high; no motion in this
   campaign. Deliver only through IDLab, with operator authorization
   for each image. First run read-only probe at 57600, five starts.
   Check 12 received bytes per node: 4 request echo bytes then 8 reply
   bytes with correct CRC and IOIN, no RX/overflow errors. Record
   observed TxDone and byte timestamps; these observations are not
   the adapter echo proof. Stop if malformed or unexpected traffic.
   No automated resend, no wiring changes.
4. Qualified baseline comparison: integration with uart-bench, one
   full boot. Then integration with uart-57600, one full boot.
   Require RATE_PROFILE and RATE_MODEL at higher baud; audit model
   separately from physical observations. Existing startup,
   initialization and diagnostics must succeed. RATE_BEGIN specifies
   100 rounds and 20 pairs. Each round has two RATE_SAMPLE records
   in node order 0 then 1: typed IOIN read then VACTUAL=0 verified
   write; independent IFCNT reads confirm exact target increment
   and peer unchanged. Expect 100 explicit IOIN reads and 100 zero
   writes per node. RATE_PAIR alternates first node by round parity;
   20 pairs of zero writes, no intervening log or extra reads.
   Check reported write, gap, skew and total durations, and counters
   modulo 256. RATE_FINAL both nodes, no diagnostic faults and ENN
   high, RATE_FINISHED with +120 writes per node since RATE_BEGIN,
   then INTEGRATION_FINISHED. Compare min/median/max for IOIN,
   verified write, pair duration and skew across rates. Exclude
   out-of-band counter reads, logs and initialization from these
   software timings. Stop at first failure, never retry uncertain
   writes or widen/narrow parameters on candidate.
5. On a successful accelerated integration run, repeat on four
   independently authorized MCU resets with TMCs still powered
   (not slave cold resets). Optional separately authorized full
   TMC power cycle only if feasible safely and with no motion;
   report actual reset coverage, not assumed default-state coverage.
   No physical timing claim without independent instrumentation.
   Keep the board inhibited and control released at the end.
   A failed echo proof (including bootstrap) is FAIL, no replay.
   A missing capture is INDETERMINATE. Do not modify or merge PR.

No motion or default baud change in this phase. New rates remain
experimental options. Proceed to TMC-19B only after reviewing results.
