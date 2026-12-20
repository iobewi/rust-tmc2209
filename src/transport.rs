//! Deadline-aware UART transport primitives, independent of any HAL.
//!
//! The adapter contract is a prerequisite, not a physical guarantee provided
//! by this crate. Every adapter call must return within its independently
//! established finite bound, including on faults. A blocked adapter cannot
//! be preempted by this synchronous interface. Time is in monotonic ticks,
//! with one common unit and epoch, no wrapping or reset for the lifetime of a Transport.

/// Absolute monotonic tick.
pub type Tick = u64;

/// Conservative timing bounds in the same tick unit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timing {
    /// Maximum bit duration, including device baud tolerance.
    pub bit: Tick,
    /// Sum of maximum additional response interbyte gaps.
    pub gaps: Tick,
    /// Clock, transport and scheduling margins.
    pub margin: Tick,
    /// Maximum RX delivery and drainage latency.
    pub delivery: Tick,
}

impl Timing {
    /// Maximum response and release window, excluding delivery.
    pub fn wire_window(self) -> Option<Tick> {
        self.window(204, 0)
    }

    /// Conservative recovery window including final idle and drainage.
    pub fn recovery_window(self) -> Option<Tick> {
        self.window(280, self.delivery)
    }

    fn window(self, bits: Tick, delivery: Tick) -> Option<Tick> {
        if self.bit == 0 {
            return None;
        }
        self.bit
            .checked_mul(bits)?
            .checked_add(self.gaps)?
            .checked_add(self.margin)?
            .checked_add(delivery)
    }
}

/// Adapter status for operations that may require polling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress<T> {
    Pending,
    Complete(T),
}

/// An echo event classified by the adapter, never by byte value alone.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EchoEvent {
    Pending,
    Byte(u8),
    End,
    Unavailable,
}

/// Poll result for an unclassified, complete RX transcript.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TranscriptEvent {
    Pending,
    Complete(usize),
    Unavailable,
}

/// Final observation of the non-echo RX stream in a nominal exchange.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TailEvent {
    Pending,
    Empty,
    Byte(u8),
    Unavailable,
}

/// Adapter contract.
///
/// All methods, including now(), are bounded and nonblocking. Errors such
/// as framing, overrun and I/O must be surfaced, not silently discarded.
/// A successful write count means bytes accepted, not bits transmitted.
/// A zero count means no progress. The adapter must never report a count
/// larger than the provided slice.
///
/// RX must be armed before transmission when early capture is required.
/// In echo-present mode, arm_rx establishes a fresh capture epoch. The
/// adapter must classify echo bytes independently of their values, using
/// proven wire timing or equivalent isolation. try_echo must never consume
/// response bytes, including when echo bytes are missing. End proves that
/// no more echo bytes can arrive for this request, including upstream RX
/// delivery. Unavailable means classification or the boundary cannot be
/// established. The adapter must preserve response bytes for try_read.
/// No automatic echo removal is assumed. The adapter must establish all
/// timing bounds independently; a temporarily empty FIFO or high line is
/// not proof of quiescence. Gaps=0 requires independent evidence.
///
/// Completion timestamps are conservative upper bounds on the last possible
/// transmitted bit, not FIFO-empty timestamps. Cancellation must prevent
/// any further queued transmission beyond that bound. Drain completion
/// means every upstream RX buffer has been drained through the requested
/// absolute delivery boundary (wire boundary plus L, added once by caller).
/// For a wire boundary of 100 and L=20, through is 120; the adapter must
/// not add L again. Completion requires reaching through and draining all
/// bytes associated with that wire window, including delayed upstream data.
/// Idle completion proves continuous
/// wire idle over the specified closed interval, not just a sampled level.
/// Implementations must reject unsupported proofs and incomplete evidence.
pub trait Uart {
    type Error;

    /// Fixed adapter timing and echo policy, when configured independently.
    /// Adapters without a fixed profile may return None. This is a purely
    /// logical query: no UART I/O, clock observation or hardware changes.
    fn configuration(&self) -> Option<(Timing, Echo)> {
        None
    }

    fn now(&mut self) -> Tick;
    fn arm_rx(&mut self) -> Result<(), Self::Error>;
    fn try_write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error>;
    fn try_read(&mut self, bytes: &mut [u8]) -> Result<usize, Self::Error>;
    /// Poll the independently classified echo stream for the current request.
    /// A default adapter cannot establish echo separation.
    fn try_echo(&mut self) -> Result<EchoEvent, Self::Error> {
        Ok(EchoEvent::Unavailable)
    }
    /// Opt-in alternative to independently classified echo. Starting after TX
    /// completion, collect every RX byte of the armed epoch in order, without
    /// discarding or classifying any byte. Poll with the same buffer and bounds.
    /// Complete proves continuous idle over [from, idle_through] and that all
    /// RX data through delivery_through has been captured, with no pending RX.
    /// Overflow, framing errors, missing evidence and unsupported modes must
    /// fail; the adapter must not silently truncate the transcript.
    fn try_transcript(
        &mut self,
        _from: Tick,
        _idle_through: Tick,
        _delivery_through: Tick,
        _bytes: &mut [u8],
    ) -> Result<TranscriptEvent, Self::Error> {
        Ok(TranscriptEvent::Unavailable)
    }
    fn try_tx_complete(&mut self) -> Result<Progress<Tick>, Self::Error>;
    fn try_cancel(&mut self) -> Result<Progress<Tick>, Self::Error>;
    /// Nominal completion: retain or report every unexpected byte, never purge.
    /// Empty proves that every upstream RX byte through the absolute delivery
    /// boundary has been accounted for and the RX stream is empty at the final
    /// observation. Byte may be reported before the boundary. This operation
    /// may close the armed epoch only on Empty. Unsupported proof fails closed.
    fn try_finish_rx(&mut self, _through: Tick) -> Result<TailEvent, Self::Error> {
        Ok(TailEvent::Unavailable)
    }
    /// Recovery only, after cancellation: discard residual bytes.
    fn try_drain(&mut self, through: Tick) -> Result<Progress<()>, Self::Error>;
    fn try_idle(&mut self, from: Tick, through: Tick) -> Result<Progress<()>, Self::Error>;
}

/// Echo policy is explicit and never inferred from received bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Echo {
    Absent,
    Present,
    /// Experimental full transcript under exclusive-master, intact-request,
    /// ordered RX and no unsolicited traffic assumptions. Not independent
    /// echo classification; compensating corruption is not excluded.
    Transcript,
}

/// Failure requires caller-controlled recovery. Partial side effects are
/// possible on every error; no implicit retry or transaction is performed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error<E> {
    Adapter(E),
    Deadline,
    PollBudget,
    ClockRegression,
    InvalidCount,
    InvalidTimestamp,
    InvalidInterval,
    EchoMismatch { expected: u8, received: u8 },
    EchoTruncated,
    EchoExtra(u8),
    EchoBoundaryUnavailable,
    UnexpectedRx(u8),
    RxBoundaryUnavailable,
    TranscriptUnavailable,
    TranscriptLength { expected: usize, received: usize },
}

/// Per-operation deadline and finite poll budget. A budget also bounds
/// execution if the adapter clock stalls; Pending never renews either limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limit {
    pub deadline: Tick,
    pub polls: u32,
}

#[derive(Clone, Copy)]
enum Clock {
    Fresh,
    Last(Tick),
    Failed,
}

impl Clock {
    fn observe<U: Uart>(&mut self, uart: &mut U) -> Result<Tick, Error<U::Error>> {
        if matches!(self, Self::Failed) {
            return Err(Error::ClockRegression);
        }
        let now = uart.now();
        if matches!(*self, Self::Last(last) if now < last) {
            *self = Self::Failed;
            return Err(Error::ClockRegression);
        }
        *self = Self::Last(now);
        Ok(now)
    }
}

struct Guard<'a> {
    limit: Limit,
    clock: &'a mut Clock,
    remaining: u32,
}

impl<'a> Guard<'a> {
    fn new<U: Uart>(
        uart: &mut U,
        clock: &'a mut Clock,
        limit: Limit,
    ) -> Result<Self, Error<U::Error>> {
        clock.observe(uart)?;
        Ok(Self {
            limit,
            clock,
            remaining: limit.polls,
        })
    }

    fn observe<U: Uart>(&mut self, uart: &mut U) -> Result<Tick, Error<U::Error>> {
        let now = self.clock.observe(uart)?;
        if now >= self.limit.deadline {
            return Err(Error::Deadline);
        }
        Ok(now)
    }

    fn before<U: Uart>(&mut self, uart: &mut U) -> Result<(), Error<U::Error>> {
        self.observe(uart)?;
        if self.remaining == 0 {
            return Err(Error::PollBudget);
        }
        self.remaining -= 1;
        Ok(())
    }
}

/// Exclusive owner of an adapter. No automatic bus recovery or retries.
pub struct Transport<U> {
    uart: U,
    clock: Clock,
}

impl<U: Uart> Transport<U> {
    pub const fn new(uart: U) -> Self {
        Self {
            uart,
            clock: Clock::Fresh,
        }
    }

    pub(crate) fn configuration(&self) -> Option<(Timing, Echo)> {
        self.uart.configuration()
    }

    pub fn into_inner(self) -> U {
        self.uart
    }

    /// Checked clock observation. A regression latches failure until external
    /// reinitialization with a new Transport; equal ticks are valid.
    pub fn now(&mut self) -> Result<Tick, Error<U::Error>> {
        self.clock.observe(&mut self.uart)
    }

    /// Arm receive before sending a request. Deadline is exclusive.
    pub fn arm_rx(&mut self, limit: Limit) -> Result<(), Error<U::Error>> {
        let mut guard = Guard::new(&mut self.uart, &mut self.clock, limit)?;
        guard.before(&mut self.uart)?;
        let result = self.uart.arm_rx();
        guard.observe(&mut self.uart)?;
        result.map_err(Error::Adapter)
    }

    /// Accept all bytes, without claiming physical TX completion.
    pub fn write_all(&mut self, bytes: &[u8], limit: Limit) -> Result<(), Error<U::Error>> {
        self.write_tracked(bytes, limit, &mut false)
    }

    /// Tracks whether a write call could have produced physical effects.
    /// A successful zero count proves no bytes accepted in that call;
    /// an adapter error or invalid count cannot establish absence of effects.
    pub(crate) fn write_tracked(
        &mut self,
        mut bytes: &[u8],
        limit: Limit,
        attempted: &mut bool,
    ) -> Result<(), Error<U::Error>> {
        let mut guard = Guard::new(&mut self.uart, &mut self.clock, limit)?;
        guard.observe(&mut self.uart)?;
        while !bytes.is_empty() {
            guard.before(&mut self.uart)?;
            let result = self.uart.try_write(bytes);
            if !matches!(&result, Ok(0)) {
                *attempted = true;
            }
            guard.observe(&mut self.uart)?;
            let count = result.map_err(Error::Adapter)?;
            if count > bytes.len() {
                return Err(Error::InvalidCount);
            }
            bytes = &bytes[count..];
        }
        Ok(())
    }

    /// Fill exactly the requested buffer, including across zero/short reads.
    /// On error the caller must treat the buffer as partially modified.
    pub fn read_exact(
        &mut self,
        mut bytes: &mut [u8],
        limit: Limit,
    ) -> Result<(), Error<U::Error>> {
        let mut guard = Guard::new(&mut self.uart, &mut self.clock, limit)?;
        guard.observe(&mut self.uart)?;
        while !bytes.is_empty() {
            guard.before(&mut self.uart)?;
            let result = self.uart.try_read(bytes);
            guard.observe(&mut self.uart)?;
            let count = result.map_err(Error::Adapter)?;
            if count > bytes.len() {
                return Err(Error::InvalidCount);
            }
            bytes = &mut bytes[count..];
        }
        Ok(())
    }

    /// Verify the independently classified echo and its terminating boundary.
    /// No ordinary RX reads are performed. The caller must arm a fresh RX
    /// epoch before sending one request and recover after any failure.
    pub fn verify_echo(
        &mut self,
        policy: Echo,
        expected: &[u8],
        limit: Limit,
    ) -> Result<(), Error<U::Error>> {
        if policy == Echo::Absent {
            let mut guard = Guard::new(&mut self.uart, &mut self.clock, limit)?;
            guard.observe(&mut self.uart)?;
            return Ok(());
        }
        if policy != Echo::Present {
            return Err(Error::TranscriptUnavailable);
        }
        let mut guard = Guard::new(&mut self.uart, &mut self.clock, limit)?;
        let mut remaining = expected;
        loop {
            guard.before(&mut self.uart)?;
            let result = self.uart.try_echo();
            guard.observe(&mut self.uart)?;
            match result.map_err(Error::Adapter)? {
                EchoEvent::Pending => {}
                EchoEvent::Unavailable => return Err(Error::EchoBoundaryUnavailable),
                EchoEvent::End if remaining.is_empty() => return Ok(()),
                EchoEvent::End => return Err(Error::EchoTruncated),
                EchoEvent::Byte(received) => {
                    let Some((&wanted, tail)) = remaining.split_first() else {
                        return Err(Error::EchoExtra(received));
                    };
                    if received != wanted {
                        return Err(Error::EchoMismatch {
                            expected: wanted,
                            received,
                        });
                    }
                    remaining = tail;
                }
            }
        }
    }

    /// Collect a complete transcript, including the idle and delivery guard.
    /// Verify its exact length and echo prefix before exposing response bytes.
    pub fn transcript(
        &mut self,
        request: &[u8],
        reply: &mut [u8],
        from: Tick,
        idle_through: Tick,
        delivery_through: Tick,
        limit: Limit,
    ) -> Result<(), Error<U::Error>> {
        if from > idle_through || idle_through > delivery_through {
            return Err(Error::InvalidInterval);
        }
        let expected = request
            .len()
            .checked_add(reply.len())
            .filter(|&n| n <= 12)
            .ok_or(Error::InvalidCount)?;
        let mut bytes = [0; 13];
        let mut guard = Guard::new(&mut self.uart, &mut self.clock, limit)?;
        loop {
            guard.before(&mut self.uart)?;
            let result = self
                .uart
                .try_transcript(from, idle_through, delivery_through, &mut bytes);
            let now = guard.observe(&mut self.uart)?;
            match result.map_err(Error::Adapter)? {
                TranscriptEvent::Pending => {}
                TranscriptEvent::Unavailable => return Err(Error::TranscriptUnavailable),
                TranscriptEvent::Complete(received) => {
                    if now < delivery_through {
                        return Err(Error::InvalidTimestamp);
                    }
                    if received > bytes.len() {
                        return Err(Error::InvalidCount);
                    }
                    if received != expected {
                        return Err(Error::TranscriptLength { expected, received });
                    }
                    for (&wanted, &received) in request.iter().zip(&bytes[..request.len()]) {
                        if received != wanted {
                            return Err(Error::EchoMismatch {
                                expected: wanted,
                                received,
                            });
                        }
                    }
                    reply.copy_from_slice(&bytes[request.len()..expected]);
                    return Ok(());
                }
            }
        }
    }

    fn poll<T>(
        &mut self,
        limit: Limit,
        mut operation: impl FnMut(&mut U) -> Result<Progress<T>, U::Error>,
    ) -> Result<(T, Tick), Error<U::Error>> {
        let mut guard = Guard::new(&mut self.uart, &mut self.clock, limit)?;
        loop {
            guard.before(&mut self.uart)?;
            let result = operation(&mut self.uart);
            let now = guard.observe(&mut self.uart)?;
            if let Progress::Complete(value) = result.map_err(Error::Adapter)? {
                return Ok((value, now));
            }
        }
    }

    /// Wait for independently established physical TX completion.
    pub fn tx_complete(&mut self, limit: Limit) -> Result<Tick, Error<U::Error>> {
        let (end, now) = self.poll(limit, U::try_tx_complete)?;
        if end > now {
            return Err(Error::InvalidTimestamp);
        }
        Ok(end)
    }

    /// Cancel queued transmission and obtain the last possible TX bit bound.
    pub fn cancel(&mut self, limit: Limit) -> Result<Tick, Error<U::Error>> {
        let (end, now) = self.poll(limit, U::try_cancel)?;
        if end > now {
            return Err(Error::InvalidTimestamp);
        }
        Ok(end)
    }

    /// Prove the nominal RX boundary without discarding unexpected data.
    pub fn finish_rx(&mut self, through: Tick, limit: Limit) -> Result<(), Error<U::Error>> {
        let mut guard = Guard::new(&mut self.uart, &mut self.clock, limit)?;
        loop {
            guard.before(&mut self.uart)?;
            let result = self.uart.try_finish_rx(through);
            let now = guard.observe(&mut self.uart)?;
            match result.map_err(Error::Adapter)? {
                TailEvent::Pending => {}
                TailEvent::Unavailable => return Err(Error::RxBoundaryUnavailable),
                TailEvent::Byte(byte) => return Err(Error::UnexpectedRx(byte)),
                TailEvent::Empty if now < through => return Err(Error::InvalidTimestamp),
                TailEvent::Empty => return Ok(()),
            }
        }
    }

    /// Recovery only: require full drainage through an absolute delivery boundary.
    /// The caller adds L once to the wire boundary; the adapter does not.
    pub fn drain(&mut self, through: Tick, limit: Limit) -> Result<(), Error<U::Error>> {
        let ((), now) = self.poll(limit, |uart| uart.try_drain(through))?;
        if now < through {
            return Err(Error::InvalidTimestamp);
        }
        Ok(())
    }

    /// Require proof of continuous wire idle, not merely a high sample.
    pub fn idle(&mut self, from: Tick, through: Tick, limit: Limit) -> Result<(), Error<U::Error>> {
        if from > through {
            return Err(Error::InvalidInterval);
        }
        let ((), now) = self.poll(limit, |uart| uart.try_idle(from, through))?;
        if now < through {
            return Err(Error::InvalidTimestamp);
        }
        Ok(())
    }
}
