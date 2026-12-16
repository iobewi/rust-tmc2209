# TMC-11 — Software integration qualification

Base: merged TMC-10, commit 03f99880f0f7faf9827a2d40e925e24060a2cdaf.
The candidate adds integration tests and documentation only. No production
behavior change. TMC-00 through TMC-10 independent PASS evidence remains
applicable to identical production files.

## Acceptance

- Record exact candidate, clean tree, compiler and Cargo versions.
- Run cargo tree --locked, fmt --all --check, clippy --locked
  --all-targets -- -D warnings, test --locked, test --release --locked,
  and check --release --locked --target riscv32imafc-unknown-none-elf.
- Build actual target library: cargo build --release --locked
  --target riscv32imafc-unknown-none-elf --lib.
- Build docs: RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps.
- Expect 65 runtime tests (64 historical + public lifecycle) and one
  historical compile-fail doctest. Both push and PR CI must pass.
- Compare src/, Cargo.toml, Cargo.lock and historical tests against base
  byte for byte. Audit no_std, forbid unsafe, no allocator, no floats,
  no dependencies, bounded waits and checked arithmetic on public inputs.
  Inspect target artifact/symbols where available; distinguish build
  evidence from a linked/running ESP32-P4 firmware.
- Review public APIs, sealing and opaque invariants (Address,
  RegisterAddress, VelocitySetting, PreparedConfig, Diagnostics),
  typed permissions, OTP exclusion and error paths.
- Independently review and run the public API lifecycle in tests/integration.rs.
  Confirm two-node initialization, separate configurations, explicit
  VACTUAL, diagnostics, accepted write with lost confirmation, bus-wide
  invalidation, blocked traffic, recovery, new epoch, explicit
  reconfiguration and resume. Verify zero automatic retry and no
  automatic restoration of motion or accepted shadows.
- Add a small independent scenario or equivalent external harness for
  reset detection and recovery failure latching Faulted. Confirm no
  ordinary traffic while Faulted. No source modification required.
- Review documentation and usage example for actual API and explicit
  assumptions. No physical readiness or current/motion guarantee.
- Identify TMC-12 prerequisites: two BTT V1.3 devices, ESP32-P4 adapter
  implementing Uart contract (including echo classification and proven
  timing/idle/drain), distinct hardware addresses, ENN/STEP control,
  stable supply, VIO, common ground, decoupling and measurement setup.

Do not rerun exhaustive historical numerical/protocol campaigns unless
a specific integration anomaly justifies it. Host model results are not
physical measurements. Target library build is not firmware validation.
Report PASS/FAIL/BLOCKED, exact evidence, residual limitations and
recommendation. Do not modify or merge candidate during qualification.
