# TMC-08 — Pure physical helpers

Normative source: TMC2209 Rev. 1.09, SHA-256
1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893.
Chapters 5, 9, 14 and electrical characteristics.

Scope: external sense resistors only (internal RDSon/RREF model explicitly
unsupported), explicit clock, reference and microstep resolution. No board
default, actual-current guarantee, UART access or motor activation.
Analog model accepts only 0..2.5 V; above-range inputs are rejected rather
than implicitly saturated. CS=0 is not an off command.

Independent oracle: exact rational arithmetic or high precision, not
candidate constants. Verify nominal peak and RMS equations including
20 milliohm, both VSENSE values, reference scaling, all 32 CS codes,
zero and extreme inputs. Prove sqrt(2) enclosure; RMS bounds cover
numerical approximation only, not hardware tolerances. Verify highest
code not exceeding limit, explicit below/above range behavior; test exact
and fractional boundary values. Check fixed-width intermediate bounds.

Exhaust MRES codes and inverse inputs. Validate signed VACTUAL against
chapter 14 using selected microstep resolution and explicit fullsteps/rev.
Nearest ties away from zero, reject nonzero requests rounded to zero,
reject out-of-range magnitude, zero means external STEP operation.
Check extreme signed inputs and exact rational realized speed.

Verify TPOWERDOWN and IHOLDDELAY 2^18 clocks, ceiling rounding for
minimum delay, hold reduction duration and invalid current order.
Automatic tuning code >=2 is a later configuration rule.
TSTEP is normalized to 256 microsteps, floor count, explicit saturated
standstill/overflow. Threshold nonzero codes only, no implicit disabling
or saturation; reverse nominal frequency before hardware hysteresis.
Check all boundaries including zero clock and maximum integer inputs.
Document limitations: actual hysteresis/threshold behavior, oscillator
tolerance, current accuracy and effective pin selection require hardware
qualification. No unsupported physical guarantees.

Run foundation commands and all 43 tests (38 historical, 5 helpers).
Audit no_std, no heap, no unsafe, no floats, no dependencies; all historical
production modules unchanged. Record independent oracle, counts, expected
and observed results, PASS/FAIL/BLOCKED. No changes or merge.

## Differential qualification addendum

- VelocitySetting is opaque; only checked constructors establish the code
  and speed together. Compile-fail attempts to construct or mutate fields,
  inject current ratios or re-inject RPM ratios. Prove multiplication
  bounds for every reachable setting, including extreme clocks, step
  counts and resolutions. Reproduce old failures in a separate baseline
  copy; no candidate changes. Check getters and all previous velocity
  oracles in debug/release.
- AboveMaximum: peak limit compares against exact full scale (integer
  floor); RMS limit uses the conservative lower enclosure floor.
  Verify independently that this floor equals the exact RMS floor over
  the supported finite input domain, or identify and quantify exceptions.
  Selection still uses upper enclosure. Test adjacent integer limits,
  exact full scale, fractional full scale and zero reference.
- VSENSE field mapping: 0 = 325 mV, 1 = 180 mV, all other u8 inputs
  rejected. Verify against CHOPCONF and electrical characteristics.
- Review low VREF warning, external-only sensing, structural Ratio
  equality and threshold rounding documentation. Do not change their
  functional semantics in this correction.
- Expect 46 runtime tests (38 historical, 8 helpers) and one compile-fail
  doctest. Re-run all historical oracles with getter-only API adaptation.
