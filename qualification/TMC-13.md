# TMC-13 — Inhibited two-node register configuration

Base: c0f14696e06a1c6ca2004f6d4f71778596288b30 (TMC-12B).
The previous candidate passed 20/20 nominal starts on the physical UART0
console, but physical transport bounds remain unqualified.

## Scope

New examples/esp32-s3 binary `configuration`, using the qualified
`MotorConfig::prepare` and `Bus::apply_config` API. No change to core,
ESP adapter, dependencies, original probe or integration binary. The
test vectors are for a motor-free inhibited bench, not motor tuning.

Prerequisites are the unchanged two-node wiring, external ENN high and
STEP inhibited through reset/boot, stable low SPREAD, disconnected motors,
correct board power and common ground. Do not energize motors, generate
STEP pulses, send a nonzero VACTUAL, access OTP programming or retry
uncertain writes. Deliver through IDLab only, with target identity and
partition/image hash verification. No hardware run is authorized by
this document alone.

## Independent expected words

| Register | Profile A (16 microsteps) | Profile B (32 microsteps) | Evidence |
| --- | --- | --- | --- |
| GCONF | 000001c0 | 000000c0 | readback (writable mask, SPREAD low) |
| CHOPCONF | 14010053 | 13010053 | readback (writable mask, MRES register-selected) |
| PWMCONF | c10d0024 | c10d0020 | readback (writable mask) |
| IHOLD_IRUN | 00020f07 | 00030c05 | IFCNT and accepted shadow |
| TPOWERDOWN | 00000003 | 00000004 | IFCNT and accepted shadow |
| TPWMTHRS, TCOOLTHRS, SGTHRS, COOLCONF, VACTUAL | 0 | 0 | IFCNT and accepted shadow |

Both profiles use StealthChop, external STEP/DIR single edge, 110 mOhm
sense, nominal internal reference and 12 MHz model clock. Requested
run/hold limits are 900/450 and 750/375 mA RMS respectively; the values
are register test vectors, not measured currents or authorization to
enable the motor. The seven write-only registers cannot be read over
UART; their accepted shadows are evidence of confirmed datagrams,
not physical register observations.

## Scenario and acceptance

1. Prepare both profiles, initialize and require Ready. Read both nodes'
   IOIN, IFCNT, GCONF, CHOPCONF and PWMCONF; preserve baseline raw words.
2. Apply A to node 0, B to node 1, B to node 0, A to node 1. Each application
   must confirm exactly 13 writes; target IFCNT delta modulo 256 is 13,
   peer IFCNT delta is 0. Read back all three readable words on both nodes
   after every application. Target must match profile, peer writable
   bits must equal its preceding snapshot. IOIN must show VERSION 0x21,
   expected address, ENN high, STEP/DIR low, SPREAD low.
3. For each of the seven write-only words in the target, require matching
   requested and accepted values and no observed value; retain epoch and
   sequence. Require Ready after every step. Total application writes:
   52 (26 per node), excluding initialization.
4. Require the final CONFIGURATION_FINISHED marker and all 4 PASS step
   records, 4 APPLY records, 20 READ records (two per node and snapshot),
   28 ACCEPT records, startup and BUS records: 59 records in all.
   Check raw expected/observed data and counters independently, not only
   the final marker. Repeat on the same image if authorized.
5. On a failure, halt inhibited, preserve the raw logs and report the
   failing stage, no retry or automatic recovery. On success halt with
   both drivers inhibited, leaving B on node 0 and A on node 1.

Host CI: all historical checks and fixed-vector test. Xtensa: locked fmt,
clippy and build all three bins, save configuration image with descriptor.
The application reserves 300 million polls under one 10 s absolute
deadline per apply_config, allowing the full cumulative session. Transport
timing bounds and per-stage allowance are unchanged from TMC-12B.
Physical transport guarantees and motor motion remain outside this PASS.
