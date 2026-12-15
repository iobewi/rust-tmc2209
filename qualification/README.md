# Qualification plan

Status: planned, no functional verdicts yet. Each PR identifies the exact candidate commit, source revision, commands, independent expected results, observed results and PASS/FAIL/BLOCKED verdicts. A missing test is not a pass. Reviewers must not change the candidate or acceptance criteria during independent qualification.

| ID | Scope | Acceptance evidence |
|---|---|---|
| TMC-00 | Foundation | Formatting, strict Clippy, host release tests and RISC-V build pass; scope and references reviewed |
| TMC-01 | CRC | Independent datasheet-based vectors, exhaustive single-byte inputs |
| TMC-02 | Datagram | Exact bytes for all addresses, register and data boundary cases |
| TMC-03 | Decoder | All fragmentation boundaries, noise, wrong header/register, CRC failures and recovery |
| TMC-04 | Transport | Bounded deadline, short/zero reads, partial writes, flush, echo and I/O errors |
| TMC-05 | Bus | Four addresses, serialized access, turnaround and stale-response recovery |
| TMC-06 | Registers | Independent field/address/access audit against chapter 5; reserved bits and reset semantics |
| TMC-07 | Verified writes | IFCNT wrap, no increment, unexpected increment, uncertain writes and shadow invalidation |
| TMC-08 | Physical conversions | Independent numerical oracle, overflow, quantization, units and RMS/peak limits |
| TMC-09 | Configuration | Inter-register consistency, reset, invalid configuration and both motion modes |
| TMC-10 | Diagnostics | Status and fault decoding, clear semantics, no false claims of physical measurement |
| TMC-11 | Embedded compatibility | Host and target builds, dependency and no_std/unsafe/allocation/integer audit |
| TMC-12 | Physical bench | Two BTT V1.3 devices, electrical validation, communication faults, motion and current measurements |

Detailed test vectors, tolerances and fault injection procedures must be fixed in the relevant implementation PR before independent execution.

## Foundation commands

```sh
rustc --version --verbose
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
cargo check --release --locked --target riscv32imafc-unknown-none-elf
```

Foundation CI is not evidence of functional TMC2209 correctness. Physical OTP programming is excluded from routine qualification.
