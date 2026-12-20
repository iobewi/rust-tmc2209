# TMC-23-R1 — Review follow-up

## Reference and scope

- Base qualified: `ca2a32320e9e6b09f34c7510de1746a8d03af300`.
- Reviewed PR #23 head: `f12fa2b65afd71ef9dba0f00cd04a3af8705ca04`.
- R1 test/documentation candidate: `f143d06eba93547e479d9871c35069749eac1516`. Local tested commit `e1cad453f0f174414504ed9c170d34539aeffb04`; identical Git tree `572c3b0536f074710ccd975f6fb9060bab9f8775`.
- Independent review supplied by maintainer: six functional PASS verdicts, global BLOCKED because independent compilation toolchains were unavailable. Two minor observations only; no established functional defect.
- Normative reference: TMC2209 datasheet rev. 1.09; same owner-supplied reference as TMC-23.

No production logic, register contracts, UART adapter, motion sequence, dependencies, lockfiles, or thresholds changed. In src/bus.rs the changes are confined to the cfg(test) model and cases. In src/helpers/timing.rs only rustdoc changed.

## C08: missing node in Transcript mode

The previous model represented an absent slave by exhausting RX, but the transcript callback unconditionally appended an eight-byte reply for every read. Correct the test fixture so an absent slave contributes no reply, while preserving the exact request echo.

New case `tmc23_transcript_missing_node_blocks_initialization` covers either configured address missing (0 and 1), including a successful first identity read followed by a missing second identity. Actual 4-byte echo vs expected 12-byte transcript yields TranscriptLength, transitions to Recovering, invalidates the accepted/observed shadows (including the earlier node), rejects further typed operations and initialize while recovering, returns to Uninitialized after explicit recovery, and produces no additional frame beyond the bootstrap writes and identity reads. No production change needed.

## C12: maximum TCOOLTHRS and saturated TSTEP

Datasheet pp. 28–29: TSTEP 0xFFFFF signifies overflow or standstill. The nominal comparison TCOOLTHRS >= TSTEP > TPWMTHRS can hold at saturation if the programmed TCOOLTHRS is also maximal and TPWMTHRS is lower. The arithmetic comparison alone cannot establish that CoolStep/StallGuard operates reliably, nor that the motor has a measured finite velocity. Hardware hysteresis and physical operating conditions still apply. Document the distinction without rejecting a previously valid encoding or inventing a hardware behavior at the boundary.

New independent boundary vectors in `tmc23_maximum_threshold_and_saturated_step_time`: synthetic clock 1,048,575 Hz at 256 microsteps, deliberately not a physical motor clock profile.

| Input (milli-events/s) | Independent nominal count | Threshold | TSTEP helper |
|---:|---:|---|---|
| 0 | Undefined finite count | Disabled | Saturated |
| 999 | 1,049,624 | AboveMaximum | Saturated |
| 1000 | 1,048,575 | 0xFFFFF | Saturated |
| 1001 | 1,047,527 | 1,047,527 | Count(1,047,527) |

The case checks the raw TCOOLTHRS limit, rejects reserved high bits, checks the nominal raw inequality and the saturated diagnostic classification, and checks reverse conversion. Reference arithmetic: floor(1,048,575 * 1000 / rate). No change to numerical helpers.

## Controls

Stable 1.100.1, Espressif Rust 1.97.0.0 (8ea53bcd7), the installed esp-16.1.0 GNU linker. All 36 control commands exited 0 on the candidate tree; debug and release each passed 172 tests including the doctest (170 in reviewed candidate, 159 in qualified base). No test removed. The following is the complete status matrix; command syntax and feature matrix are those in TMC-23.md.

| Check | Exit |
|---|---:|
| diff | 0 |
| tree | 0 |
| fmt | 0 |
| clippy | 0 |
| debug | 0 |
| release | 0 |
| riscv-check | 0 |
| riscv-build | 0 |
| doc | 0 |
| esp32s3-core-clippy | 0 |
| uart-qualification-core-clippy | 0 |
| esp-fmt | 0 |
| esp-clippy | 0 |
| esp-build | 0 |
| esp-basic | 0 |
| esp-metadata | 0 |
| uart-bench-clippy | 0 |
| uart-bench-build | 0 |
| uart-57600-clippy | 0 |
| uart-57600-build | 0 |
| uart-115200-clippy | 0 |
| uart-115200-build | 0 |
| uart-230400-clippy | 0 |
| uart-230400-build | 0 |
| uart-460800-clippy | 0 |
| uart-460800-build | 0 |
| uart-production-clippy | 0 |
| uart-production-build | 0 |
| uart-production-soak-clippy | 0 |
| uart-production-soak-build | 0 |
| uart-production-recovery-clippy | 0 |
| uart-production-recovery-build | 0 |
| uart-production-motion-clippy | 0 |
| uart-production-motion-build | 0 |
| uart-qualification-clippy | 0 |
| uart-qualification-build | 0 |

Linker RWX LOAD segment warnings remain present; no strict Clippy failure. A final default basic build also passed. Local ELF SHA-256 (not a flash image or evidence of any flash): `9f844b117f59527c9e13c6f8fb3410d261945643184afa1f72d29a3c2b28eaad`. A separately recreated firmware must have its actual image hash recorded.

## Next independent review and targeted hardware mandate

This is follow-up implementation evidence, not a new independent verdict. Ask the independent reviewer to check the R1 diff and the two new cases, and reconcile the earlier toolchain BLOCKED result with the actual rerun evidence. Do not silently relabel that verdict.

For a separate supervised physical campaign (not executed here), use the existing unmodified basic application on the identified R1 source and an explicitly identified firmware image. No full historical campaign replay, no analyzer requirement. Before authorizing motor power, establish the actual bench motor type, cold winding resistance, VM/VIO/VREF and the valid current envelope; compare with the datasheet §6.3.1 condition described in TMC-23.md. At the historical 12 V with TBL=2 and PWM_FREQ=1, the nominal bound is 1.1245/Rcoil A and the 0.3894 A nominal peak requires Rcoil > approximately 2.89 ohms with further practical regulation margin. If the condition is not established, do not bypass the startup gate or change the profile silently.

| Stage | Targeted evidence |
|---|---|
| H01 | Inhibited boot with no BOOT authorization: no commanded motion. |
| H02 | Fresh BOOT authorization, stationary opportunity, observe alignment and first motion. Preserve console and visible/IMU observations. |
| H03 | Confirm that available post-session AT1 diagnostic codes are captured for both nodes; record whether the startup gate permits the first movement. |
| H04 | Observe first 5 rpm run and regularity with wheels free; distinguish electrical diagnostic codes from rotor motion. |
| H05 | Observe normal stop, then a separately authorized session exercising BOOT stop with independent cutoff available. |
| H06 | Second separately authorized session and repeat of stationarity opportunity; if reset scenario is desired, qualify it separately under inhibited conditions. |

Current basic logs only the four PWM diagnostics after inhibition, not a timestamped full raw diagnostic trace. Do not invent unavailable measurements; the full raw snapshots or detailed event timing would require an explicitly reviewed qualification-only instrumentation change. No physical AT1/AT2, current waveform, rotor position or certified stop-latency claim from the available log alone. If a gate rejects, do not bypass it. Classify physical properties according to actual available evidence. The absence of a logic analyzer is not a merge condition per maintainer.

PR stays Draft. No hardware run, no flash, no IDLab access, no merge, no TMC-24.
