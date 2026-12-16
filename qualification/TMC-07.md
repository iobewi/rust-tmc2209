# TMC-07 — Verified register transactions

Reference: TMC2209 Rev. 1.09 (SHA-256
1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893),
chapters 4 and 5, docs/architecture.md. TMC-00–06 regression controls.

Use independent scripted UART model and CRC oracle; log every frame,
physical end, guard, echo and drain. Freeze acceptance before qualification.

- Initialize all 15 topologies: unconfirmed NODECONF to every node first,
  initial GSTAT recorded, clear reset alone exactly once if set, check
  GSTAT again, read OTP_READ, baseline IFCNT, exactly one NODECONF,
  post IFCNT delta modulo 256 = 1, final GSTAT clear and final guard.
  Ready only after all nodes pass. Missed bootstrap allowed only after
  subsequent verification succeeds. Inject failure/reset at each stage.
- For ordinary writes: validate sealed type and value before traffic;
  check GSTAT, read IFCNT, send exactly once, read IFCNT, read back
  readable configurations using write mask, final GSTAT. All guards
  unchanged. Exhaust 256 counter baselines and deltas, including wrap,
  lost confirmation and unexpected increments. After potential write,
  failures explicitly uncertain; never automatically replay.
- Ordinary reads: typed readable registers only, bracket with reset
  checks (GSTAT itself checked directly). No public raw exchange.
  External compile-fail tests for unsealed types, RO writes, WO reads,
  OTP programming, ordinary GSTAT write. Explicit W1C driver-error
  command uses verified sequence, reset clear forbidden outside init.
  No W1C persistent cache. Do not equate ACK with physical effect.
- Shadows: requested intent separate from accepted/observed samples;
  epoch and sequence stamp logical freshness; fixed topology, no
  predicted reset treated as observed; reset/transport/attribution
  failure invalidates all accepted/observed evidence conservatively.
  Recovery does not restore evidence; full initialize required.
  Write invalidates prior node observations. Readback mismatch must
  not publish acceptance. OTP observation is read from device.
- Every stage uses same cumulative budget and absolute deadline;
  no ordinary traffic outside Ready, no retry after failure, Faulted
  latch unchanged. Recheck TMC-05 late reply/guard scenarios.
- Check every register permission, mask and write constructor against
  qualified TMC-06. Conservative full writable-bit readback comparison
  may reject hardware-dependent readback; document supported envelope.
  Adapter must establish timing across permitted register changes.
- No unsafe, heap, floating point, dependencies, motor activation or
  physical claim. Run foundation commands and all suites.
  Report exact SHA, PDF hash, tools, scenarios and PASS/FAIL/BLOCKED.
  No candidate changes or merge during qualification.
