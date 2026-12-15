# Architecture

## Scope and invariants

The crate models the TMC2209 IC, not a particular module or motion controller. STEP/DIR pulse generation, acceleration ramps, PID, GPIO ownership, emergency stop policy and board power sequencing are application responsibilities. The crate provides register-level configuration for STEP/DIR and the internal velocity generator.

Production code shall be no_std, allocation-free, integer-only, and forbid unsafe code. No unbounded waits, silent truncation, or panics on external input. Dependencies require explicit review. Host qualification may use independent floating-point oracles.

## Planned layers

| Module | Responsibility |
|---|---|
| address | Validated slave addresses 0 through 3 |
| crc / datagram | Pure CRC and wire encoding |
| decoder | Incremental response parser with bounded storage |
| registers | Typed fields, permissions, reserved bits and reset semantics |
| transport | Explicit deadline-aware UART contract |
| bus | Exclusive transport ownership and serialized transactions |
| driver | Per-address configuration, shadow state and diagnostics |
| current | Checked integer physical conversions |
| error | Explicit recoverable errors |

The public API remains provisional until each layer is qualified. Do not create empty modules merely to mirror this plan.

## Transport and transactions

The transport must enforce deadlines for transmission, flush and receive; a blocking read trait alone cannot guarantee a timeout. Support explicit echo-present and echo-absent policies. Consume only actual received bytes, validate echo when configured, and validate response sync, master address, register and CRC. Serialize requests; responses do not identify their slave. After a timeout, ensure stale responses cannot be accepted by a later transaction using a documented resynchronization policy based on the configured timing bounds. Report transport and protocol failures separately.

Verify writes by comparing IFCNT before and after the write with modulo-256 arithmetic. This confirms acceptance, not physical actuation. Read back readable configuration where needed. Define behavior for uncertain writes and avoid blind retries of side-effecting commands. Respect SENDDELAY and bus turnaround as specified in chapter 4.

## Register state

Use typed read/write permissions and distinguish write-one-to-clear, read-only, write-only and reserved fields. Keep independent shadow state for each slave. Unknown state must remain unknown until initialized; invalidate affected shadows after reset, uncertain write or transport recovery as appropriate. Do not assume a power-on value when OTP can alter it.

OTP programming must not be reachable through ordinary configuration APIs. Any future programming API requires explicit authorization semantics and dedicated qualification; ordinary tests never program OTP.

## Physical calculations

Accept explicit board parameters (sense resistor, clock and applicable reference mode). Specify units, bounds, rounding and saturation behavior; reject impossible requests or report actual quantized settings. Distinguish RMS and peak currents. Keep board-specific values out of the generic driver.

## Hardware integration

Qualification uses two BTT V1.3 modules on a shared UART with distinct hardware addresses and independently controlled STEP/DIR/ENN. Keep ENN high during configuration; application controls safe activation. UART loss does not guarantee stopping an actuator. Board wiring and supply limits must be validated on the bench before power-stage tests.
