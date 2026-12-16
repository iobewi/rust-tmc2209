# TMC-04 — Bounded UART transport

## Scope and reference

TMC2209 datasheet Rev. 1.09, chapter 4 (pages 18–21), exact SHA-256
1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893.
Architecture: docs/architecture.md. TMC-00–03 are regression controls.
No hardware adapter, bus state machine, SENDDELAY initialization or
verified writes are qualified here.

## Contract and limits

Time uses one monotonic u64 tick epoch; deadlines are exclusive. Each
primitive uses an absolute deadline and a finite caller-supplied poll
budget, shared over all partial progress within that primitive.
Adapter calls and clock reads must independently be bounded; software
cannot preempt a defective synchronous adapter. Clock regression within
an operation is rejected. Across calls the adapter must preserve the epoch.
Error outcomes may have partial physical effects; no automatic retry.
Echo absent performs no I/O. Empty read/write performs no data I/O.
Physical completion, cancellation, continuous idle and upstream drain
are adapter proofs, not deductions from FIFO state. TMC-12 validates them.

## Acceptance (freeze before independent execution)

Run all foundation commands and both integration test suites. Use an
independent scripted adapter with event log, controlled clock and
fault schedule; compare exact counts, bytes, return errors and call order.

- Timing: compare 204B+G+M and 280B+G+M+L with a u128 oracle;
  B=0 rejected; cover each multiplication/addition overflow and exact
  u64 boundary. G=0 only when independently justified; no inferred G.
- For every operation: expired deadline, zero budget, permanently
  Pending/zero progress, completion just before/at/after deadline,
  clock regression during operation, adapter error. Require no new
  operation call after expiry; at most budget calls; no implicit retry.
  Empty operations and Echo::Absent follow their documented no-I/O
  semantics. Check clock-stall termination with finite budget.
- Write/read: lengths 0..8, all compositions of partial positive counts,
  interspersed zeros, invalid counts larger than remaining slice,
  errors after partial transfer, exact byte order, no extra data I/O.
- Echo: absent consumes zero bytes, present consumes exactly expected
  length with matching bytes; mismatch at each position, truncated
  echo, zero progress, invalid count and fault. Reply bytes remain unread.
- Arm RX: call before request in harness; verify deadline and error.
  No claim of actual earliest-start capture on hardware.
- TX/cancel: Pending then Complete with timestamp <= observed time;
  future completion timestamp rejected. Verify error and budget paths.
  Independently distinguish accepted write from physical completion.
- Drain/idle: require requested absolute boundary and pass interval
  unchanged; early completion rejected, invalid interval rejected,
  pending/error/timeout and finite budget. Simulate delayed upstream
  bytes and non-idle intervals in adapter; cannot establish physical
  evidence from a high sample or temporarily empty FIFO.
- Audit no_std, no unsafe, no heap, integer-only, no dependencies,
  bounded control flow under the adapter contract. No claim of
  wall-clock bound without independently bounded adapter calls.

All specified checks must pass, no false success in the scripted
scenarios, no regression. Record exact candidate, PDF hash, tools,
commands, expected/observed results, counts and PASS/FAIL/BLOCKED.
Do not alter candidate/tests/protocol or merge during qualification.

## Differential qualification addendum — echo boundary and drainage

The original acceptance criteria remain applicable. The echo API now
uses classified events rather than raw read counts; invalid raw counts
remain covered by read/write checks. For echo-present, the adapter must
independently classify bytes and prove End, or report Unavailable.
Require exact echo and End within the same deadline and poll budget.
Test missing first/middle/last bytes, all truncation lengths, extra bytes,
wrong bytes, Pending after the expected bytes, unavailable boundary,
adapter errors and deadline/budget expiry before End. For the reported
regression, expected echo B5 02 41 05, actual echo B5 02 41, followed by
05 FF 41 00 00 00 00 D7: require EchoTruncated and zero response bytes
consumed. Repeat with delayed upstream echo and response already queued.
No ordinary RX calls during echo validation. Echo absent makes no calls.
The adapter must not infer origin from equality or FIFO arrival time.
Physical classification remains a TMC-12 prerequisite.

Drain through is the absolute wire boundary plus L, computed once by
the caller. For wire boundary 100 and L=20 require through=120, reject
completion before 120, and wait for every relevant upstream byte.
No additional L inside the adapter. Recheck A, E, H and all previous
passing controls, including cargo fmt and strict CI.
