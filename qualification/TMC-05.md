# TMC-05 — Serialized initialization-only UART bus

Reference: exact TMC2209 Rev. 1.09, SHA-256
1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893,
chapter 4 and NODECONF chapter 5. Base: qualified TMC-00–04.
No physical claim, Ready state or public ordinary traffic.

## Acceptance

Run foundation commands and all tests. Independently script a Uart
adapter with event logs, wire time, delayed upstream buffers and faults.
Use a temporary source copy for private test probes without changing
candidate production code or acceptance criteria. Verify copy equivalence
except test harness additions.

- Topology: all 15 nonempty subsets of addresses 0..3, permutations,
  empty, duplicate and oversized lists. Exactly one bootstrap write
  per configured node in ascending order, NODECONF 0x03, value 0x200,
  CRC independently computed. No IFCNT or claim of acceptance.
- Every transmission: arm RX before first write, physical completion,
  verify classified echo (including proven End), parse any expected
  reply before drain; no next transmission before full guard. Simulate
  earliest response at eight bit times despite missed bootstrap.
- Timing oracle u128: wire=end+204B+G+M; delivery=wire+L;
  final idle interval [wire,wire+76B]; drain through
  end+280B+G+M+L. Verify exact boundaries, all overflow paths,
  nonzero G with seven pauses, L once, and no TX before proof.
- Private probes: all four addresses, same and different registers,
  same-node successive probes, wrong sync/master/register/CRC,
  truncated/missing reply, noise followed by valid frame (reject),
  echo mismatch/truncation/unavailable, partial and zero I/O.
  No false success or automatic retry.
- Late A response after timeout, B requesting same register: block
  probe/bootstrap while Recovering; cancel, full worst-case guard,
  verified idle and delayed buffer drain; explicit complete bootstrap
  before B probe. No A response attributed to B under adapter bounds.
- Fault injection at each stage: abort remaining writes, enter
  Recovering; cancellation/idle/drain failure, overflow or exhausted
  recovery limits latch Faulted. No traffic from Faulted. Successful
  recovery returns Uninitialized, not Initializing or Ready.
- One exclusive deadline and conservative cumulative poll reservations
  per bootstrap/recovery/probe. Sum of reserved polls <= total_polls;
  no reset after partial progress; zero budgets, stalled clock,
  expiry at every stage, overflow and insufficient remaining budget.
  Adapter clock must be monotonic across stages (TMC-04 contract).
- Audit public API: only bootstrap and recovery can cause traffic;
  no Ready, raw public read/write, OTP or IFCNT. No unsafe, heap,
  external dependencies, floating point or unbounded loops.
  Application must hold ENN high and establish initial quiescence
  and supported adapter timing independently before construction.
- Re-run all TMC-00–04 regression tests. All mandatory checks pass;
  zero false success in specified scenarios. Physical evidence and
  typed initialization remain TMC-12 and TMC-07 respectively.

Report exact SHA, PDF hash, tools, commands, oracle, call logs,
scenario counts, expected/observed results and PASS/FAIL/BLOCKED.
Do not modify candidate or merge during qualification.
