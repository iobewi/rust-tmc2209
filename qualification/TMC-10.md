# TMC-10 — Diagnostics

Reference: TMC2209 Rev. 1.09, SHA-256
1d9e8eed9ad2edc17b112c1d54e3c468c34102a629bc3dbf729828919a7b0893.
Chapter 5 register descriptions and chapters 11–16, as applicable.

Pure decode: GSTAT, DRV_STATUS, IOIN, SG_RESULT, TSTEP, MSCNT,
MSCURACT, PWM_SCALE and PWM_AUTO. Preserve raw words. Independent
bit-position oracle and representative signed boundary values.
Distinguish shutdown/short indications, warnings, open-load indications
and operating states. No computed temperature, physical current, torque,
rotor position or safety verdict. SG_RESULT valid encoding is not evidence
of valid StallGuard operating conditions. TSTEP maximum is saturation
or standstill, not mechanical standstill.

Acquire ten read requests under one exclusive session and cumulative
budget: GSTAT, DRV_STATUS, IOIN, SG_RESULT, TSTEP, MSCNT, MSCURACT,
PWM_SCALE, PWM_AUTO, GSTAT. Successful result is sequential, not atomic.
Check reset before/after, reject non-Ready and unknown addresses, preserve
address/epoch/sequence, publish observations only after final reset check.
No write, retry, clear or GPIO operation. All errors after acquisition
starts use existing TMC-07 invalidation/recovery. Reset is an error,
not a successful snapshot; pure GSTAT decoding can represent its flag.

Check representative success, invalid state, reset at either boundary,
missing/corrupt reply, exhausted cumulative budget and isolation of
other nodes. Verify existing explicit GSTAT clear policy remains intact:
no reset clear outside initialization, no empty clear, no automatic
acknowledgement; drv_err clear is a command, not proof of fault removal.
No exhaustive replay of historical oracle campaigns required.
Run foundation commands and all permanent tests; both CI runs green.
Record exact SHA, independent expected results and PASS/FAIL/BLOCKED.
Do not modify or merge candidate during qualification.

Expected 64 runtime tests (56 historical, 5 diagnostic decode and 3
acquisition tests) and one historical compile-fail doctest.
