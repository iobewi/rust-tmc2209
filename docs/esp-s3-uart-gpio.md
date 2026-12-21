> **Historical feasibility design:** this document describes TMC-12A, not the current default adapter. The current entry point and transcript/RX contracts are in [ESP32-S3 integration](esp-integration.md).

# TMC-12A — S3 UART + GPIO feasibility design

Reference candidate: esp-hal 1.1.1, feature unstable, ESP32-S3.
Source: https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/src/esp_hal/uart/mod.rs.html
GPIO: https://docs.espressif.com/projects/rust/esp-hal/1.1.1/esp32s3/esp_hal/gpio/struct.Input.html
No dependency is added by this design. Pinning this HAL version for the
first implementation is proposed, not a claim that it is the latest.

## Ownership and profile

Exclusive blocking-mode HAL UART, no DMA, no software RX queue outside
the adapter, no flow control, fixed 8N1 baud and clocks. Additional input
GPIO wired to PDN_UART, separate from the UART RX pin, avoids duplicating
ownership or changing GPIO matrix configuration. GPIO event status must
not be cleared by any other core, interrupt handler or HAL operation.
No sleep or clock changes during operation. ENN high and STEP inhibited
for first bench tests. Fixed-capacity echo storage of eight bytes.

## Echo classification — proof obligation

Use a complete 4- or 8-byte request submitted from an empty transmitter.
Check availability and accepted byte count; a partial submission fails
closed and is recovered without replay. Do not equate FIFO empty with
physical TX completion. Clear stale TxDone before submission, establish
that the observed event corresponds to this request. Poll using the
qualified bus budget.

Let s be a conservative timestamp before first possible start bit,
b_tx_min the minimum actual master bit duration, and b_slave_min a
justified minimum slave bit duration. Earliest possible response start
for a complete read is conservatively bounded below by
s + 40*b_tx_min + 8*b_slave_min (subject to confirmation of datasheet
turnaround reference and clock/timestamp margins). For an 8-byte write
no response is expected, but the same separation rules must not assume
arbitrary unsolicited traffic is supported. Use checked integer arithmetic.

Let e be an upper bound on the final physical stop-bit end obtained
from the observed TxDone event, including any event-to-wire uncertainty.
Let L_echo bound RX FIFO visibility following the last echo stop bit.
Only classify a FIFO snapshot as echo after e + L_echo and before
the independently established earliest response start. Bracket the
entire FIFO read with monotonic time; account for timestamp resolution,
clock tolerance and synchronizer delay. If the upper bound is missed,
do not return Byte or End from ambiguous data. Return adapter error or
Unavailable. Do not infer the boundary from matching byte values or
the number of queued bytes. Never discard an ambiguous reply as echo.
Do not reset RX after TX. Preserve any subsequent response in FIFO.
Report short, extra and corrupted echoes through the existing contract.
EchoEvent::End requires proof the capture is complete, not just FIFO empty.

Illustrative 115200 baud: eight nominal bit periods are about 69.4 us.
This is NOT a certified software latency allowance: TX event detection,
RX delivery, clock tolerances, submission latency and preemption reduce
the usable interval. Choose slower baud if necessary, with documented
bounds; do not assume a delay observed at SENDDELAY=2 applies at reset.
If a guaranteed separation window is impossible, use hardware-assisted
capture or physical echo suppression with independent proof.

## Continuous idle evidence

try_idle(from, through) must prove the whole closed interval, including
its beginning. A GPIO AnyEdge latch plus level checks is a candidate.
Arm monitoring while high strictly before from, including synchronizer
and timestamp margin. Clear old events only before this boundary; if
activity occurs before from, rearm only if a fresh clean coverage start
can still be proved before from. Never clear a latch during the interval.
At or after through, check high and read the uncleared event latch after
allowing the worst propagation delay. An asserted latch or low level is
failure; an interruption of monitoring or ambiguous boundary is failure.
A transition outside the requested interval may conservatively cause
failure, never a false pass. If first called too late to establish
coverage, fail closed. Verify the raw latch persists across interrupts
and no other code clears it; validate minimum detectable low pulse
duration and the electrical threshold against supported UART bit times.
The guarantee is for the supported digital electrical envelope, not
arbitrarily short analog glitches.

## Operation mapping and remaining proof

- now: monotonic Instant, checked conversion to Tick, fixed clock envelope.
- arm_rx: clean capture epoch only after prior quiescence; check errors
  and bounded FIFO state. Never flush after request starts.
- try_write: bounded HAL write_ready/write; complete-frame profile.
- try_read: read_buffered and RX error propagation, including overflow.
- try_echo: fixed echo buffer and proven boundary as above.
- try_tx_complete: fresh TxDone and conservative end timestamp.
- try_cancel: prohibit new submissions; await physical completion of
  already accepted bytes using bounded polling. No blocking flush.
  Handle no-TX and partial-TX cases; inability to prove completion fails.
  After completion, anchor a new recovery interval in current time, never
  claim retrospective idle coverage. The caller supplies a separate budget.
- try_finish_rx (nominal classified exchange): wait through absolute delivery
  boundary, check errors and report any remaining byte; success requires an
  empty final snapshot. No silent purge. The same delivery assumption holds
  for the transcript path.
- try_drain (cancelled exchange only): discard residual bytes and establish
  an empty snapshot through the new recovery delivery boundary. Account for
  in-flight RX and no upstream queues.
- try_idle: latch coverage proof above.

No production adapter is accepted on source API availability alone.
Still unresolved: TxDone physical timing and raw/masked status behavior,
GPIO latch synchronization and race bounds, RX FIFO latency L, master
and slave bit-time bounds, and defensible cumulative reply gap G. A
measurement campaign validates an established operating envelope; it
does not prove an unspecified universal maximum G. If G cannot be
justified, shared operation is unsupported absent independent isolation.

## First bench probe (before full adapter)

Standalone S3 qualification firmware, no change to qualified core:
1. UART TX/RX loopback with logic analyzer, then BTT V1.3 PDN_UART
   (TX through 1 kohm, RX direct, extra monitor GPIO). ENN high.
2. Record timestamps before submission, observed TxDone, FIFO visibility
   and snapshot completion; compare against physical final stop bit.
3. Exercise 4/8-byte frames, missing/extra/corrupt echo and earliest
   response, including reset SENDDELAY. Inject deliberate scheduling delay.
4. Inject a low pulse between GPIO polls, at both interval boundaries,
   stuck low, and late traffic. Verify latch persists and fail-closed paths.
5. Exercise cancellation after partial emission, residual FIFO and errors.
6. Record exact clock/baud profile, pin mapping, source revision,
   instrument traces and independent bounds; distinguish measured maxima
   from guaranteed bounds.

Verdict: candidate design, TMC-12A feasibility remains BLOCKED until
the remaining proof obligations are resolved. No ESP adapter code,
dependency or physical qualification claim in this commit.
