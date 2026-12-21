# Qualification summary

The driver has been developed and reviewed through independent software qualification and targeted ESP32-S3 functional bench campaigns. The following summarizes the evidence supporting the initial 0.1.0 release preparation; it is not a safety certification or a guarantee for every MCU, electrical installation or mechanical load.

## Development and verification scope

| Stage | Verified scope |
|---|---|
| Generic core | UART protocol, CRC, register permissions, transaction handling, bounded timing and recovery, integer helpers, configuration and diagnostics |
| ESP32-S3 adapter | Fixed UART topology, logical identity and guarded communication; functional startup, overflow recovery and supervised motor-command exercises on the reference setup |
| Motion examples | STEP/DIR and VACTUAL test scenarios, ramps, reversal and sequential dual-node commands; observed response and stop behavior within the tested setup |
| Independent audit | Transport integrity, resource bounds, register/motor contracts, independent tests, package autonomy, toolchain reproducibility, licensing and public documentation |

The reference ESP32-S3 setup used two BTT TMC2209 V1.3 modules with independently inhibited power stages. The primary example uses 230400 baud. Functional communication, overflow recovery and authorized motion/stop observations do not constitute a complete wire-level timing or mechanical qualification.

## Final pre-publication audit

The maintainer accepted the independent complementary review of TMC-26-R1 (21/21 controls PASS, no failed or blocked controls under the revised documentary qualification scope). All 20 findings of the pre-publication audit were treated; residual instrumental limitations were retained. No release or registry upload was authorized by that review.

| Check | Result at the qualified revision |
|---|---|
| Host tests, debug and release | 181/181 each |
| Autonomous Cargo package tests, debug and release | 133/133 each |
| Format, strict Clippy, strict rustdoc, RISC-V build and consumer | PASS |
| Xtensa build and ELF selection matrix | 71 validated link outputs (CI) |
| Complementary independent regression mutations | 2/2 detected (CI) |
| Documentation snippet compilation and isolated package consumer | PASS |

These counts describe the qualified revision, not a claim about future builds or hardware. Independent complementary review replayed the generic/package checks; the Xtensa and mutation results were accepted from the CI on the same tree, not reproduced independently in that complementary campaign.

## Residual limitations

The D6 instrumental wire-level non-replay/timing observation remains BLOCKED; the maintainer accepted this documented reservation for the pre-publication audit. This does not imply physical non-replay proof. The full-transcript policy does not separate echo physically or detect all possible compensating corruption. The adapter's physical timing contract remains conditional on the actual installation. SpreadCycle noise was observed on the reference test motor; the tests did not establish a universal acoustic result. Open-loop motion does not prove mechanical positioning, detection of lost steps, physical StealthChop2 convergence or an emergency stop. See [operating limits](limitations.md).

## Historical evidence

The original 65 qualification files, reports, traces and associated documentation remain in Git history, at the immutable post-audit merge revision `9a0055b41091bf14ab0c5f47e4944cc35a6297bc`. The current checkout contains only this summary rather than duplicated laboratory reports.

[Historical qualification evidence (immutable Git revision)](https://github.com/iobewi/rust-tmc2209/tree/9a0055b41091bf14ab0c5f47e4944cc35a6297bc/qualification)

The source and scripts for repeating software tests and builds are retained; see [reproducible builds](reproducible-builds.md).
