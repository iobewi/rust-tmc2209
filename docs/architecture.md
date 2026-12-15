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

## Transport and transactions (datasheet chapter 4)

The bus exclusively owns the transport; no second master or out-of-band writer is supported. Use fixed baud, 8N1, distinct hardware addresses and bounded monotonic deadlines. Baud, clock tolerance, maximum wire bit time B, TX completion uncertainty, RX delivery latency L and clock/scheduling margins M must be established by the adapter. B includes device baud tolerance. All time arithmetic rounds conservatively and is checked. An adapter unable to establish these bounds is unsupported, not silently treated as reliable.

The adapter must bound writes, physical TX completion (last stop bit, not FIFO empty), cancellation, RX delivery and buffer draining, and report framing/overrun/I/O errors. Explicit echo-present and echo-absent policies are supported; consume only actual bytes, verify expected echo and never treat a zero-length read as end-of-frame or success. Zero progress must yield or expire within the deadline. Validate response sync, master address, read register and CRC. A valid reply cannot identify the transmitting slave: attribution depends on exclusive serialized requests and recovery, not CRC alone.

### Timing and recovery

For a complete read request ending at wire time t0, reserve the bus through the response window and output release: at most 120 B for SENDDELAY (field 15), 80 B for eight 8N1 bytes, and 4 B for output release, plus adapter-specific margins. Thus t0 + 204 B + M bounds the wire window under the specified timing model; add L for delivery/drain. A known configured delay may narrow the normal receive deadline but never the recovery bound when state is uncertain. Validate the assumption of bounded response byte spacing on target; if it cannot be established, the bus must remain unavailable after ambiguity. No new request may start before output release even after a valid early reply.

After failure, enter Recovering, reject new transactions, cancel pending TX and obtain a proven upper bound T on the last possible transmitted bit. For partial/uncertain frames allow strictly more than 63 bit times for interbyte reset plus at least 12 bit times of idle recovery (use 76 B with margin); use the worst previous/current bit time if relevant. Conservatively allow for a possible complete read and its entire reply/release window first, then the parser recovery interval: no new TX before T + 280 B + M, with continuous verified or guaranteed idle for the final recovery interval. Drain all RX data through that boundary plus L, reset decoder and echo state, and verify transport is quiescent. If cancellation, timing, idle or complete drainage cannot be guaranteed, enter Faulted; no further traffic until explicit reinitialization with independently established quiescence. Recovery itself is bounded; never extend a deadline indefinitely in response to noise. The adapter may establish quiescence by electrical isolation/reset where required. No claim is made against arbitrary unsolicited traffic or unbounded hardware faults.

### Initialization and reset

Bus states: Uninitialized, Initializing, Ready, Recovering, Faulted. Application holds ENN high and establishes a stable, known topology before initialization. With all configured addresses enumerated, write NODECONF (0x03, write-only) with SENDDELAY=2 and reserved bits zero to each node, without preceding IFCNT reads. Separate these bootstrap writes by a conservative idle recovery interval. These are deliberately unverified writes, not confirmed configuration. Only after the entire write-only pass may bounded initialization probes read IFCNT/GSTAT using the worst-case timing window. Because a failed bootstrap write can leave an 8-bit reply delay, initialization probes are exceptional, not ordinary traffic; after each probe allow the full recovery interval before addressing another node. An absent or failed node prevents Ready. For each node perform a reserved read-IFCNT/write-NODECONF/read-IFCNT verification sequence under the same conservative guard and observe GSTAT reset status. A confirmed accepted NODECONF write establishes SENDDELAY=2 for that node. All nodes must pass before ordinary reads are permitted. Verification cannot independently read back NODECONF; timing observation on the bench is required.

An unexpected reset indication, lost communication or ambiguous attribution exits Ready. Invalidate affected state and repeat the write-only bootstrap across the configured topology after recovery. Clear and verify GSTAT.reset only as an explicit initialization action after invalidation, never as an invisible retry. A reset that is asynchronous and unobservable cannot be excluded purely by UART; ordinary operation assumes stable supplies and no reset during a transaction, and the adapter/application must detect or prevent violations where stronger guarantees are required. Probes and recovery cannot guarantee lossless operation during arbitrary repeated resets. No motor activation is authorized by initialization alone.

### Verified writes

Hold the exclusive bus reservation across pre-read IFCNT, exactly one write and post-read IFCNT (and any reset checks). Reads do not increment the counter; accept modulo-256 delta exactly one, including 255 to 0, only under the no-other-writer and no-reset assumptions. Check GSTAT.reset before and after the sequence, without clearing it inside the sequence; an observed reset makes the outcome indeterminate. A missing post-read, unexpected delta or violated assumption produces an explicit uncertain-write result. IFCNT acknowledges a datagram, not a physical effect or register identity. Read back readable configuration using register-specific masks where meaningful. A matching readback establishes observed state, not proof of exactly one historical write.

Do not automatically retry uncertain writes. Reconcile readable state after recovery; for write-only persistent idempotent configuration, a new explicit verified write may re-establish state when the caller approves and preconditions hold. Never blindly repeat W1C, OTP or other side-effecting writes, since new events may have occurred. Bootstrap verification is a distinct restricted path, not a general unchecked API.

## Register state

Use typed access permissions and register-specific masks for reserved, writable, W1C and volatile fields. Per address and register, distinguish requested value (intent only), accepted configuration (verified write), observed value (validated read with freshness/epoch), and unknown. Never infer physical state from intent or acceptance. A reset invalidates that node's accepted and observed state; uncertainty about source attribution invalidates all potentially affected nodes and forces reinitialization. An uncertain write invalidates the affected register and dependent configuration; a lost reset epoch or unknown impact invalidates the whole node. Recovery alone never restores shadow validity. Re-establish by validated read or verified initialization; write-only shadows may be used for read-modify-write only when their persistent writable fields are known. W1C commands are not cached as persistent register values. Read OTP_READ to establish applicable OTP-dependent defaults; do not assume factory defaults for unknown silicon state.

OTP_PROG is excluded from all ordinary typed and raw write paths, including generic register access. Any future programming API requires explicit authorization semantics and dedicated qualification; ordinary tests never program OTP.

## Physical calculations

Accept explicit board parameters (sense resistor, clock and applicable reference mode). Specify units, bounds, rounding and saturation behavior; reject impossible requests or report actual quantized settings. Distinguish RMS and peak currents and a maximum limit from a target setpoint. Bound quantization and model error for VSENSE, VREF and current sensing mode; calculated current is an estimate, not a measurement. Keep board-specific values out of the generic driver.

## Hardware integration

Qualification uses two BTT V1.3 modules on a shared UART with distinct hardware addresses and independently controlled STEP/DIR/ENN. Connect both P1A.5 (UART_RX/PDN_UART) to the common bus, leave P1A.4 (UART_TX) isolated with R10 unpopulated, connect master RX directly and TX via 1 kohm as in figure 4.1. Use common ground and compatible VIO (3.3 V for ESP32-P4); MS1/MS2 select addresses 0 and 1 (00 and 01 with MS1 the low bit). Keep ENN high during configuration; application controls safe activation. UART loss does not guarantee stopping an actuator. Board wiring, power supply, bulk decoupling and signal timing must be validated on the bench before power-stage tests.
