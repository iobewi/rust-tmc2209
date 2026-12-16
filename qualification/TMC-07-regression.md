# TMC-07 permanent regression consolidation

Base: qualified TMC-07 merge 1a8daa37e3a36286e45ef585bd376ac492e529b1.
Only test code under cfg(test) in src/bus.rs and this protocol may change.
Production source and all historical assertions must remain identical.
Run foundation commands and both CI jobs. Expect 38 tests (15 bus,
7 protocol, 9 transport, 7 registers). Verify five new regression tests
cover six corrected functional anomalies: SENDDELAY, empty W1C,
pin-dependent readback, reserved IFCNT before/after target, zero progress
versus uncertain TX error, final multi-node reset sweep.
Review the model against the qualified contract. Independently demonstrate
each test fails when the corresponding protection is removed in an isolated
temporary copy; do not modify candidate. Reuse TMC-07 independent oracle
for remaining fault schedules. No production modification or physical claim.
Record exact SHA, diff audit, commands, mutation results, PASS/FAIL/BLOCKED.
