# Architecture

## Scope and invariants

The crate models the TMC2209 IC, not a particular module or motion controller. STEP/DIR pulse generation, acceleration ramps, PID, GPIO ownership, emergency stop policy and board power sequencing are application responsibilities. The crate provides register-level configuration for STEP/DIR and the internal velocity generator.

Production code shall be no_std, allocation-free, integer-only, and forbid unsafe code. No unbounded waits, silent truncation, or panics on external input. Dependencies require explicit review. Host qualification may use independent floating-point oracles.

## Implemented layers

| Module | Responsibility |
|---|---|
| address | Validated slave addresses 0 through 3 |
| crc / datagram | Pure CRC and wire encoding |
| decoder | Incremental response parser with bounded storage |
| registers | Typed fields, permissions, reserved bits and reset semantics |
| transport | Explicit deadline-aware UART contract |
| bus | Exclusive transport ownership and serialized transactions |
| driver | Sealed typed register traits and shadow evidence |
| helpers | Checked integer physical conversions |
| config | Pure preparation of motor configuration |
| diagnostics | Register-derived diagnostic interpretation |

TMC-00 through TMC-10 are independently qualified. TMC-11 covers public API integration and target compatibility. Physical adapter and board validation remain TMC-12.

## Transport and transactions (datasheet chapter 4)

The bus exclusively owns the transport; no second master or out-of-band writer is supported. Use fixed baud, 8N1, distinct hardware addresses and bounded monotonic deadlines. Baud, clock tolerance, maximum wire bit time B, TX completion uncertainty, RX delivery latency L, cumulative response interbyte idle bound G and clock/scheduling margins M must be established by the adapter. B includes device baud tolerance. All time arithmetic rounds conservatively and is checked. An adapter unable to establish these bounds is unsupported, not silently treated as reliable.

The adapter must bound writes, physical TX completion (last stop bit, not FIFO empty), cancellation, RX delivery and buffer draining, and report framing/overrun/I/O errors. Explicit echo-present and echo-absent policies are supported; consume only actual bytes, verify expected echo and never treat a zero-length read as end-of-frame or success. Echo-present adapters must independently classify echo bytes and prove the end of the echo stream, preserving response bytes even when an echo is truncated. An unavailable or ambiguous boundary fails the transaction; byte equality or FIFO delivery time alone is insufficient. Arm a fresh RX capture epoch before each request. Zero progress must yield or expire within the deadline. Validate response sync, master address, read register and CRC. A valid reply cannot identify the transmitting slave: attribution depends on exclusive serialized requests and recovery, not CRC alone.

An explicit experimental `Echo::Transcript` alternative validates the
complete ordered RX epoch after the same idle/delivery guard: exact
request prefix and total length, then reply structure and CRC.
It requires an intact request, exclusive master, no unsolicited traffic
and lossless ordered RX or reported failure. It does not establish an
independent echo boundary or exclude compensating corruption. Unsupported
adapters fail closed; the default strict echo policy is unchanged.
See TMC-19B-R1. No motor or production deployment is qualified by this mode.

### Timing and recovery

For a complete read request ending at wire time t0, reserve the bus through the response window and output release: at most 120 B for SENDDELAY (field 15), 80 B for eight 8N1 bytes, G for the sum of all seven possible extra idle gaps between response bytes, and 4 B for output release. Thus t0 + 204 B + G + M bounds the wire window under the specified timing model. G is a nonnegative duration, not a count of bits; G=0 is permitted only with independently established contiguous response timing. If individual idle gaps are bounded by g, use G >= 7g. Do not infer the slave's response gap bound from the master's request interbyte timeout. Establish G for the supported device/clock/baud operating envelope before use; measurement supports validation but does not by itself prove a universal maximum. If no defensible bound is available, the adapter must provide independent electrical isolation/reset establishing quiescence, or the bus is unsupported for shared operation. Add L for delivery and complete drainage of every upstream buffer. The caller passes the absolute wire boundary plus L to the drainage primitive; the adapter does not add L a second time (wire boundary 100, L=20, drain through 120). A known configured delay may narrow the normal receive deadline but never the recovery bound when state is uncertain. No new request may start before output release and required delivery/drain even after a valid early reply.

After failure, enter Recovering, reject new transactions, cancel pending TX and obtain a proven upper bound T on the last possible transmitted bit. For partial/uncertain frames allow strictly more than 63 bit times between byte starts for interbyte reset plus at least 12 bit times of idle recovery (use 76 B with margin); use the worst previous/current bit time if relevant. Conservatively allow for a possible complete read and its entire reply/release window first, then the parser recovery interval: no new TX before T + 280 B + G + M + L, with continuous verified or guaranteed idle for the final 76 B wire recovery interval and complete drainage of all RX data through the wire boundary plus L. Reset decoder and echo state only after drainage. A high line or temporarily empty FIFO is not proof of quiescence. If cancellation, timing (including G), idle or complete drainage cannot be guaranteed, enter Faulted; no further traffic until explicit reinitialization with independently established quiescence. Recovery itself is bounded; never extend a deadline indefinitely in response to noise. The adapter may establish quiescence by electrical isolation/reset where required. No claim is made against arbitrary unsolicited traffic or unbounded hardware faults.

### Initialization and reset

Bus states: Uninitialized, Initializing, Ready, Recovering, Faulted. Application holds ENN high and establishes a stable, known topology and initial quiescence before initialization. All configured addresses must be enumerated. Hold the exclusive bus reservation throughout initialization.

1. Write NODECONF (0x03, write-only) with SENDDELAY=2 and reserved bits zero to each node, without preceding IFCNT reads. These are deliberately unverified writes, not confirmed configuration.
2. Before any initialization read, arm RX before transmitting the request (or demonstrate RX readiness no later than the earliest possible 8-bit response start, using minimum bit time and worst turnaround). The receiver must capture the full first start bit even if the bootstrap write was lost. Handle request echo explicitly. An adapter that cannot guarantee this is unsupported.
3. Read IOIN (0x06) from every configured node; require VERSION=0x21 and MS1/MS2 matching the requested address (MS1 is the low bit). On missing/invalid response or mismatch abort before the GSTAT clears. This validates observed logical identity only: identical simultaneous replies and duplicate physical address straps cannot be excluded.
4. For each node invalidate previous accepted/observed state and read GSTAT. Record the initial reset flag; if set, issue one explicit GSTAT W1C command with only the reset bit set. Read GSTAT again and require reset clear. Do not automatically replay the W1C command if its outcome is uncertain; abort initialization and report the uncertainty.
5. Read IFCNT as baseline, write NODECONF with SENDDELAY=2 exactly once, read IFCNT again and require modulo-256 delta exactly one. Read GSTAT again and require reset still clear. Never clear GSTAT during or after this verification to make it pass. Any observed reset, missing node, invalid reply, unexpected counter delta or unmet guard aborts initialization.
6. After all nodes pass, perform a final guarded GSTAT sweep of every configured node. After the final guard and drain complete, enter Ready. This establishes confirmed NODECONF acceptance under the documented no-reset/no-other-writer assumptions, not physical timing measurement or motor readiness.

Throughout steps 1–6 apply the full conservative guard after **every** transmission, including writes and probes, before **any** next transmission (even to the same node): use T + 280 B + G + M + L with idle and complete drain as above. Parse expected echo/reply within the bounded window before draining residual bytes; invalid or missing responses abort rather than being hidden by drainage. This also covers other nodes' parser recovery after short-delay replies. No ordinary transaction is permitted until all nodes are confirmed. A failed initialization leaves the bus non-Ready; perform bounded recovery and require explicit restart, or Faulted if quiescence cannot be established. The missed-bootstrap case may proceed only if the subsequent guarded verification succeeds. Bench qualification must observe the earliest reply, actual SENDDELAY and recovery at both nodes.

An unexpected reset indication, lost communication or ambiguous attribution exits Ready. Invalidate affected state and repeat the entire bootstrap across the configured topology after recovery. A reset that is asynchronous and unobservable cannot be excluded purely by UART; ordinary operation assumes stable supplies and no reset during a transaction, and the adapter/application must detect or prevent violations where stronger guarantees are required. Probes and recovery cannot guarantee lossless operation during arbitrary repeated resets. No motor activation is authorized by initialization alone.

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

### TMC-07 readback and transaction evidence

Ordinary NODECONF writes require SENDDELAY >= 2 for multiple nodes.
An IFCNT word with nonzero reserved bits is rejected, not truncated.
Empty W1C commands are rejected. The initialization sequence ends with
a guarded GSTAT sweep of every configured node. This is not an atomic
snapshot: resets after the final check of a node may be unobservable.
Stable supplies and exclusive master remain prerequisites.

For CHOPCONF, a fresh guarded GCONF read establishes mstep_reg_select
within the same transaction. Compare all writable bits except MRES
when the selector is zero (pin selection). For GCONF, exclude
en_SpreadCycle from the comparison because the SPREAD input may affect
the observed mode. Preserve the full readback, including those fields.
Accepted records the acknowledged datagram, not proof of effective
pin-dependent configuration. Pin states and power must remain stable
during transactions; the adapter must establish timing bounds over
all supported clock/configuration changes, including FACTORY_CONF.
The prepared configuration path additionally verifies en_SpreadCycle
against the requested mode under its stable-SPREAD-low precondition.
An ordinary GCONF write retains the conservative mask. Physical readback
semantics remain a hardware verification item.
FACTORY_CONF is a volatile expert trim override: FCLKTRIM affects oscillator
timing (without a guaranteed frequency span), OTTRIM changes temperature
thresholds. Preserve factory trim by default. A confirmed UART write is
not proof that timing bounds or thermal protections are suitable.

Before the target write has potentially produced effects, return the
original error. A successful zero-count adapter write establishes no
progress; an adapter error or invalid count cannot prove no effect.
After possible effects, return UncertainWrite without replay. All
transaction failures still invalidate evidence and require recovery.
