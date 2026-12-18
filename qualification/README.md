# Qualification plan

Status: TMC-00 through TMC-11 independently software-qualified; TMC-12B nominal ESP32-S3 dialogue PASS, physical transport qualification pending; TMC-13 inhibited configuration PASS; TMC-14 motor motion pending. Each PR identifies the exact candidate commit, source revision, commands, independent expected results, observed results and PASS/FAIL/BLOCKED verdicts. A missing test is not a pass. Reviewers must not change the candidate or acceptance criteria during independent qualification.

| ID | Scope | Acceptance evidence |
|---|---|---|
| TMC-00 | Foundation | Formatting, strict Clippy, host release tests and RISC-V build pass; scope and references reviewed |
| TMC-01 | CRC | Independent datasheet-based vectors, exhaustive single-byte inputs and independent multibyte vectors |
| TMC-02 | Datagram | Exact bytes for all addresses, register and data boundary cases |
| TMC-03 | Decoder | All fragmentation boundaries, noise, wrong header/register, CRC failures and recovery |
| TMC-04 | Transport | Bounded deadline, short/zero reads, partial writes, flush, echo and I/O errors |
| TMC-05 | Bus | Four addresses, serialized access, turnaround, stale-response recovery and unconfirmed write-only bootstrap; requires TMC-04 transport invariants; no Ready claim |
| TMC-06 | Registers | Independent field/address/access audit against chapter 5; reserved bits and reset semantics |
| TMC-07 | Verified writes | IFCNT wrap, no increment, unexpected increment, uncertain writes, shadow invalidation and complete initialization through Ready |
| TMC-08 | Physical conversions | Independent numerical oracle, overflow, quantization, units and RMS/peak limits |
| TMC-09 | Configuration | Inter-register consistency, reset, invalid configuration and both motion modes |
| TMC-10 | Diagnostics | Status and fault decoding, clear semantics, no false claims of physical measurement |
| TMC-11 | Embedded compatibility | Host and target builds, dependency and no_std/unsafe/allocation/integer audit |
| TMC-12 | Physical bench | Two BTT V1.3 devices, electrical validation, communication faults, motion and current measurements |
| TMC-13 | Inhibited configuration bench | Two distinct profiles swapped between addressed nodes, verified writes and readable register readback, no motion |
| TMC-14 | Motor motion bench | Local authorization, finite STEP/DIR, individual and paired movements, diagnostics and inhibit on completion/failure |

## Functional traceability

| Datasheet scope | Qualification |
|---|---|
| Chapters 4–5: general registers, addressing, OTP read/defaults, IFCNT, NODECONF, IOIN, GSTAT | TMC-01–07, TMC-09–10 |
| Chapter 5.2: velocity thresholds, standstill delay, power-down | TMC-06, TMC-08–09 |
| Chapters 5.3, 11–12: StallGuard4 and CoolStep | TMC-06, TMC-09–10, TMC-12 |
| Chapters 5.4, 13–14: sequencer, MSCNT/MSCURACT, interpolation, STEP/DIR settings and VACTUAL | TMC-06, TMC-08–10, TMC-12 |
| Chapters 5.5, 6–7: chopper configuration, StealthChop2/SpreadCycle, PWM tuning and mode transition | TMC-06, TMC-08–10, TMC-12 |
| Chapters 8–10: external/internal sensing, VREF, RMS/peak and quantization | TMC-08–09, TMC-12 |
| Chapters 15–18: diagnostic flags, reset, initialization, oscillator and timing | TMC-04–10, TMC-12 |
| Chapters 2–3, 19–21: electrical and board integration constraints | TMC-12; not generic software functionality |

OTP register representation and read/default behavior are covered by TMC-06/09; irreversible programming is excluded from ordinary qualification and requires a separate authorized protocol before being released. External pulse generation, ramping, mechanical control and PCB design are outside the crate scope.

## Cross-layer acceptance scenarios

- A read of register X times out, then B requests X: inject a valid late A reply with all seven bounded interbyte pauses and delayed delivery through upstream buffers; no B transaction may begin until proven quiescence, and no A reply may be attributed to B (TMC-03/04/05).
- Partial request and ambiguous TX completion: verify 63-bit interbyte reset, 12-bit idle recovery, worst-case response/release window including G, delayed adapter buffers, bounded recovery and Faulted when guarantees are unavailable (TMC-04/05).
- Initial SENDDELAY at reset, missed bootstrap write, earliest 8-bit reply, guard before every subsequent emission including same-node writes, initial GSTAT reset flag, reset during IFCNT verification and reset of a single node: no Ready before all nodes are confirmed and final drain completes; rebootstrap after detected reset (TMC-05/07/09/12).
- Accepted write with lost confirmation, IFCNT wrap/reset, unexpected increment and W1C event between attempts: report uncertainty, invalidate shadows, no blind replay (TMC-07/09/10).
- Loss of response attribution, reset and read/write-only state: verify per-node epochs and invalidation of every potentially affected shadow (TMC-05/06/07/09).

All above scenarios require zero false successful attribution and zero unintended automatic side-effecting retries. Timing limits must follow the adapter contract and datasheet; target/bench measurements validate that contract. TMC-05 depends on successful TMC-04; it qualifies raw serialized transactions in an internal test harness and the guarded write-only bootstrap up to an unconfirmed Initializing state, including RX readiness for an 8-bit response and guards after probes. It must not expose ordinary production traffic or claim Ready. TMC-06 supplies typed register semantics. TMC-07 depends on TMC-05/06 and qualifies IFCNT verification, ordered GSTAT acknowledgement and the complete initialization sequence through Ready, including all failure paths. Only TMC-07 may establish a software Ready verdict; TMC-12 validates physical timing assumptions including G, early capture and two-node recovery. TMC-05 timing tests use a bounded simulated transport and do not claim physical validation. Before independent execution of each future qualification, freeze the exact reference revision, independent oracle, inputs/fault schedule, observed quantity, expected output and numerical tolerance or explicit pass condition. Record host, target and bench evidence separately.

## Foundation commands

```sh
rustc --version --verbose
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
cargo check --release --locked --target riscv32imafc-unknown-none-elf
```

Foundation CI is not evidence of functional TMC2209 correctness. Physical OTP programming is excluded from routine qualification.
