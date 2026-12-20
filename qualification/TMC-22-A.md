# TMC-22A — Transaction-oriented UART source audit

**Status: source audit complete; architecture proposal for TMC-22B, not a qualification verdict.**

Reference PR #22, code and report head `dceebdd62e1e02d143acf72a4a298197bbc3df8b`, qualified main `01f2b7b1bff25fcb5114e571d1f07a05a1c95e0e`. Root and example lockfiles both pin esp-hal 1.1.1 and esp32s3 PAC 0.35.2. No functional code, hardware, dependencies, timing profile or test changes in A. Production reference remains 230400 baud.

## Decision basis: preserve TMC-19B-R1 and TMC-20

TMC-19 Phase B experienced EchoWindowMissed during a 115200 baud verification read even though individual reads passed. Only 17 us remained for the 20 us snapshot. B-R1 removed the need to classify the echo before the first reply byte. TMC-20 selected 230400/full transcript in the basic example. See qualification/TMC-19.md, Phase B-R1; qualification/TMC-20.md.

Current path on the reference:
- src/bus.rs exchange_tracked (795–850): arm, submit, establish TX completion and transaction windows, then collect transcript; decode expected reply.
- src/transport.rs transcript (397–443): 13-byte fixed buffer; exact length, exact prefix, then copy reply. Bus owns reply register and CRC validation, IFCNT/readback and no-replay semantics.
- src/adapter/esp.rs try_transcript (420–461): append ordered FIFO snapshots, reject a 13th byte, maintain independent idle evidence and require final empty observation at/after delivery.
- No narrow capture cutoff, rx_visibility_min or per-byte echo classification in Transcript. They remain applicable to the legacy Present path. Current production path already uses a hardware FIFO, not a periodic byte-by-byte receiver.

The remaining temporal requirements are transaction completion, physical idle/recovery, finite call budgets and continuous TX submission; they must never be repurposed as a guessed echo/response boundary. The GPIO latch is not redundant merely because the transcript fills correctly.

## Hardware inventory and size calculation

[ESP32-S3 TRM v1.8](https://documentation.espressif.com/esp32-s3_technical_reference_manual_en.pdf), ch. 26, pp. 927–928, 937–942, 947–949, 961–962, 966. [TMC2209 rev 1.09](https://www.analog.com/media/en/technical-documentation/data-sheets/tmc2209_datasheet_rev1.09.pdf), pp. 18–20.

| Transaction | Master TX bytes | Total raw RX bytes (echo wiring) |
| --- | ---: | ---: |
| Read request and response | 4 | 12 |
| Write request (no slave response) | 8 | 8 |

Each default TX and RX FIFO is 128 bytes. Max nominal transactions use 8/128 (6.25%) TX and 12/128 (9.375%) RX. HAL Info::UART_FIFO_SIZE uses the fixed chip capacity and explicitly does not merge blocks. Shared 1024-byte controller RAM means expanding one FIFO can overlap other UARTs: no expansion, especially not UART0/1.

At 230400, 8N1 gives 43.40 us per byte. 128 uninterrupted characters fill a FIFO in 5.56 ms nominal; 460800 gives 2.78 ms. These are size/rate calculations, not a claim that arbitrary faulty traffic cannot overflow. Detect overflow even if final count appears small. No additional application RX ring or DMA is needed for nominal complete packets.

| Hardware primitive | Use in candidate | Not sufficient for |
| --- | --- | --- |
| STATUS.TXFIFO_CNT | Require empty TX FIFO or enough space for complete frame before submission | Physical last-stop-bit completion |
| STATUS.RXFIFO_CNT and FIFO data register | Snapshot count; bounded reads; no need to service each byte | Losslessness without error status |
| INT_RAW.TX_DONE | Latched completion indication; require provenance for this full enqueue | Distinguishing stale/intermediate events by itself |
| FSM_STATUS.ST_UTX_OUT | Corroborate hardware TX state | Alone, false idle around FIFO/serializer handoff |
| INT_RAW RX overflow, frame, glitch, parity, break | Latch fault and reject nominal transaction explicitly | Detect every analog or compensating error |
| RX FIFO full threshold | Occupancy/watermark hint | Packet boundary or overflow evidence |
| RX timeout | Optional wakeup/poll hint | End of read exchange (echo/reply gap is legitimate) |
| UART ID.REG_UPDATE | Bounded synchronization polling if recovery needs reset | Guarantee peripheral bus/clock hardware never fails |
| GPIO edge latch (existing) | Continuous idle envelope | Arbitrarily short electrical glitches |

TMC2209 permits a finite start-to-start interval of 63 bit periods; SENDDELAY provides the intervening turnaround, and slave release occurs after final stop bit. A UART idle/timeout event between echo and response must not truncate transcript. Keep existing guard windows, exclusive master and no unsolicited traffic assumptions.

## HAL inventory: exact 1.1.1

[UART module source, S3](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/src/esp_hal/uart/mod.rs.html) (source line numbers below). [Uart public methods](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/esp_hal/uart/struct.Uart.html), [UartInterrupt](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/esp_hal/uart/enum.UartInterrupt.html), [UART1 peripheral singleton](https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/esp_hal/peripherals/struct.UART1.html).

- **Configure once:** HAL construction owns chip setup, clock, GPIO routing, baud, 8N1, no flow control. Its initialization synchronization is separate from transaction runtime; must not invoke reconfiguration while moving. Boot remains inhibited; initialization hardware-stall/watchdog assumptions are separate.
- **TX:** write_ready (815–817) tests only one free byte. write (3658–3672) waits if full, then writes a bounded slice sequentially. If FIFO is known empty, capacity 128, and exclusive writer/no DMA/other refill/clock change is enforced, FIFO cannot become full between the check and HAL's initial write. Retain safe HAL write, with complete-count verification; do not reimplement arbitrary-byte PAC writes (HAL uses an unsafe bitfield operation internally at 3608–3612).
- **TX end:** public interrupts reads raw event status (3063–3086) and clears through INT_CLR (3088–3103). flush waits for empty FIFO and then waits on private transmitter FSM (850–864); importantly, the HAL itself documents a transient idle state after last byte leaves FIFO, and inserts a delay before polling. Hence merely checking FIFO==0 and FSM==0 is insufficient without event provenance/guard. No blocking flush in runtime.
- **RX:** read_ready is a count test, read_buffered snapshots count and calls check_for_errors (3687–3701); check_for_rx_errors uses the same underlying fault path. Overflow leads to rxfifo_reset (3614–3629; 3534–3542), and sync_regs waits indefinitely for ID.REG_UPDATE (942–959). This is an API contract mismatch for our bounded synchronous adapter, not proof of a defective HAL or a reproduced silicon failure. Prechecking overflow then calling read_buffered leaves a race.
- **RX flags:** internal RxEvent includes overflow, glitch, framing, parity, timeout (2438–2464; 3177–3227). Public UartInterrupt does not expose all error flags. Timeout alone is not RxError in HAL; do not turn a legitimate turnaround into an error. Break is an additional conservative reject candidate when relevant; no silent clearing during active RX.
- **Low-level access:** Uart fields are private. The unstable peripheral singleton exposes safe register_block/regs accessors. Instance::info (2964–2982) returns static Info and Info::regs (3040–3043) yields the correct register block; the HAL uses named read/clear bit accessors internally (3177–3227). A single constructor can capture the matching instance register view from the same consumed UART token, then construct the HAL handle; must not expose an independently supplied UART number or a second owner. The public Rust API names and exact PAC types must be compiled in B/C (PAC 0.35.2 docs not retrieved; source use establishes an approach, not compilation). No steal, raw pointer dereferencing, arbitrary unsafe write or new dependency. Restrict low-level operations to RX observations/drain/error flags, bounded reset if proven necessary, and TX occupancy/idle status. Preserve existing pin configuration.

## Architecture alternatives

1. **HAL high-level only:** simplest nominal code; cannot guarantee the synchronous RX overflow path returns, including console. Not sufficient for C03 without a new finite HAL contract.
2. **HAL setup + HAL TX + small S3 register view for RX and state:** preferred proposal. Retains HAL generality; discipline is local to EspUart, with narrowly scoped hardware observations, not a new general-purpose UART driver. Exact safe API/lifetime feasibility and hardware recovery semantics must be checked before approval.
3. **Patch/fork HAL:** viable fallback if safe existing register access cannot support required bounded operations; external maintenance and dependency burden; not first choice.
4. **Full PAC driver / DMA / ISR ring:** unnecessarily broad for 4/8/12 bytes; extra interrupt ownership, DMA completion/overflow and shared RAM concerns. Do not select absent measured or proven need.

## TMC-22B proposal: minimal transaction state machine

Preserve existing generic transport trait and Bus. Do not merge Echo modes or change CRC/IFCNT. Keep classified Present path and generic Absent intact. Use common bounded UART RX primitive wherever the ESP adapter currently calls read_buffered.

1. Clean: exclusive UART, confirm empty RX, no sticky faults, no pending TX and prior quiescence. Reject stale bytes rather than making them disappear. Start epoch before TX.
2. Submit: prevalidate complete request; check actual idle/empty TX capacity; clear prior TxDone and check; mark potential effects before any call. HAL write once with complete frame. Do not refill a partial request or send automatically on failure. Prefer single bounded critical enqueue, not per-byte software waits.
3. Verify enqueue provenance: measure a conservative before/after submit interval. One sufficient (not necessary) condition is an entire enqueue interval strictly below the minimum time for one 8N1 character, so intermediate completion cannot have occurred before the final byte was queued. Existing master_bit_min profiles imply 40 us at 230400 and 20 us at experimental 460800, before considering timestamp uncertainty. This is a feasibility criterion for B, not a new qualified timing threshold. Prove interrupt/preemption contexts and clock resolution; do not assume interrupt masking alone proves it. If this condition is unnecessarily restrictive, demonstrate another sound provenance rule rather than relaxing it or guessing. No requirement to observe each byte.
4. TX completion: accept only event tied to full submission; additionally corroborate FIFO empty and not in handoff or active serializer state as applicable. Keep existing justified guard and deadline. Do not clear TxDone after a potentially completed full write indiscriminately (may erase genuine final event). If completion provenance lost, fail exchange; cancellation must independently establish no remaining TX, e.g. conservative bound after the last possible enqueue with no later writers + verified hardware state, subject to proof. If not proven, fault closed. Never restart a datagram automatically.
5. Collect: snapshot raw error flags prior to reading RX count, cap reads by count and remaining 13-byte sentinel capacity, then recheck sticky errors. A fault at any point invalidates epoch even with correct prefix/CRC. No nominal FIFO reset or discard. Preserve GPIO idle coverage and final boundary; any nominal 13th byte fails, 9–12 bytes on write or fewer than expected fail in Transport. Can collect opportunistically or at final boundary; not required to schedule reads in echo/reply gap. Prefer existing incremental collection initially because it is already robust to long fault traffic; do not add another buffer/ring. An empty FIFO never by itself completes exchange.
6. Recovery only: latch failure, prohibit new TX, independently prove accepted bytes finished, re-anchor idle/delivery interval (TMC-21). Bounded RX drainage, clear only recorded faults under proven quiescence, then check persistent/new errors and FIFO again. Overflow invalidates all data already received. Investigate drain without reset first; if silicon requires reset, implement assert-update-poll/deassert-update-poll with finite polls and explicit failure. Do not return Quiet until clean state is demonstrated. If stuck, remain faulted until explicit external reinitialization. Error release races must not turn a fault into nominal success.
7. Console UART0: distinct RX owner; logger still owns its existing TX role. During active motion any RX activity or raw RX fault is an abort condition; consider non-consuming status check, with no reset or busy wait in check_abort. Inhibit via existing local cleanup before any recovery; stale command drain and parser only when inhibited. Overflow invalidates candidate command, never permits a new motion; do not clear a fault and continue parsing that same nonce. Do not change UART0 TX state or shared FIFO allocation.

Only introduce state or helper fields necessary for this contract; avoid duplicated timing and buffers. C07 stays unchanged: fixed logical echo/timing validation before transmission. B must establish how real configured baud/8N1/flow control/FIFO size are tied to the profile or report remaining assumptions explicitly.

## Transition to implementation and qualification

A confirms C03 source path and establishes available hardware primitives, but does not close C03/C04. B acceptance before code changes: verify compile feasibility of safe register ownership/API against exact pinned dependencies; specify finite per-call work, sticky error ordering, complete enqueue proof, physical completion and cancelled recovery. No new timer thresholds without justification; no further narrow echo deadline in Transcript.

Required model/oracle cases, mapped to the original TMC-22 matrix:
- A01–A05: empty/count/read success; overflow before/after count/read, including final empty observation; all raw error bits, duplicate/concurrent faults; continuous input; reset synchronization stuck at either edge if reset required; return an explicit error and never fabricate clean state.
- A06: UART0 STOP/activity/overflow during motion inhibits and never authorizes a stale/partial command. Test separate RX/TX ownership and no blocking reset before inhibition.
- B01–B07: both frame sizes; full/partially occupied FIFO and zero/short accept; delayed enqueue and intermediate TxDone; FIFO=0 with FSM transient idle; valid final TxDone before first poll; missing event; cancellation before/during/after accepted frame; no replay and fresh recovery.
- C01–C03: retain passing fixed timing/echo mismatch tests, tie actual UART configuration to the adapter profile.
- D01–D05: all historical baud profiles, full 128 existing cases + new regressions, strict format/Clippy/debug/release/doc/RISC-V check+build and nine ESP build configurations using Espressif Rust 1.97.0.0. No claim these were run in A.

If runtime code changes, propose inhibited IDLab target run for 230400 only plus justified regressions (read/write, IFCNT, recovery, no replay, restarts). No rotation, no flash at A, no mandatory logic analyzer; separate physical limitations from functional failures per maintainer decision. No physical proof or qualification PASS at A. Keep PR Draft.

## B-R1 review disposition

The independent review of `09cebcc5007dad1bdef8920e36b322d4b8387a58` confirms the source findings and reports the successful exact-dependency C1 compile-only API probe (see B9). [TMC-22B](TMC-22-B.md) B-R1 specifies A §4's independent conservative cancellation proof after the last possible enqueue, rather than permanent fault solely on lost TxDone provenance. Critical-section selection is based on C4 availability evidence, not a prerequisite for recovery. B-R1 defines initial sticky-flag normalization, bounded optional RX reset and explicit evidence classes. Integrated compilation and functional qualification remain open; this is not a physical or final PASS.
