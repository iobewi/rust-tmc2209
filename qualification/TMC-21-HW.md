# Proposed separate authorization — TMC-21-HW

**DRAFT / NOT AUTHORIZED / NOT EXECUTED.** D6 remains BLOCKED. The maintainer must explicitly authorize this mandate before any flash, IDLab access, electrical injection or bench operation. This is not a request to merge PR #21.

## Objective and reference

Requalify the changed UART adapter behavior, not motor motion: nominal classified RX completion without destructive purge, and recovery after prospective re-anchoring. Use the reviewed TMC-21 candidate (record exact SHA, firmware hashes, toolchain, hardware revision, pin mapping, topology and timings at authorization). Use the existing ESP32-S3 bench, production transcript at 230400 baud and supported historical classified profiles as controls. No unsupported physical Echo::Absent implementation is assumed on the single-wire echoing ESP adapter; its generic contract is tested in software.

## Preconditions

ENN high / drivers inhibited, STEP held inactive, isolated bench, exclusive UART ownership, safe injection arrangement agreed by maintainer, existing validated wiring/clock settings and calibrated analyzer with timestamp uncertainty quantified. Record existing L/G, bit-time, TxDone, GPIO and scheduler margins; do not extend them to hide failures. No motor motion. If an injection cannot be safely performed or bounded, mark that scenario BLOCKED instead of improvising.

## Tests

1. Capture nominal clean reads and permitted inhibited writes in each supported mode. Verify exact echo/response, idle interval, RX delivery boundary, correct CRC and confirmation behavior. Compare against original profile.
2. Inject one and multiple unexpected bytes with valid nominal prefix, before and near the final RX delivery snapshot; include late RX delivery, framing/overrun and truncation where feasible. Every observed extra must reject; a potentially executed write must remain uncertain. Traffic after the final snapshot is not retrospectively detectable; characterize stale data detection on the next arm and explicitly document unsupported attribution.
3. Exercise cancellation before transaction expiry, after expiry, with no TX, with accepted/partially transmitted TX where safely controllable, and with TX completion still pending. Record TxDone, last physical bit, conservative TX end, GPIO monitor arming, continuous idle and final RX delivery. No new TX before bootstrap; no recovery while TX completion is unproven.
4. Force a bounded recovery budget expiry and record Faulted behavior; on success, demonstrate Uninitialized then full bootstrap and a clean inhibited read. Count the target frames and verify that no uncertain write was replayed or retroactively accepted.
5. Exercise the existing independently justified timing envelope (clock, delivery, GPIO latch and scheduling margins) with representative repetitions. Record failures, unsupported conditions and capture uncertainty separately; finite measurements do not prove an unspecified universal maximum for reply gaps or delivery latency.

## Deliverables and decision

Raw logic-analyzer and UART captures, independent decoder/oracle, timestamp bounds, observed error/state sequence, firmware SHA, commands, scenario verdicts PASS/FAIL/BLOCKED, and a differential conclusion against the existing qualified envelope. No acceptance on source API availability alone. D6 stays BLOCKED unless its entire independently defined physical qualification is separately satisfied and reviewed. No fusion or motion authorization is implied by this mandate.
