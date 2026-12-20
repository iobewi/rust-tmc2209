# TMC-23 — Motor startup, register semantics and bus state

**Implementation report — Draft. Software evidence only; independent review and targeted hardware qualification pending. Do not merge on this report alone.**

## 1. Reference and scope

- PR #23, branch `fix/audit-motor-register-contracts`; rebased from the original planning branch `5f627a156c7a4a77e563c06c8b2b18032f96b33f` onto qualified main `ca2a32320e9e6b09f34c7510de1746a8d03af300` (TMC-22).
- Exact **published code candidate**: `98e4c4b68a33ece2e2a398afcb5ddc3a52fe658f`. Tested local commit `a3aa57f4713768c444698d39572cca3e15f73a89` and published code commit have identical Git tree `30b310f1e35dadb13ada9617c33e8e6cdb4b311d`, verified during connector publication (direct Git push lacked credentials). The report is committed separately.
- Normative reference: vendor TMC2209 datasheet rev. 1.09, 2023-02-16, 86 pages, owner-supplied PDF independently hashed as `1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893` (matches docs/references.md). Page numbers below are printed page numbers. No PDF redistribution.
- C08, C10, C11, C12, C13, C14 only. No changes to HAL, adapter, transport recovery, manifests, locks, baud profiles or other examples. No hardware operations.

## 2. Independent inspection and decisions

### C08 — Logical identity

Datasheet §4.1 (UART addressing), §5.1 pp. 24–25 (NODECONF, IOIN): VERSION 0x21 and MS1/MS2 address straps (MS1 is the low bit). The old initialization accepted a slave proving IFCNT changes and reset status without reading IOIN; the basic example checked identity only after configuration. A valid reply is not necessarily the intended IC. The first unconfirmed SENDDELAY bootstrap writes are retained because multi-node response delay and existing guarded earliest-response contract matter. Before any GSTAT clear or verified NODECONF write, require all expected IOIN replies, version and straps. On absence, invalid decode or mismatch, leave non-Ready with invalidated accepted/observed evidence; explicit recovery remains necessary.

A duplicate physical address can produce indistinguishable replies/counters, especially when both chips see identical requests. The protocol cannot prove one physical IC per address; stable topology and correct straps remain application requirements. No other chip-specific identity is inferred from VERSION. Two extra guarded reads for the two-node example preserve IFCNT write counts but increase the cumulative initialization budget requirement.

### C10 — StealthChop2

Datasheet §5.2 p. 28 (TPOWERDOWN >= 2), §5.5.2 pp. 35–36 (PWMCONF), §6.1 pp. 38–39 (AT1/AT2 flow), §6.3.1 p. 42 (lower current limit), §9 (current model), §14 p. 67 (internal velocity). AT1 needs energized driver at run current, stationary electrical sequencer, VS/VREF at operating levels, time for standstill detection, >128 chopper cycles and offset convergence (integer PWM_SCALE_AUTO = 0). Nominal duration <= 2^20 + 2*2^18 clocks, about 130 ms at internal 12 MHz; p. 35 and flowchart require a stationary opportunity >130 ms. An initial STEP can restore IRUN if standstill reduction is enabled; that is deliberately avoided in this UART example by setting IHOLD=IRUN, PDN_DISABLE=1, STEP low, VACTUAL=0.

Before: the example configured IRUN=8, IHOLD=3 and enabled immediately before first velocity write, so it did not provide the required stationary IRUN interval. Now: maintain the previous 300 mA requested run ceiling and choose equal hold current (code 8), check autoscale/autograd enabled, keep TPOWERDOWN=3 and no CoolStep, then after fresh BOOT authorization and inhibited preflight enable both, wait 200 ms (bounded 1 ms polling iterations), read sequential diagnostics for both, and require expected pin/identity, STST, stealth mode, CS_ACTUAL=IRUN, PWM_SCALE_AUTO=0 and absence of indicated faults before nonzero commands. Both nodes are checked before either runs; snapshots and writes are sequential, not an atomic two-node readiness/stop proof. No extra movement pulse, no increase in running current, no new generic policy. Inhibit before any cleanup. No logging while enabled.

The nominal current follows (8+1)/32 * 0.180/(0.110+0.020) = 0.3894 A peak (~0.2754 A RMS), not a measurement. §6.3.1: tBLANK * fPWM * VM/Rcoil must be below actual coil target current. For unchanged TBL=2 (32 clocks) and PWM_FREQ=1 (2/683 fCLK), at the historical 12 V supply the rule-of-thumb bound is 1.1245/Rcoil amperes; the nominal 0.3894 A peak exceeds that bound only for Rcoil > about 2.89 ohms, with additional regulation margin needed. Actual resistance, supply, current regulation and rotor immobilization have not been measured here; confirm them before hardware authorization. A released rotor may align when ENN is asserted. Neither dwell nor register indications establish successful physical tuning, measured phase current or rotor position. At 5 rpm AT2 is not claimed: requires significant back EMF and full run current, 1.5*PWM_OFS_AUTO*(IRUN+1)/32 < PWM_SCALE_SUM < 4*PWM_OFS_AUTO*(IRUN+1)/32 and PWM_SCALE_SUM < 255, typically constant medium velocity (60–300 rpm), about eight fullsteps per gradient increment. Existing diagnostics can expose PWM_AUTO and PWM_SCALE; no AT completion bit is asserted. The example remains one-shot: a new session requires explicit configuration and fresh BOOT authorization again, including after reset or released rotor. Detected TMC reset invalidates bus evidence and aborts active motion path; no retry or automatic reauthorization.

### C11 — Stop behavior

BOOT is sampled at the arm gate, before inhibited preflight calls, before each active UART call and each 1 ms dwell iteration. It is not continuously sampled during UART transactions, the timer wait or GPIO/loop instructions; short presses may be missed. Inhibited preflight calls can take their 5 s software budget; active calls have 200 ms deadlines and poll bounds, but no physical worst-case stop latency has been established. Both ENN commands go high before zero-velocity cleanup. On any active UART failure, including uncertain writes, do not replay, skip automatic cleanup on the uncertain bus and halt inhibited. Cleanup failure halts with both motors still inhibited. A reset/panic or GPIO failure may require independent physical cutoff. This firmware is not a certified emergency stop; VACTUAL=0 selects external STEP, not a physical brake. The testable application-local session sequencer is shared verbatim by basic and host tests.

### C12 — Conversions and units

Datasheet §1.3.1 p. 7, §5.2 p. 28, §5.3 p. 29, §5.5.1 p. 33, §14 p. 67. MRES 0..8 -> 256,128,64,32,16,8,4,2,1. A DEDGE event is one active edge, so 1 kHz complete STEP cycles are 1000 events/s for DEDGE=0 or 2000 events/s for DEDGE=1 (filter incompatible with DEDGE). TSTEP is normalized to 1/256 microsteps: count=fCLK*MRES_microsteps/(256*events/s), floor and saturate at 0xfffff for standstill/overflow. For 12 MHz, 1/16, 1000 or 2000 events/s: 750 or 375 clocks. 1/8 at 500 events/s also yields 750. VACTUAL code multiplies fCLK/2^24 in selected microsteps/s; nominal 60 rpm/200 fullsteps/16 -> code 4474; negative symmetric; ties away from zero, +/-8388607 accepted, requests beyond limit or nonzero rounding to zero rejected. No accidental STEP-mode selection.

TPWMTHRS nominal StealthChop criterion TSTEP >= TPWMTHRS; CoolStep/StallGuard window TCOOLTHRS >= TSTEP > TPWMTHRS, subject to physical constraints. Lower comparison stated as (Txxx*15/16)-1, yielding 749 for 800, corresponding to higher switching velocity (nominal 937.5 versus about 1001.34 events/s at 12 MHz, 1/16); integer hardware transition for arbitrary non-multiples of 16 not inferred. Helpers implement nominal threshold count-space floor, not hysteresis compensation; caller selects margin/rounding policy. No arithmetic defect established in existing converter. Clarified event unit docs in helper/config APIs and added reference vectors and explicit DEDGE profile checks.

### C13 — Register semantics

Datasheet §5.1 pp. 23–25: GCONF.SPREAD pin can invert mode. Preserve full readback and generic conservative bit-2 mask for ordinary writes; CHOPCONF MRES exclusion remains pin-select dependent. Prepared configuration requires stable low SPREAD and now additionally compares the observed mode bit, failing at Global stage with uncertainty on mismatch before further writes. Generic write still does not prove effective mode on arbitrary pins. GSTAT reset/drv_err are W1C; uv_cp is live; drv_err clears only when physical fault conditions clear. Existing separate command, no persistent command cache and reset-clear restriction correct. Document that IFCNT and post-GSTAT indicate acceptance/observation separately, including accepted W1C with persistent drv_err. FACTORY_CONF fields FCLKTRIM/OTTRIM are expert trims (factory OTP presets); clock changes invalidate nominal frequency conversions and may invalidate UART timing bounds, thermal code changes trip/warning thresholds. Legal bit encoding/readback is not proof of safe values. Keep typed expert access and require application to preserve factory settings unless explicitly justified. No automatic OTP manipulation.

### C14 — Communication states

Ready is successful guarded logical UART bootstrap, not mechanical readiness. On detected communication/reset failure, accepted/observed evidence invalidated across topology; requested intent is historical only. Recovery success returns Uninitialized, no replay, next full initialization creates a new epoch with no retroactive proof of a lost write. Faulted latches a failed recovery; no subsequent ordinary operations on that instance. New consuming Bus::into_transport returns transport ownership even after Faulted without traffic, cancellation, reset, quiescence proof or reauthorization. Caller must independently inhibit hardware, normalize adapter and electrical state before reconstructing bus; evidence/epoch across different bus instances is not interchangeable. TMC-21 uncertainty and TMC-22 adapter RX recovery untouched.

## 3. Software evidence matrix

PASS below denotes modeled or source/compile evidence only. No physical verdict.

| ID | Evidence and scope | Result |
|---|---|---|
| A01 | initialize_all_then_typed_transactions: version/straps, both identities before GSTAT clear, Ready | PASS model |
| A02 | tmc23_identity_rejects_bad_version_address_and_absence: 0x20 version | PASS model |
| A03 | same test: node 1 reply absent, non-Ready | PASS model |
| A04 | same test: wrong straps, reject before status clear | PASS model |
| B01 | stationary_before_run_and_inhibit_before_clear; actual application path plus configuration prerequisites, 200 ms | PASS software; physical AT1 pending |
| B02 | stationary_register_indications_are_necessary_not_physical_proof; no authorization/failed checks yield no movement | PASS software; physical AT1/AT2 not established |
| B03 | reset_after_write_is_uncertain, regression_final_reset_sweep, diagnostics_abort_without_publishing, stationary reset flag | PASS model |
| B04 | config_preflight_and_partial_failure, Global mismatch; basic checked() halts inhibited before session | PASS model/source |
| B05 | ArmGate historical tests and no_authorization_or_failed_stationary_check_means_no_motion | PASS model |
| C01 | stop_at_each_stationary_and_active_poll; inhibition before clear | PASS model |
| C02 | errors_inhibit_and_never_replay_or_continue_cleanup; public_api_lifecycle and TMC-21 uncertainty tests | PASS model |
| C03 | errors_inhibit_and_never_replay_or_continue_cleanup: clear 0/1 error, inhibition precedes and persists | PASS model |
| D01 | existing all_mres_codes and tmc23_reference_vectors, VACTUAL | PASS arithmetic |
| D02 | tmc23_double_edge_keeps_event_units_for_both_thresholds and tmc23_reference_vectors | PASS arithmetic |
| D03 | velocity/timing range and tie vectors, old exhaustive MRES/velocity tests | PASS arithmetic |
| D04 | tmc23_reference_vectors and stall_window_and_coolstep_current, nominal threshold and hysteresis example | PASS arithmetic; hardware boundary not measured |
| E01 | tmc23_accepted_w1c_can_leave_live_fault, ordinary_write_mismatch_and_w1c_policy | PASS model |
| E02 | regression_pin_dependent_readback and tmc23_config_rejects_mode_mismatch_with_spread_low | PASS model |
| E03 | tmc23_factory_trim_expert_encoded_fields: all 128 combinations, reserved bits and explicit contract | PASS arithmetic/source |
| F01 | recovery_and_fault_latch and TMC-21 recovery tests, new consuming return | PASS model |
| F02 | public_api_lifecycle and TMC-21 recovery, TMC-22 RX reset tests | PASS model |
| F03 | reset_after_write_is_uncertain, tmc21_surplus_write_uncertain and public_api_lifecycle | PASS model |

Red/green evidence: `TMC-23-baseline-reproducer.patch` applied to the pre-code rebased planning commit (published SHA `5faa5e73b74c8d992b5243262743a71b3dfd578d`, identical tree to locally tested `b931938`). Run in an isolated worktree at that commit (not the candidate):
`git apply --unidiff-zero /path/to/TMC-23-baseline-reproducer.patch`, then `cargo test --locked --lib pre_tmc23`. Observed both assertions FAILED (exit 101), incompatible identification and low-SPREAD readback mismatch. On candidate the corresponding named tests pass. No claim that a host mock is physical evidence.

## 4. Controls

Toolchains stable Rust 1.100.1, Espressif Rust 1.97.0.0 (rustc 1.97.0-nightly 8ea53bcd7), GNU ld esp-16.1.0 2.46. No new dependencies, no new unsafe, no dynamic allocation in core. The new session module is application-local; all Vec usage is tests only. No modifications to HAL/transport/adapter or production baud constants.

| Command at repository root | Result |
|---|---|
| git diff --check (final PR diff against main) | PASS after report replaces original planning file with its trailing blank EOF removed |
| cargo tree --locked | PASS |
| cargo fmt --all --check | PASS |
| cargo clippy --locked --all-targets -- -D warnings | PASS |
| cargo test --locked | PASS, 170 including doctest (base 159) |
| cargo test --release --locked | PASS, 170 including doctest |
| cargo check --release --locked --target riscv32imafc-unknown-none-elf | PASS |
| cargo build --release --locked --target riscv32imafc-unknown-none-elf | PASS |
| RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps | PASS |

| Command at examples/esp32-s3 | Result |
|---|---|
| cargo +stable fmt --all --check | PASS |
| cargo +esp clippy --release --locked --bins -- -D warnings | PASS |
| cargo +esp build --release --locked --bins | PASS |
| cargo +esp build --release --locked --bin basic | PASS |
| cargo +stable metadata --locked --format-version 1 | PASS |

Additional combinations: for each feature uart-bench, uart-57600, uart-115200, uart-230400, uart-460800, uart-production, uart-production-soak, uart-production-recovery, uart-production-motion, uart-qualification, run `cargo +esp clippy --release --locked --features <feature> --bins -- -D warnings` and `cargo +esp build --release --locked --features <feature> --bins`. All 20 commands exited 0. Default six bins plus dedicated qualification bins when their feature is enabled. Linker reports RWX LOAD segments (historical linker warnings); Cargo also reported duplicate package checkout paths for the existing Git dependencies during local builds. No Clippy diagnostic failed the mandatory gates. Both strict core-feature checks from the root (as in TMC-22) also passed: `cargo +esp clippy --release --locked --target xtensa-esp32s3-none-elf -Zbuild-std=core --features esp32s3 --lib -- -D warnings` and the same command with `--features uart-qualification`.

### Public contract changes

- BusError::IdentityMismatch { address, observed } (downstream exhaustive matches must handle it).
- Bus::initialize performs additional bounded read of IOIN per configured address, before GSTAT clear; account for this in budgets and mock devices.
- Bus::into_transport(self) -> Transport<U> consuming escape from faulted bus; explicit external normalization required.
- Bus::apply_config verifies GCONF mode bit under existing stable-SPREAD-low contract; may now fail with a freshly detected mismatch.
- Documentation only for expert FactoryConf, GSTAT acceptance, effective event rates and bus state. No conversion signature or velocity/STEP/DIR behavior change.
- Basic example's requested hold current now equals its run current only during its one supervised session; not a new default or generic rule.

## 5. Proposed separate targeted IDLab qualification (not executed)

Do not access IDLab or flash for this implementation. Submit a separate supervised request identifying exact firmware SHA/hash. On the existing two-motor bench with wheels clear and external cutoff independently checked, first record motor resistance, VM/VIO/VREF and current-setting envelope; verify the §6.3.1 lower-current condition with appropriate margin. If not established, do not authorize motor power; separately review possible profile adjustment. Capture initialization and before/after stationary diagnostic words (GSTAT, IOIN, DRV_STATUS including CS_ACTUAL/STST/stealth, TSTEP, MSCNT as electrical sequencer, PWM_SCALE_AUTO/SUM and PWM_OFS_AUTO/GRAD_AUTO), and firmware event brackets marking both ENN transitions, the 200 ms interval, checks and first nonzero write. Observe startup alignment and stationary interval without assuming electrical standstill equals rotor position. If the startup gate rejects, do not bypass it. If accepted, observe first motion at existing 5 rpm, regularity, STOP and inhibition/cleanup; repeat with a second separately authorized MCU session, then a targeted power/reset scenario only if independently approved. No higher speed AT2 exercise inferred from the 5 rpm one-shot; if needed propose separate supervised constant-velocity test using the datasheet conditions.

IMU and visual observation may support regularity and motion observations, not directly measure the rotor or phase current. No logic analyzer required by maintainer for eventual merge; limitations on physical wire and timing measurement remain recorded (historical D6 not measured). No replay of complete historical campaigns requested.

## 6. Status and closure

Implementation and software checks completed; C08 investigated, C10 software sequencing corrected, C11/C12/C13/C14 treated. All previous host test cases retained. A fresh independent qualification/review, physical AT1/first-movement evidence and maintainer authorization remain pending; do not mark ready-for-review or merge. TMC-24 not started. No hardware test, flash, IDLab access or motion performed.
