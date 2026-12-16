# TMC-06 — Typed register representation

Normative source: TMC2209 Rev. 1.09, chapter 5, pages 22–37.
SHA-256: 1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893.

Audit every documented register address, access, field position, width,
signed encoding, reserved bits and reset classification against the PDF.
The register types distinguish observed raw words from validated writes.
Read-only and OTP programming types expose no ordinary write encoder.
GSTAT clear commands are separate; UV_CP is live, not a clear command.
Test mode is forbidden in ordinary GCONF writes. Cross-register electrical
configuration rules belong to TMC-09, not this representation.
OTP-dependent defaults are classified as such; no invented factory value.
Audit OTP bit aliases and mode-dependent meanings; distinguish live
observations from reset constants. Resolve conflicting nominal reset
examples against the OTP tables, explicitly reporting ambiguities.

Acceptance: exhaustive address domain; all field boundary and out-of-range
values, signed endpoints and two's-complement patterns; every reserved bit
and access path; raw observation preservation; no silent truncation,
no OTP encoder, no ordinary write for read-only registers; verify W1C
independently. Audit reset metadata and all named fields, including OTP
mode-dependent fields. Zero divergences from normative evidence.
Run foundation commands and all tests, including registers. No transport
changes or Ready state. Record exact SHA, oracle, inputs, counts,
expected/observed results, PASS/FAIL/BLOCKED. No changes or merge during
independent qualification.
