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

## TMC-19A-R1 — differential correction after failed initialization

Independent TMC-19A on cd2ff0c: software PASS (100 tests), read-only
57600 probe PASS (5 starts, both nodes); 19200 reference PASS (200
samples, 20 pairs, +120 IFCNT per node). Median IOIN 64.413 ms,
verified write 109.443 ms, pair 218.886 ms. Accelerated integration
FAIL on first bootstrap write with EchoBoundaryUnavailable. No
RATE_BEGIN, retry or further reset. The probe observed retained
SENDDELAY; slave reset/default turnaround remains untested. Exact
reason for original snapshot failure was not observed.

R1 supersedes the phase A model and its unchanged-adapter assertion:
a valid outbound 8-byte write does not elicit a reply within the
existing intact-request, exclusive-master, no-unsolicited-traffic
envelope. Validate sync, node address, direction, length and CRC
before UART submission. Reject malformed or unsupported frames.
A read keeps exactly the original earliest reply formula
(submission + 40 master-min bits + 8 slave-min bits), even after reset.
An intact write uses a finite local capture cutoff at submission +
Timing::wire_window() (6580 us fast, 14740 us baseline); this is a
deadline, not a physical reply bound. Both require conservative TxDone
plus delivery before finalizing, enforce the unchanged per-snapshot
duration and strict cutoff, and verify exact echo and its terminating
boundary in Transport. Never classify RX by content/count. The full
generic bus guard, IFCNT, GSTAT, drain, idle, cancellation and no-replay
semantics are unchanged. No claim for arbitrary corruption into a
different valid read request or unsolicited traffic.

The 3 us write reply slack is removed as inapplicable. The 23 us read
model remains hypothetical. No timing constants, dependencies, locks,
generic core, wiring or motion firmware changed. The ESP adapter now
returns detailed EchoWindowMissed or EchoSnapshotInvalid errors with
transmitted length, timestamps and cutoff/bound, instead of an opaque
Unavailable for those two failures. No logging inside UART operations.
InvalidRequest is rejected before HAL submission. New errors remain
transport failures and never authorize replay.

### R1 mandate (supersedes conflicting instructions above)

1. Qualify only the exact R1 candidate, differential against cd2ff0c.
   Audit the outbound classification, read cutoff, finite write cutoff,
   TxDone + delivery, exact echo and unchanged full guard. Exercise
   malformed direction, length, address, CRC, arithmetic overflow,
   strict cutoff equality, snapshot duration, missing/extra echo and
   no-replay behavior. Existing root tests plus new UART request tests;
   fmt, clippy, debug/release, RISC-V, strict docs. Build all existing
   example binaries at default 19200, plus the two integration benchmark
   rates with locked Xtensa tools. No new binary; unchanged sonde.
2. Repeat the inhibited 19200 benchmark on R1 (adapter changed for both
   rates); require complete 200 RATE_SAMPLE, 20 RATE_PAIR, +120/+120
   IFCNT and final diagnostic records. Compare medians with cd2ff0c.
   No physical action without the operator's authorization and independent
   motor power isolation/inhibition, including during reset. IDLab only.
3. Run accelerated integration once at 57600 with the same precautions.
   RATE_MODEL read_slack_us=23 write_capture_limit_us=6580; this is
   modelling, not wire evidence. All the same acceptance criteria as
   phase A. On first failure, preserve exact detailed error (tx_len,
   timestamps, cutoff and snapshot bound); distinguish missed window
   from snapshot invalidity, or report other exact cause. No retry,
   no adjustment of bounds, no fallback. Do not send further commands.
4. Only after a complete PASS, four individually authorized MCU resets
   with the TMCs still powered. If safely feasible, separately request
   explicit permission for a TMC power cycle to exercise reset
   turnaround; record actual coverage. No motion. Existing probe
   results carry forward since its source and baud are unchanged.
   Report min/median/max read, verified write, pair and observed skew.
   Physical timing remains BLOCKED without external instrumentation.
   Leave the board inhibited, control released; do not merge.

## Phase A-R1 result

Independent report on 78a2fd4: PASS functional inhibited dialogue; 105
tests, Xtensa all default binaries and both benchmark profiles, independent
oracle 17.6 million frames. 19200 reference and five complete 57600
starts (one + four MCU resets), all counters and final diagnostics
conforming. Median IOIN 64.438 / 26.670 ms, verified write 109.477 /
45.152 ms, paired write 218.949 / 90.301 ms.

Additional cold campaign: VM/VIO power cycle caused automatic MCU boot.
Both nodes initialized (reset observed/cleared, IFCNT 3), 188 complete
samples before operator-side reset inadvertently interrupted first boot.
Next boot completed 200 samples, 20 pairs, +120/+120 and diagnostics.
Cold initialization PASS; uninterrupted first cold benchmark remains
INDETERMINATE. No motion; no blind replay. Physical bounds BLOCKED.
After any physical power cycle read UART history before any reset.
This procedure reservation carries forward to B.

## Phase B — 115200 baud, experimental FIFO visibility

Same two existing probe/integration binaries; build-time feature
`uart-115200` includes uart-bench. If both rate features are present,
115200 takes precedence. Default and 57600 profiles retain their
wire-start cutoff and unchanged numeric bounds; motion builds remain
19200. No dependencies, locks, wiring or generic core changes.

| Bound (us unless baud) | 19200 | 57600 | 115200 candidate |
|---|---:|---:|---:|
| maximum bit | 60 | 20 | 10 |
| min master bit | 50 | 17 | 8 |
| min slave bit | 45 | 15 | 7 |
| RX visibility lower bound | 0 | 0 | 64 |
| gaps | 2000 | 2000 | 2000 |
| margin | 500 | 500 | 500 |
| delivery | 40 | 40 | 40 |
| TxDone guard | 5 | 5 | 5 |
| snapshot | 50 | 20 | 20 |
| GPIO guard | 10 | 10 | 10 |

With integer microseconds, earliest wire reply is 40*8+8*7 = 376 us.
Master max 8.75 us and overhead <=12 us are modelling assumptions:
latest snapshot end 350+12+5+40+20 = 427 us, so the old cut-off
cannot work under this model. Read capture may instead finish strictly
before the earliest readable byte, if the UART provides a defensible
lower bound on RX FIFO visibility. Proposed 64 us = eight receiver
minimum bit periods yields cutoff 440 us and model slack 13 us.
This is NOT a measured or specified ESP32-S3 lower bound; the TRM
describes FIFO buffering, not that quantitative guarantee. It requires
independent qualification, including conditions where the UART reports
framing/overflow errors. An early publication violating the assumption
cannot be ruled out by successful ordinary transactions. No arbitrary
corruption guarantee. The opt-in constructor checks its sanity limit
and default zero preserves existing semantics. Do not select this
profile for motion or production solely on functional evidence.

Source references: see docs/esp-integration.md, TMC-19B. Slave reset
turnaround remains eight bit times as documented in TMC2209 rev 1.09
section 4.1.2. No reliance on programmed SENDDELAY=2. Writes retain
R1 local capture deadline (4540 us); no new delay of any kind.
Full 5340 us recovery window preserved from timing formula; model
verified write ~28.8 ms, pair ~57.6 ms, not an acceptance criterion.

### Phase B independent mandate

1. Differential against 78a2fd4: root locked fmt, clippy, debug/release,
   RISC-V check/build, strict docs. Five existing firmware binaries at
   default Xtensa plus probe/integration benchmark features (19200,
   57600, 115200); inspect new opt-in only used by 115200 integration.
   Check checked arithmetic, zero default, visibility sanity cap, read
   vs write isolation, delivery and strict snapshot equality/overflow.
   Independently verify the 376/427/440 us model and its explicit
   receiver hypothesis; do NOT treat FIFO docs or successful traffic as
   proof of 64 us. Do not adjust timings on the candidate.
2. With Lionel's explicit authorization and independent motor
   inhibition throughout boot/reset, deliver 115200 read-only probe via
   IDLab, five starts. Expect two identities, exact 4+8 echo/reply bytes,
   validated CRC, no RX/overflow errors. Record software timings and
   actual retained/reset configuration. Inability to verify byte
   visibility physically is BLOCKED, not PASS; a probe PASS only proves
   dialogue. Stop on first anomaly, no replay.
3. Re-run 57600 integration once as regression (shared adapter changed).
   Then run 115200 integration once. Expect RATE_PROFILE baud=115200
   bit_max=10 master_min=8 slave_min=7 plus unchanged fixed guards,
   RATE_MODEL read_slack_us=13 write_capture_limit_us=4540
   rx_visibility_min_us=64, and complete initial diagnostics then 200
   RATE_SAMPLE, 20 RATE_PAIR, +120/+120 IFCNT, RATE_FINAL and finish.
   Verify exact counters and peer isolation for each transaction.
   Compare min/median/max with A-R1. Stop first error, capture precise
   diagnostic, no retry/fallback/retuning.
4. Only after complete success, four separately authorized MCU resets.
   Then one separately authorized true TMC power cycle of VM/VIO with
   independent inhibition. Coordinate with Lionel and READ UART
   HISTORY FIRST: the MCU may restart automatically. Do not issue a
   reset if the boot is running or finished. Require full 200/20 and
   +120/+120 on that first cold boot; document actual reset evidence,
   no inferred 64 us or physical turnaround proof. If interrupted,
   report INDETERMINATE for that cold run. No automatic replay.
5. Keep motors inhibited, release IDLab control. No motion, no code
   changes by qualifier, no merge. Physical timing/visibility and
   production guarantees remain BLOCKED without external evidence.
   If B is functionally successful, review instrumentation/architecture
   before C; expansion of this hypothesis is not automatic.


## Phase B-R1 — full transaction transcript (experimental)

B on 028c642: 108 host tests, Xtensa and independent oracle PASS.
115200 read-only probe passed five starts; 57600 regression passed.
115200 initialization and all 200 individual samples passed, but the
first pair failed in the second write's verification read:
EchoWindowMissed, tx_len=4, end=380 us, now=423 us, cutoff=440 us
(relative to the read submission). Only 17 us remained for the
20 us snapshot. No completed pairs, resets or cold boot at 115200.
Median read 17.219 ms, verified write 29.041 ms; no qualified gain.
This is a failure of the strict capture schedule, not evidence that
the hardware UART cannot communicate at this baud.

R1 adds an explicit experimental Echo::Transcript policy and an
opt-in EspUart constructor. Scope: UART1 integration with uart-115200
only. Default 19200 and 57600 keep Echo::Present and all existing
strict classification, bounds, and firmware profiles. The B visibility
constructor remains available but no example uses its nonzero bound.
No wiring, dependencies, locks or motion commands change.

After fresh RX arm and validated TX, poll hardware TxDone and the
existing guard. Collect the ordered raw epoch without a narrow
echo snapshot or the 64 us FIFO visibility assumption. The independent
GPIO17 latch is armed before the existing wire idle interval; require
continuous idle over [end+wire_window, end+recovery_window-L]. Retain
ALL RX bytes through end+recovery_window, with a final empty snapshot
after that boundary. Only then verify exactly 12 bytes for a read
(4 exact request echo + 8 reply) or 8 exact bytes for a write. A
13th byte fails immediately, and shorter or longer-than-expected
transcripts fail. Decode read sync/master/register/CRC; existing
GSTAT, IFCNT, readback, shadow invalidation, recovery and no-replay
rules remain in effect. No early publication or silent tail discard.

The alternative contract assumes intact outbound requests, exclusive
master, no unsolicited traffic, and ordered lossless RX or reported
failure. Exact length and prefix are NOT independent temporal echo
classification: compensating loss/insertion or arbitrary corruption
into a valid transcript is outside its guarantee. This policy is
not equivalent to Echo::Present and is not production-qualified.
All physical bounds and HAL fault-path limitations remain BLOCKED.
No new physical claim is made from functional qualification.
The 115200 timing window is still 4540 us wire / 5340 us recovery,
including 40 us final delivery. No reduced guard or timeout.
See the [ESP integration notes](../docs/esp-integration.md).

### B-R1 independent qualification mandate

1. Differential against 028c642 (this addendum supersedes phase B
   instructions where conflicting). Audit core transport/bus and adapter
   changes: default unsupported, explicit mode selection, fresh epoch,
   hardware TxDone, complete raw capture, no count truncation, independent
   idle proof before the same guard, final empty snapshot after absolute
   delivery, exact lengths/prefix, CRC, IFCNT, error invalidation and
   no-replay. Oracle cases: valid read/write, every truncated prefix,
   extra bytes at start/middle/end including delayed tail, bad echo,
   invalid response sync/master/register/CRC, RX/idle error, early
   completion, overflow/count violation, stale epoch, timeout and
   exhausted polls, uncertain accepted write and recovery. No claims for
   compensating corruption or unsupported hardware guarantees.
   Locked fmt/clippy, debug/release, RISC-V check/build and strict docs;
   build all five default Xtensa binaries and probe/integration for each
   benchmark rate. Do not modify the source or constants.
2. Probe results from B carry forward (unchanged executable behavior).
   With Lionel's authorization, independent motor power isolation and
   ENN inhibition including reboot, run 19200 and 57600 regression once
   each, then one 115200 integration benchmark via IDLab. Expect
   RATE_MODEL mode=transcript read_bytes=12 write_bytes=8 recovery_us=5340
   only at 115200; all original fixed guards, both identities, 200
   RATE_SAMPLE, 20 RATE_PAIR, +120/+120 IFCNT, RATE_FINAL and finish.
   Verify peer isolation and compare min/median/max with A-R1 and B.
   No movement, no other writes than the existing initialization and
   typed VACTUAL=0 benchmark, no automatic retry/fallback/retuning.
   Stop first failure with precise logs and no replay.
3. After complete success only, four authorized MCU resets. Separately
   authorize a true VM/VIO cold cycle with independent inhibition.
   READ UART HISTORY BEFORE RESET: the MCU may restart automatically.
   Require a complete first cold boot; document actual reset evidence.
   If interrupted, cold run is INDETERMINATE. No physical timing or
   FIFO-losslessness claim without independent evidence.
4. Leave drivers inhibited and release IDLab control. No motion, code
   modifications or merge by qualifier. Report functional verdict
   separately from BLOCKED physical/production qualification.


### B-R1 independent outcome (f43673e)

Operator/qualifier report: software and independent oracle PASS;
19200 and 57600 regression PASS. Seven complete inhibited benchmarks
at 115200 (five normal starts and two after power-cycle procedures)
passed 200 RATE_SAMPLE, 20 RATE_PAIR, +120/+120 IFCNT and final diagnostics.
Five-start min/median/max (ms): read 17.243/17.253/17.308, verified
write 29.079/29.095/29.218, pair 58.170/58.192/58.291.
19200 and 57600 median verified writes: 109.459 and 45.131 ms.
One power-on with ESP before VM failed closed (echo only, no reply).
Operator reproduced the supply-order dependence. With VM before ESP,
subsequent captured benchmarks passed, but the initial IFCNT values
84/83 and 13/12 indicate prior accepted writes. The operator reports
USB connection/IDLab reconnection resets after an initial automatic
boot; the precise cause of that extra reset was not independently
established. First cold boot not fully captured: INDETERMINATE.
Indirect evidence supports dialogue after power-on, not an independent
proof of the default SENDDELAY (bootstrap sends SLAVECONF before the
first read) or physical timing. No motion. Physical bounds BLOCKED.

## Phase C — 230400 then 460800 baud, inhibited transcript benchmark

Differential against f43673e. No changes to the library, generic
transport, ESP adapter, dependencies, lockfiles, wiring, motion
firmware or UART0 console. New build-time features
`uart-230400` and `uart-460800` include uart-bench and affect only
the existing read-only probe and integration. Highest selected baud
wins if features are combined. Default 19200 and 57600 keep strict
echo separation. At 115200 and above the B-R1 full transcript,
exact lengths, CRC, IFCNT, independent GPIO17 idle guard and
no-replay rules remain unchanged.

| Profile (microseconds unless baud) | 115200 | 230400 | 460800 |
|---|---:|---:|---:|
| maximum bit | 10 | 5 | 3 |
| minimum master bit | 8 | 4 | 2 |
| minimum slave bit | 7 | 3 | 1 |
| RX visibility | 0 | 0 | 0 |
| gaps | 2000 | 2000 | 2000 |
| margin | 500 | 500 | 500 |
| delivery | 40 | 40 | 40 |
| TxDone guard | 5 | 5 | 5 |
| snapshot (unused in transcript mode) | 20 | 20 | 20 |
| GPIO guard | 10 | 10 | 10 |
| wire window (204 B + G + M) | 4540 | 3520 | 3112 |
| recovery window (280 B + G + M + L) | 5340 | 3940 | 3380 |

These are explicit experimental timing hypotheses, not measurements.
No fixed time margins are reduced. The lower bit limits are constructor
sanity values, not used as a transcript cutoff. At higher baud the
UART signal integrity, HAL RX error handling and GPIO monitor physical
coverage still need independent evidence. Datasheet Rev. 1.09 section
4.1.1 specifies maximum baud fCLK/16; section 18 describes a nominal
12 MHz internal oscillator. The resulting 750 kbaud is nominal
arithmetic, NOT a qualified operating point. No external clock change
or baud above 460800 is requested. Reference:
https://www.analog.com/media/en/technical-documentation/data-sheets/tmc2209_datasheet_rev1.09.pdf

### C independent qualification mandate

1. Confirm diff against f43673e: only example feature/profile/rate
   selection, host profile tests and documentation. Verify all five
   rate selections (highest feature wins in both probe and integration),
   both new features activate uart-bench, defaults and motion unchanged,
   all new fixed constants preserved and all expected window arithmetic.
   Locked fmt/clippy, debug/release tests, RISC-V check/build, strict
   docs; Xtensa fmt/clippy/build all five default binaries and probe
   plus integration for all five benchmark rates. No source changes.
2. With explicit operator authorization and independent motor inhibition
   and motor power isolation across boot/reset, run 115200 integration
   regression once via IDLab. Verify complete 200/20, +120/+120 and
   diagnostics against B-R1. Then at 230400 run the existing read-only
   probe (one boot plus four authorized MCU resets). Confirm both IOIN
   identities, exact 4+8 transcript, response CRC, zero RX/overflow
   errors. Then integration at 230400, one boot plus four authorized
   MCU resets only after complete initial success. Require RATE_PROFILE
   baud=230400 bit_max=5 master_min=4 slave_min=3 and RATE_MODEL
   mode=transcript read_bytes=12 write_bytes=8 recovery_us=3940.
   Exact 200 RATE_SAMPLE, 20 RATE_PAIR, +120/+120 IFCNT, peer checks,
   final diagnostics and INTEGRATION_FINISHED in every complete run.
3. Only if step 2 passes, independent authorization for 460800:
   same probe and integration campaign, with baud=460800 bit_max=3
   master_min=2 slave_min=1 recovery_us=3380. Stop at first failure,
   preserve exact logs, no automatic retry/fallback/retuning. Do not
   silently switch rates or replay uncertain writes. If a rollback to
   a much lower baud is separately requested, power-cycle the drivers
   safely rather than assume automatic resynchronization.
4. Optional separately authorized true cold TMC reset at highest
   passing rate; keep ESP and IDLab connection alive if wiring permits.
   Verify no autonomous MCU boot/traffic between driver power cycle
   and an authorized single MCU reset; VM/VIO ready before MCU starts.
   Read history before any reset. If first boot missed or interrupted,
   retain INDETERMINATE for direct cold coverage. Counter alone does
   not prove default SENDDELAY. Do not connect powered signals to
   unpowered I/O outside the hardware's electrical limits.
5. Report min/median/max for IOIN, verified zero writes, pairs and skew
   per rate; compare with B-R1. Fixed margins dominate at higher rates,
   so no proportional speedup is required. Physical bounds remain
   BLOCKED. No motion, arbitrary register writes, firmware changes
   or merge by qualifier. Release IDLab control, keep inhibited.


### Phase C independent outcome (0755783)

Reported PASS: 116 host tests, strict doc/RISC-V/Xtensa (five default
binaries, ten bench images), 115200 regression and both 230400/460800
probes and integration (five starts each). Each integration run
200/20, +120/+120 IFCNT, diagnostics and final inhibition.
Medians in ms (IOIN / verified write / pair):
115200 17.253/29.095/58.192; 230400 12.539/21.044/42.090;
460800 10.597/17.719/35.439. Highest-rate cold run not executed.
Physical timing, signal integrity and lossless FIFO remain BLOCKED.

## Phase D — 230400 production-candidate qualification

Decision: select 230400 as the IOBEWI reference candidate, not an
already qualified production setting. 460800 improves verified write
latency only 15.8% over 230400; a wider nominal bit time is a choice
of margin, not measured noise immunity. Default library/example
baud remains unchanged. No dependencies, locks, pin or protocol
changes. Fixed guards unchanged; under the candidate timing,
wire=3520 us, recovery=3940 us.

Build-time features (existing binaries):
- `uart-production`: integration/probe at 230400, fixed priority
  over other selected rate features; short 200/20 benchmark.
  PROD_BOOT prints per-node initial_reset evidence and IFCNT after
  initialization. For cold runs independently establish rail discharge
  and no earlier MCU activity; IFCNT by itself is insufficient.
- `uart-production-soak`: short benchmark replaced by 25000 rounds
  over both nodes, each node/lap one typed IOIN read and one verified
  VACTUAL=0 write = 50000 reads + 50000 writes (100000 primary typed
  operations; internal and peer-check reads additional). Exact
  IFCNT +1 target, peer unchanged, checked after EVERY write;
  modulo 256, expected +25000 per node, modulo delta 168.
  SOAK_CHECK every 100 rounds (250 lines) after full checkpoints,
  cumulative read/write counts and elapsed us, SOAK_FINISHED after
  both final diagnostics. No pairs in soak, no reset or retry.
  Estimated about 50 minutes using C medians plus logging overhead.
- `uart-production-recovery`: before normal initialization, read
  IOIN from independently confirmed absent node 2, require exact
  TranscriptLength 12/4, no write to absent node. Explicit cancel,
  fresh idle/delivery guard and drain, then initialize real nodes.
  Separately inject zero total poll allowance on typed read before
  any transmission; require Recovering, reject next read, explicit
  recover -> Uninitialized, reinitialize -> Ready, complete
  normal short benchmark. These are distinct fault scenarios, not
  proof of arbitrary physical failure recovery or uncertain-write replay.
- `uart-production-motion`: only changes the existing vibration
  binary's UART1 profile to 230400/full transcript; UART0 115200,
  nonce command gate, STOP/inhibit, motion planning and limits unchanged.
  No automatic motion. All other motion binaries remain unchanged.

Adapter differential: in transcript mode, cancellation after TX has
completed takes a fresh conservative completion upper bound at
observation time. Otherwise the old absolute TX timestamp can place
the new recovery idle interval in the past (e.g. error after full
transcript validation). Never claim retrospective idle; use the
entire existing recovery interval from the new upper bound. No
additional TX or implicit replay; legacy strict modes unchanged.
Uncertain write handling remains unchanged. A recovery failure
must latch Faulted; no automatic reset or retry.

### D independent qualification mandate

1. Audit diff against 0755783. Source/format/Clippy/debug/release,
   RISC-V, strict docs, all default Xtensa builds, both older and C
   profiles and four D feature builds. Check combined priority and
   unchanged defaults. Independently validate the fresh cancellation
   bound (including error after original guard), no replay, absence
   read-only and budget fault paths, soak counts, modulo counter
   arithmetic and checkpoints. Existing host regression unchanged.
   No physical action until relevant build and audit pass.
2. With explicit operator authorization, independent motor
   inhibition throughout boot/reset, run short 230400 integration
   with `uart-production`, 20 complete warm starts including the
   first boot (19 authorized MCU resets). Exact 200/20, +120/+120 and
   final records per start. Require stable identities and no errors.
   Ten separately authorized true TMC power cycles with ESP/IDLab
   kept connected if electrical wiring permits; safely isolate
   powered signals from unpowered I/O if necessary. VM/VIO ready
   before one authorized MCU reset. Read history before resetting;
   require a full first boot, PROD_BOOT initial_reset=Some(true)
   per node with consistent IFCNT, then normal short benchmark.
   First boot missing/interrupted = INDETERMINATE, not PASS; no
   automatic replay. If wiring or operator access prevents cold
   work, report BLOCKED. No claim that bootstrap leaves reset
   SENDDELAY in place for the first read.
3. Endurance: one independently authorized inhibited delivery of
   integration with uart-production-soak. Allow uninterrupted runtime
   (~50 min); keep connection active, avoid automatic reset/replay.
   Capture exactly 250 monotonically ordered SOAK_CHECK checkpoints
   (round 100..25000 step 100), correct modular counters for both,
   50000 primary reads, 50000 primary verified writes, no failures,
   SOAK_FINISHED, RATE_FINAL and INTEGRATION_FINISHED. Counter
   expectation advances +100 per node per checkpoint, +168 modulo
   overall. Per-write verification occurs in firmware before each
   checkpoint; compact logs are not independent per-frame evidence.
   Any missing checkpoint/result = INDETERMINATE.
4. Recovery: separately authorized inhibited recovery image, confirm
   no node at address 2 (no cabling manipulation needed on this
   two-node board). Require RECOVERY_ABSENT 12/4 guard complete
   and RECOVERY_BUDGET expected error/Uninitialized/Ready before
   the complete short benchmark. Never blindly replay a write.
   Optional actual disconnection/corruption test needs safe fixture,
   separate authorization, power-off wiring unless rated for
   switching, and independent traces; not implied by absent address.
5. Motion/EMI: only with independently authorized operator present,
   wheels free/secured, no contact, independent cutoff and established
   current/power limits from TMC-14/18. Build existing vibration
   with uart-production-motion; verify PROD_MOTION and command wait
   while inhibited. Use existing nonce-gated DUAL lr then rl (one
   command per explicit approval), both directions and verified
   VACTUAL+IFCNT/read diagnostics, no faults, operator observation.
   Separately authorize DUAL + STOP and a new normal command
   without reset; no automatic restart. Preserve TMC-18E acceptance
   conditions, limits, and inhibition-before-logging. Do not modify
   current, speed, or timing during qualification. If unavailable
   report BLOCKED rather than infer rotation.
6. Physical production envelope: independently measure actual
   bit times, TX completion bound, response and idle/delivery
   bounds, GPIO edge detection and signal integrity (including
   motor operating states, supply and temperature envelope).
   Verify bounded HAL errors and FIFO loss/error reporting, plus
   representative fault conditions. If no analyzer/fixture, mark
   these BLOCKED and production qualification not established,
   even on a functional PASS. Stop at first unexpected failure,
   preserve exact logs, no retry/fallback/retuning. Leave inhibited;
   no merge or production/default promotion by qualifier.

## Final report and closure — TMC-19D-R1

Independent qualification reported on 2026-12-18, candidate
`5df7f71de201cfb298b57b921246adc07c00612f`, board_1 (ESP32-S3, two BTT TMC2209 V1.3).
**Functional PASS; physical production envelope BLOCKED.**

| Stage | Verdict | Evidence reported |
| --- | --- | --- |
| D1 | PASS | 116 debug/release tests, fmt, Clippy, RISC-V check/build, strict docs, Xtensa default and rate/production builds; R1 excludes the empty pair loop in soak. |
| D2 warm | PASS | 20/20 starts, 200 samples and 20 pairs each, IFCNT +120 per node during benchmark. |
| D2 cold | PASS | 10/10 TMC 12 V cycles with ESP connected; both initial_reset=Some(true), initial IFCNT=3, complete benchmark. |
| D3 | PASS | 250 checkpoints, 50000 primary reads and 50000 verified writes; IFCNT 249 to 161 on both nodes (+168 modulo 256); 48.9 min, no errors, final records present. |
| D4 | PASS | Absent node 2 read: 12 expected/4 received, fresh guard; budget fault, explicit recovery/reinitialization and complete benchmark; no write to absent node. |
| D5 | PASS electrical | Both DUAL orders, STOP during 10/-10 rpm (M3bis), confirmed zero cleanup on both nodes, restart without reset; operator observed rotation. |
| D6 | BLOCKED | No analyzer/fixture; physical timing, signal integrity, GPIO and FIFO guarantees not established. |

D3 ran last. Its compact checkpoints attest firmware per-write checks,
not independent per-frame measurements. Direct capture matched IDLab
history with no reported lost console bytes. M3 was repeated with explicit
operator authorization because the first STOP reached the final zero pair
after IDLab latency, not during rotation.

Median warm/cold IOIN read: 12.525 ms; verified write: 21.045 ms;
verified pair: 42.092 ms. D5 median pair 42.206 ms, write-start skew
21.158 ms. Compared with 19200 baud (218.949 ms pair), the pair is
5.20 times faster. 460800 remains an experimental benchmark profile.

### Maintainer decision

230400 baud, full transcript mode, is the IOBEWI functional reference
for this bench, selected explicitly using the production example
features. No default baud, code, timing bounds or dependency changes
are made by this documentation closure. Legacy profiles remain available.

VM/VIO must be ready before MCU initialization; ESP-first power-up
previously failed closed. D5 IMU peaks up to 3.15 g, including elevated
peaks at zero-speed pairs, may reflect external impacts transmitted
through the desk (operator reported possible chair contact); not proven.
The TMC-18E IMU reservation remains. No mechanical synchronization,
position or physical stop latency guarantee follows from these tests.

The full transcript does not prove physical echo/reply separation,
absence of compensated corruption or FIFO loss. Timing bounds remain
hypotheses. Qualification covers one ambient-temperature bench, not
electrical perturbation, real disconnection, temperature/supply envelope
or industrial safety. D6 remains BLOCKED; functional closure does not
waive it. Independent report and raw evidence were retained by the
qualifier (100 SHA-256 entries reported); the maintainer has not
independently accessed those raw captures.
