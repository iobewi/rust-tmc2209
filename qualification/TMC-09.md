# TMC-09 — Motor configuration

Reference TMC2209 Rev. 1.09 SHA-256
1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893.
Chapters 5, 6, 9, 11–14, 16 and architecture.md.

Prepare a complete explicit external-sense current-feedback profile:
no UART, no default motor tuning, no internal RREF, no feed-forward
StealthChop. Validate RMS current ordering, both VSENSE and reference
modes, MRES, interpolation, direction, both motion modes, DEDGE/filter,
TOFF, short protections, PWM autoscale and automatic tuning delay,
StallGuard/CoolStep mode, nonempty threshold window and minimum IRUN
10 or 20 according to SEIMIN. All register words validated via TMC-06.
Threshold frequency means microstep events/s, including double-edge
mode; floor-count quantization and hysteresis limitations from TMC-08.
No positive velocity during configuration. Internal motion uses separate
explicit VACTUAL write after application; zero is STEP mode, not a stop
guarantee. ENN high, STEP inhibited, stable low SPREAD and stable supply,
clock and VREF are application prerequisites. IOIN pre/post checks
sample ENN and SPREAD but do not prove continuous inhibition.

Independent oracle: compare exact words and quantization for both
chopper and motion modes, nine resolutions, both sense/reference modes,
valid/invalid combinations and every threshold boundary. Test opaque
PreparedConfig construction externally. Include all historical helpers.

Apply in one exclusive session and cumulative budget: preflight IOIN
bracketed by GSTAT, VACTUAL=0, CHOPCONF TOFF=0, COOLCONF=0,
TCOOLTHRS=0, GCONF, IHOLD_IRUN, TPOWERDOWN, PWMCONF, TPWMTHRS,
SGTHRS, TCOOLTHRS, COOLCONF, final CHOPCONF, final guarded IOIN.
Verify 13 writes, every IFCNT and GSTAT, relevant readback and guard.
No retry, rollback or GPIO operation. Reject non-Ready/unknown node;
pin rejection before writes preserves Ready; after writes invalidates
evidence. Inject faults at every primitive and stage, including reset,
partial TX, late reply, budget exhaustion and final pin check.
Verify confirmed prefix, failing stage, uncertain write cause and
no subsequent traffic. Prefix is historical, not valid shadow evidence.
All post-transport errors follow TMC-07 recovery and invalidation.
Check another node remains untouched on success, invalidation on failure.

Prove cumulative polls and deadline across entire operation, not per
register. Confirm production no_std, no heap, no unsafe, no floats,
no dependencies; no activation, no ramp or safety policy. Retain all
46 historical runtime tests and one compile-fail doctest. No candidate
changes during independent qualification. PASS/FAIL/BLOCKED.

Expected 53 runtime tests (46 historical, 4 configuration integration,
3 bus application unit tests) plus one historical compile-fail doctest.

## Corrective differential qualification

Original qualification evidence remains applicable to unchanged code.
Check the foundation commands, both CI runs and all 56 runtime tests
(46 historical, 10 new) plus one compile-fail doctest. Stop on failure.

- StealthChop requires TPOWERDOWN >= 2 for PWM_OFS_AUTO (AT#1),
  independently of PWM_AUTOGRAD and hold/run equality. This profile
  deliberately imposes the same minimum even when IHOLD equals IRUN.
  Exercise codes 0, 1, 2, both autograd settings, equal and unequal
  currents, and a SpreadCycle control.
- StealthChop with IHOLD code zero and FREEWHEEL nonzero is rejected
  (all three nonzero settings). Other hold codes and SpreadCycle are
  unaffected. Check the code rather than the requested microamp value.
- A logical sequence exhaustion after any confirmed write invalidates
  all accepted and observed shadows and enters Recovering. Preserve
  the stage, confirmed prefix and EpochExhausted error. Check no
  further traffic and no rollback. Use a private test harness.
- Check exact rustfmt, including import ordering. Verify the diff is
  confined to these corrections and permanent regression tests.
- Representative application success, preflight failure, lost write
  and cumulative budget exhaustion suffice; no exhaustive historical
  oracle replay required. Existing permanent tests must all pass.
