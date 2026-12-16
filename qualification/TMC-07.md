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

## Differential acceptance addendum

- Reject NODECONF SENDDELAY codes 0 and 1 before any traffic for every
  multi-node topology; single-node codes remain allowed. Check codes 0..15.
- CHOPCONF readback uses a fresh guarded GCONF read in the same session:
  MRES is excluded only when mstep_reg_select=0. GCONF en_SpreadCycle
  is excluded from readback comparison because SPREAD may affect the
  observed mode. All other writable bits remain compared. Preserve full
  observed words; accepted means datagram acceptance, not proof of
  pin-dependent effective configuration. Test both selector modes and
  each individual mismatch bit. Review normative justification and
  adapter timing envelope independently.
- IFCNT rejects any nonzero reserved bit, including ordinary typed
  reads. No truncated observation or successful delta verification.
- Track possible TX effects: no target try_write invocation or only
  successful zero-count calls means not sent; adapter error or invalid
  count after invocation is uncertain, as are all later failures after
  positive progress. Test before arm, arm failure, exhausted budget,
  deadline, zero progress, partial progress and post-write failure.
  Preserve original errors; do not infer no effect from adapter error.
- Final guarded GSTAT sweep of every configured node before Ready.
  Inject reset of earlier node during later-node initialization.
  No claim of atomic snapshot; stable supplies remain required.
- Reject empty W1C command before any traffic. Recheck all historical
  scenarios, including 65,536 counter pairs in both transaction paths.
