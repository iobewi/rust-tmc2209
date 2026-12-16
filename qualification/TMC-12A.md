# TMC-12A — ESP adapter feasibility

Base: 1eb0a53302b450c3fbfd5cf2f82917785d2ac83e (TMC-11 PASS).
Review docs/esp-integration.md and the actual transport::Uart contract.

Independently inspect a pinned ESP-HAL source release for ESP32-S3.
For each of the nine Uart operations document concrete API, ownership,
bounded execution, errors, timing assumptions and unresolved issues.
Check TX physical completion, RX epoch, echo boundary including truncated
echo and earliest 8-bit response start, cancellation, complete drain
and continuous idle proof. Identify any required additional peripheral.
Check feasibility of using no unsafe in this crate. Do not weaken the
qualified transport contract or substitute a sampled high for idle proof.
Identify supported timing envelope and unresolved G/L bounds.

Deliver a source-linked design and PASS/FAIL/BLOCKED feasibility verdict
for each operation; distinguish documentary evidence from required bench
proof. A missing guarantee is BLOCKED, not PASS. No physical or software
adapter qualification is claimed by this document.

No production code or dependency changes in this planning candidate.
Do not merge or modify it during independent review.
