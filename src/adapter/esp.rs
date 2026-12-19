//! Experimental ESP32-S3 UART adapter for esp-hal 1.1.1.
//!
//! The application supplies independently justified bounds and initial
//! quiescence. See docs/esp-integration.md. No motor pins are owned here.

use esp_hal::{
    gpio::{
        interconnect::{PeripheralInput, PeripheralOutput},
        Event, Flex, Input,
    },
    time::Instant,
    uart::{Config, ConfigError, Info, Instance, TxError, Uart as HalUart, UartInterrupt},
    Blocking,
};

pub use super::{
    probe_frame::ProbeFrame,
    rx::{RxError, RxFaults},
};

use super::{
    echo_capture::{snapshot_valid, Capture, Plan},
    request::{visibility_valid, Request},
    rx::{self, RxIo, RxResetIo},
    tx::{self, ProofError, State as TxState},
};
use crate::{
    bus::Budget,
    transport::{Echo, EchoEvent, Progress, TailEvent, Tick, Timing, TranscriptEvent, Uart},
};

#[cfg(feature = "uart-qualification")]
#[path = "qualification.rs"]
pub mod qualification;

/// All values are microseconds. The adapter has no qualified default bounds.
/// The application must establish these bounds for its exact hardware,
/// scheduler, clocks, interrupt ownership and UART configuration.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub timing: Timing,
    pub master_bit_min: Tick,
    pub slave_bit_min: Tick,
    /// Margin from observing a fresh TxDone to a guaranteed physical end.
    pub tx_guard: Tick,
    /// Upper bound on an echo snapshot, including scheduling interruptions.
    pub snapshot: Tick,
    /// GPIO synchronization, arming and timestamp uncertainty margin.
    pub gpio_guard: Tick,
}

#[derive(Debug)]
pub enum EspError {
    Bounds,
    State,
    Clock,
    InitializationBudget,
    Rx(RxError),
    Tx(TxError),
    StaleRx,
    StaleTxDone,
    StaleTx,
    TxUnproven,
    TxNotStopped,
    Configuration,
    PartialTx,
    IdleUnproven,
    InvalidRequest,
    TranscriptOverflow,
    EchoWindowMissed {
        tx_len: usize,
        now: Tick,
        cutoff: Tick,
        end: Option<Tick>,
    },
    EchoSnapshotInvalid {
        tx_len: usize,
        before: Tick,
        after: Tick,
        cutoff: Tick,
        snapshot: Tick,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Uninitialized,
    StartupFailed,
    RecoveryFailed,
    Quiet,
    Armed,
    Sending,
    Echo,
    Reading,
    Cancelled,
    Failed,
}

/// Owns the HAL UART and the register view of the same consumed instance.
///
/// The HAL retains configuration, pins and TX ownership. The instance
/// information is private and relies on the exactly pinned esp-hal 1.1.1.
/// Construct before motor enable; HAL startup can synchronize registers.
pub struct EspPort<'d> {
    hal: HalUart<'d, Blocking>,
    info: &'static Info,
    baud: u32,
}

impl<'d> EspPort<'d> {
    /// Configure fixed 8N1 with no flow control, using the existing HAL defaults.
    pub fn new(
        peripheral: impl Instance + 'd,
        baud: u32,
        tx: impl PeripheralOutput<'d>,
        rx: impl PeripheralInput<'d>,
    ) -> Result<Self, ConfigError> {
        let info = peripheral.info();
        let hal = HalUart::new(peripheral, Config::default().with_baudrate(baud))?
            .with_tx(tx)
            .with_rx(rx);
        Ok(Self { hal, info, baud })
    }

    /// Configured nominal baud, not a physical clock calibration.
    pub const fn baud(&self) -> u32 {
        self.baud
    }

    /// Bounded, non-consuming RX readiness check, including sticky faults.
    pub fn pending_rx(&self) -> Result<usize, RxError> {
        rx::pending(self)
    }

    /// Read at most one FIFO snapshot; on error the buffer is unpublishable.
    /// No error clearing, FIFO reset or synchronization wait.
    pub fn read_clean_snapshot(&mut self, buffer: &mut [u8]) -> Result<usize, RxError> {
        rx::read(self, buffer)
    }

    fn fixed_configuration(&self) -> bool {
        let regs = self.info.regs();
        let mem = regs.mem_conf().read();
        let conf0 = regs.conf0().read();
        let conf1 = regs.conf1().read();
        mem.rx_size().bits() == 1
            && mem.tx_size().bits() == 1
            && !conf1.dis_rx_dat_ovf().bit_is_set()
            && conf0.bit_num().bits() == 3
            && conf0.stop_bit_num().bits() == 1
            && !conf0.parity_en().bit_is_set()
            && !conf0.tx_flow_en().bit_is_set()
            && !conf1.rx_flow_en().bit_is_set()
            && !regs.flow_conf().read().sw_flow_con_en().bit_is_set()
            && regs.idle_conf().read().tx_idle_num().bits() == 0
    }

    fn tx_status(&self) -> tx::Status {
        tx::Status {
            done: self.info.regs().int_raw().read().tx_done().bit_is_set(),
            idle: self.tx_idle(),
        }
    }

    fn tx_idle(&self) -> bool {
        let regs = self.info.regs();
        regs.status().read().txfifo_cnt().bits() == 0
            && regs.fsm_status().read().st_utx_out().bits() == 0
    }
}

impl RxIo for EspPort<'_> {
    fn faults(&self) -> RxFaults {
        let raw = self.info.regs().int_raw().read();
        RxFaults {
            overflow: raw.rxfifo_ovf().bit_is_set(),
            framing: raw.frm_err().bit_is_set(),
            parity: raw.parity_err().bit_is_set(),
            glitch: raw.glitch_det().bit_is_set(),
            break_detected: raw.brk_det().bit_is_set(),
        }
    }

    fn count(&self) -> usize {
        usize::from(self.info.regs().status().read().rxfifo_cnt().bits())
    }

    fn pop(&mut self) -> u8 {
        self.info.regs().fifo().read().rxfifo_rd_byte().bits()
    }

    fn clear(&mut self, faults: RxFaults) {
        self.info.regs().int_clr().write(|w| {
            if faults.overflow {
                w.rxfifo_ovf().clear_bit_by_one();
            }
            if faults.framing {
                w.frm_err().clear_bit_by_one();
            }
            if faults.parity {
                w.parity_err().clear_bit_by_one();
            }
            if faults.glitch {
                w.glitch_det().clear_bit_by_one();
            }
            if faults.break_detected {
                w.brk_det().clear_bit_by_one();
            }
            w
        });
    }
}

impl RxResetIo for EspPort<'_> {
    fn update_pending(&self) -> bool {
        self.info.regs().id().read().reg_update().bit_is_set()
    }

    fn reset_asserted(&self) -> bool {
        self.info.regs().conf0().read().rxfifo_rst().bit_is_set()
    }

    fn set_rx_reset(&mut self, asserted: bool) {
        self.info
            .regs()
            .conf0()
            .modify(|_, w| w.rxfifo_rst().bit(asserted));
    }

    fn request_update(&mut self) {
        self.info
            .regs()
            .id()
            .modify(|_, w| w.reg_update().set_bit());
    }
}

/// Exclusive diagnostic owner for the historical inhibited raw UART probe.
/// Not a transport adapter: no arbitrary writes, recovery, RX flag clear,
/// or physical TX-completion claim. Loopback requires disconnected nodes.
pub struct EspProbe<'d> {
    port: EspPort<'d>,
}

impl<'d> EspProbe<'d> {
    pub const fn new(port: EspPort<'d>) -> Self {
        Self { port }
    }

    pub fn pending_rx(&self) -> Result<usize, RxError> {
        self.port.pending_rx()
    }

    pub fn read_clean_snapshot(&mut self, buffer: &mut [u8]) -> Result<usize, RxError> {
        self.port.read_clean_snapshot(buffer)
    }

    /// Legacy HAL readiness observation for the raw probe, not the C3 proof.
    pub fn write_ready(&self) -> bool {
        self.port.hal.write_ready()
    }

    pub fn clear_tx_done(&mut self) {
        self.port.hal.clear_interrupts(UartInterrupt::TxDone.into());
    }

    /// Raw historical completion observation, not physical completion proof.
    pub fn tx_done(&mut self) -> bool {
        self.port.hal.interrupts().contains(UartInterrupt::TxDone)
    }

    /// Submit only one of the four historical probe patterns. HAL TX behavior
    /// is unchanged; caller must inhibit motion and check write_ready first.
    pub fn submit(&mut self, frame: ProbeFrame) -> Result<usize, TxError> {
        if !self.write_ready() {
            return Ok(0);
        }
        self.port.hal.write(frame.bytes())
    }
}

/// Owns a blocking-mode UART and a separate, input-only PDN_UART monitor.
///
/// UART must be freshly configured for fixed 8N1 with no flow control or
/// other writers/readers/interrupt consumers. The monitor must be connected
/// directly to RX/PDN_UART, not to TX before its series resistor. No clock
/// changes or sleep are permitted while the adapter is in use.
///
/// This candidate is not yet a qualified physical implementation.
pub struct EspUart<'d> {
    port: EspPort<'d>,
    monitor: Flex<'d>,
    bounds: Bounds,
    rx_visibility_min: Tick,
    transcript: bool,
    transcript_len: usize,
    phase: Phase,
    tx: TxState,
    cutoff: Tick,
    echo: [u8; 9],
    echo_len: usize,
    echo_pos: usize,
    capture: Capture,
    capture_error: Option<EspError>,
    tx_len: usize,
    idle_interval: Option<(Tick, Tick)>,
    idle_armed: bool,
    recovery_faults: Option<RxFaults>,
    rx_reset: Option<rx::Reset>,
    #[cfg(feature = "uart-qualification")]
    qualification: Option<&'d qualification::Telemetry>,
}

impl<'d> EspUart<'d> {
    /// Requires external initial quiescence, exclusive ownership and
    /// independently justified bounds. Bus::new checks the supplied Timing
    /// and Echo::Present against this adapter's fixed profile.
    pub fn new(port: EspPort<'d>, monitor: Input<'d>, bounds: Bounds) -> Result<Self, EspError> {
        Self::new_with_rx_visibility_min(port, monitor, bounds, 0)
    }

    /// Opt in to an independently established lower bound (microseconds)
    /// from a reply start bit to its first byte becoming readable in RX FIFO.
    /// The receiver must expose no reply data before this bound, including
    /// any early/error publication in the supported envelope. It is not a
    /// wire turnaround assumption and must not be inferred from byte count.
    /// Zero retains the original wire-start cutoff. Nonzero is experimental
    /// until qualified for the exact UART hardware, framing and clock.
    pub fn new_with_rx_visibility_min(
        port: EspPort<'d>,
        monitor: Input<'d>,
        bounds: Bounds,
        rx_visibility_min: Tick,
    ) -> Result<Self, EspError> {
        if !port.fixed_configuration() {
            return Err(EspError::Configuration);
        }
        if !tx::nominal_baud_valid(port.baud(), bounds.master_bit_min, bounds.timing.bit)
            || bounds.master_bit_min == 0
            || bounds.slave_bit_min == 0
            || bounds.master_bit_min > bounds.timing.bit
            || bounds.slave_bit_min > bounds.timing.bit
            || bounds.tx_guard == 0
            || bounds.snapshot == 0
            || bounds.gpio_guard == 0
            || bounds.timing.delivery == 0
            || bounds.timing.recovery_window().is_none()
            || !visibility_valid(bounds.master_bit_min, rx_visibility_min)
        {
            return Err(EspError::Bounds);
        }
        Ok(Self {
            port,
            monitor: monitor.into_flex(),
            bounds,
            rx_visibility_min,
            transcript: false,
            transcript_len: 0,
            phase: Phase::Uninitialized,
            tx: TxState::Idle(None),
            cutoff: 0,
            echo: [0; 9],
            echo_len: 0,
            echo_pos: 0,
            capture: Capture::Collecting,
            capture_error: None,
            tx_len: 0,
            idle_interval: None,
            idle_armed: false,
            recovery_faults: None,
            rx_reset: None,
            #[cfg(feature = "uart-qualification")]
            qualification: None,
        })
    }

    /// Experimental complete raw RX transcript, without a narrow echo
    /// snapshot. Use only with Echo::Transcript and the same Timing.
    pub fn new_with_transcript(
        port: EspPort<'d>,
        monitor: Input<'d>,
        bounds: Bounds,
    ) -> Result<Self, EspError> {
        let mut adapter = Self::new(port, monitor, bounds)?;
        adapter.transcript = true;
        Ok(adapter)
    }

    /// Normalize pre-epoch RX once, while motors are inhibited and external
    /// power/quiescence prerequisites hold. Uses the caller's existing budget.
    /// Failure leaves the adapter unusable until external reinitialization.
    pub fn initialize_rx(&mut self, budget: Budget) -> Result<RxFaults, EspError> {
        if self.phase != Phase::Uninitialized {
            return Err(EspError::State);
        }
        self.phase = Phase::StartupFailed;
        if !self.port.tx_idle() {
            return Err(EspError::State);
        }
        self.monitor.unlisten();
        self.monitor.clear_interrupt();
        self.monitor.listen(Event::AnyEdge);
        if self.activity() {
            return Err(EspError::IdleUnproven);
        }
        self.recovery_faults = Some(self.port.faults());
        let start = Self::clock();
        let through = Self::add(
            Self::add(start, self.bounds.gpio_guard)?,
            self.bounds
                .timing
                .recovery_window()
                .ok_or(EspError::Bounds)?,
        )?;
        let mut last = start;
        for _ in 0..budget.stage_polls.min(budget.total_polls) {
            let now = Self::clock();
            if now < last {
                return Err(EspError::Clock);
            }
            if now >= budget.deadline {
                return Err(EspError::InitializationBudget);
            }
            last = now;
            if self.activity() || !self.port.tx_idle() {
                return Err(EspError::IdleUnproven);
            }
            if now < through {
                continue;
            }
            if self.drain_quiet()? == Progress::Complete(()) {
                let end = Self::clock();
                if end < now {
                    return Err(EspError::Clock);
                }
                if end >= budget.deadline {
                    return Err(EspError::InitializationBudget);
                }
                let faults = self.recovery_faults.ok_or(EspError::State)?;
                self.reset_idle();
                self.phase = Phase::Quiet;
                return Ok(faults);
            }
        }
        Err(EspError::InitializationBudget)
    }

    /// Most recently recorded cancelled/startup RX fault set, before W1C.
    pub const fn recovery_faults(&self) -> Option<RxFaults> {
        self.recovery_faults
    }

    fn drain_quiet(&mut self) -> Result<Progress<()>, EspError> {
        if self.activity() || !self.port.tx_idle() {
            return Err(EspError::IdleUnproven);
        }
        let faults = match self.recovery_faults {
            Some(faults) => faults,
            None => {
                let faults = self.port.faults();
                self.recovery_faults = Some(faults);
                faults
            }
        };
        if let Some(reset) = &mut self.rx_reset {
            let window = self
                .bounds
                .timing
                .recovery_window()
                .ok_or(EspError::Bounds)?;
            #[cfg(feature = "uart-qualification")]
            let previous = *reset;
            let complete = reset
                .poll(&mut self.port, faults, Self::clock(), window)
                .map_err(EspError::Rx)?;
            #[cfg(feature = "uart-qualification")]
            if let Some(q) = self.qualification.filter(|q| {
                q.tracing_overflow()
                    && matches!(previous, rx::Reset::WaitRelease)
                    && matches!(*reset, rx::Reset::Released)
            }) {
                q.record_reset(self.port.qualification_snapshot());
            }
            if self.activity() || !self.port.tx_idle() {
                return Err(EspError::IdleUnproven);
            }
            if !complete {
                return Ok(Progress::Pending);
            }
            self.rx_reset = None;
            return Ok(Progress::Complete(()));
        }
        #[cfg(feature = "uart-qualification")]
        if let Some(q) = self
            .qualification
            .filter(|q| faults.overflow && q.tracing_overflow())
        {
            q.record_before_drain(self.port.qualification_snapshot());
        }
        let count = rx::discard(&mut self.port, faults).map_err(EspError::Rx)?;
        if self.activity() || !self.port.tx_idle() {
            return Err(EspError::IdleUnproven);
        }
        if count != 0 {
            return Ok(Progress::Pending);
        }
        if faults.overflow {
            #[cfg(feature = "uart-qualification")]
            if let Some(q) = self.qualification.filter(|q| q.tracing_overflow()) {
                q.record_drained(self.port.qualification_snapshot());
            }
            self.rx_reset = Some(rx::Reset::Check);
            return Ok(Progress::Pending);
        }
        rx::close(&mut self.port, faults).map_err(EspError::Rx)?;
        if self.activity() || !self.port.tx_idle() {
            return Err(EspError::IdleUnproven);
        }
        Ok(Progress::Complete(()))
    }

    pub const fn timing(&self) -> Timing {
        self.bounds.timing
    }

    fn clock() -> Tick {
        Instant::now().duration_since_epoch().as_micros()
    }

    fn add(a: Tick, b: Tick) -> Result<Tick, EspError> {
        a.checked_add(b).ok_or(EspError::Clock)
    }

    fn activity(&self) -> bool {
        !self.monitor.is_high() || self.monitor.is_interrupt_set() || !self.monitor.is_listening()
    }

    fn proof_error(error: ProofError) -> EspError {
        match error {
            ProofError::State => EspError::State,
            ProofError::Clock => EspError::Clock,
            ProofError::Unproven => EspError::TxUnproven,
            ProofError::NotStopped => EspError::TxNotStopped,
        }
    }

    fn poll_end(&mut self) -> Result<Progress<Tick>, EspError> {
        let before = Self::clock();
        let status = self.port.tx_status();
        let after = Self::clock();
        let result = self
            .tx
            .nominal(before, after, status, self.bounds.tx_guard)
            .map_err(Self::proof_error);
        #[cfg(feature = "uart-qualification")]
        if let Some(q) = self.qualification {
            q.nominal(before, after, status, &result);
        }
        result
    }

    // Capture while TX is in progress, then take the final snapshot in the
    // same polling stage that observes physical TX completion. No echo is
    // published until the final delivery boundary is established.
    fn poll_capture(&mut self) -> Result<(), EspError> {
        if self.capture != Capture::Collecting {
            return Ok(());
        }
        let ready = self.port.pending_rx().map_err(EspError::Rx)? != 0;
        let before = Self::clock();
        let plan = self
            .capture
            .plan(
                before,
                self.tx.end(),
                self.bounds.timing.delivery,
                self.cutoff,
                self.bounds.snapshot,
                ready,
            )
            .ok_or(EspError::Clock)?;
        match plan {
            Plan::Wait => return Ok(()),
            Plan::Missed => {
                self.capture = Capture::Unavailable;
                self.capture_error = Some(EspError::EchoWindowMissed {
                    tx_len: self.tx_len,
                    now: before,
                    cutoff: self.cutoff,
                    end: self.tx.end(),
                });
                return Ok(());
            }
            Plan::Collect | Plan::Finalize => {}
        }

        // Even a full staging buffer is retained until finalization. A
        // ninth classified byte is an extra echo, not a valid boundary.
        let count = self
            .port
            .read_clean_snapshot(&mut self.echo[self.echo_len..])
            .map_err(EspError::Rx)?;
        let after = Self::clock();
        self.echo_len += count;
        if !snapshot_valid(before, after, self.cutoff, self.bounds.snapshot) {
            self.capture = Capture::Unavailable;
            self.capture_error = Some(EspError::EchoSnapshotInvalid {
                tx_len: self.tx_len,
                before,
                after,
                cutoff: self.cutoff,
                snapshot: self.bounds.snapshot,
            });
        } else if plan == Plan::Finalize {
            self.capture = Capture::Complete;
        }
        Ok(())
    }

    fn reset_idle(&mut self) {
        self.monitor.unlisten();
        self.idle_interval = None;
        self.idle_armed = false;
    }

    fn arm_idle(&mut self, from: Tick) -> Result<(), EspError> {
        if Self::add(Self::clock(), self.bounds.gpio_guard)? >= from {
            return Err(EspError::IdleUnproven);
        }
        self.monitor.unlisten();
        self.monitor.clear_interrupt();
        self.monitor.listen(Event::AnyEdge);
        if Self::add(Self::clock(), self.bounds.gpio_guard)? >= from {
            return Err(EspError::IdleUnproven);
        }
        self.idle_armed = !self.activity();
        Ok(())
    }
}

impl Uart for EspUart<'_> {
    type Error = EspError;

    fn configuration(&self) -> Option<(Timing, Echo)> {
        let echo = if self.transcript {
            Echo::Transcript
        } else {
            Echo::Present
        };
        Some((self.bounds.timing, echo))
    }

    fn now(&mut self) -> Tick {
        Self::clock()
    }

    fn arm_rx(&mut self) -> Result<(), Self::Error> {
        if self.phase != Phase::Quiet || !self.tx.is_idle() {
            return Err(EspError::State);
        }
        if self.port.pending_rx().map_err(EspError::Rx)? != 0 || !self.monitor.is_high() {
            self.phase = Phase::Failed;
            return Err(EspError::StaleRx);
        }
        self.tx = TxState::Idle(None);
        self.echo_len = 0;
        self.echo_pos = 0;
        self.transcript_len = 0;
        self.capture = Capture::Collecting;
        self.capture_error = None;
        self.tx_len = 0;
        self.phase = Phase::Armed;
        Ok(())
    }

    fn try_write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
        if self.phase != Phase::Armed {
            return Err(EspError::State);
        }
        let request = Request::parse(bytes).ok_or(EspError::InvalidRequest)?;
        if !self.tx.is_idle() || !self.port.tx_idle() {
            self.tx = TxState::Irrecoverable;
            self.phase = Phase::Failed;
            return Err(EspError::StaleTx);
        }
        #[cfg(feature = "uart-qualification")]
        let previous = self.qualification.map(|_| self.port.tx_status());
        self.port.hal.clear_interrupts(UartInterrupt::TxDone.into());
        let status = self.port.tx_status();
        #[cfg(feature = "uart-qualification")]
        if let (Some(q), Some(previous)) = (self.qualification, previous) {
            q.preflight(previous, status);
        }
        if !status.idle {
            self.tx = TxState::Irrecoverable;
            self.phase = Phase::Failed;
            return Err(EspError::StaleTx);
        }
        if status.done {
            self.phase = Phase::Failed;
            return Err(EspError::StaleTxDone);
        }
        if !self.transcript {
            self.cutoff = request
                .cutoff(
                    Self::clock(),
                    self.bounds.timing,
                    self.bounds.master_bit_min,
                    self.bounds.slave_bit_min,
                    self.rx_visibility_min,
                )
                .ok_or(EspError::Clock)?;
        }
        self.tx_len = bytes.len();
        // Empty FIFO, one owner, one write of the entire request. Under the
        // fixed configuration, HAL's full-FIFO wait cannot be entered.
        self.tx.begin().map_err(Self::proof_error)?;
        self.phase = Phase::Sending;
        #[cfg(feature = "uart-qualification")]
        let delay = self.qualification.is_some_and(|q| q.take_delay(bytes));
        let start = Self::clock();
        let result = self.port.hal.write(bytes);
        #[cfg(feature = "uart-qualification")]
        let delay_result = if delay {
            qualification::wait_checked(60)
        } else {
            Ok(())
        };
        let finish = Self::clock();
        #[cfg(feature = "uart-qualification")]
        if let Some(q) = self.qualification {
            q.submission(bytes, start, finish, result.as_ref().ok().copied(), delay);
        }
        #[cfg(feature = "uart-qualification")]
        if let Err(error) = delay_result {
            self.phase = Phase::Failed;
            return Err(error);
        }
        let proven = match self.tx.record(
            start,
            finish,
            bytes.len(),
            result.as_ref().ok().copied(),
            self.bounds.master_bit_min,
        ) {
            Ok(proven) => proven,
            Err(error) => {
                self.phase = Phase::Failed;
                return Err(Self::proof_error(error));
            }
        };
        match result {
            Ok(n) if n == bytes.len() && proven => Ok(n),
            Ok(n) if n == bytes.len() => {
                self.phase = Phase::Failed;
                Err(EspError::TxUnproven)
            }
            Ok(_) => {
                self.phase = Phase::Failed;
                Err(EspError::PartialTx)
            }
            Err(error) => {
                self.phase = Phase::Failed;
                Err(EspError::Tx(error))
            }
        }
    }

    fn try_tx_complete(&mut self) -> Result<Progress<Tick>, Self::Error> {
        if self.phase != Phase::Sending {
            return Err(EspError::State);
        }
        if self.transcript {
            let _ = self.port.pending_rx().map_err(EspError::Rx)?;
        }
        let result = self.poll_end()?;
        if self.transcript {
            if matches!(result, Progress::Complete(_)) {
                self.phase = Phase::Reading;
            }
            return Ok(result);
        }
        self.poll_capture()?;
        if matches!(result, Progress::Complete(_)) && self.capture != Capture::Collecting {
            self.phase = Phase::Echo;
            Ok(result)
        } else {
            Ok(Progress::Pending)
        }
    }

    fn try_echo(&mut self) -> Result<EchoEvent, Self::Error> {
        if self.phase == Phase::Failed {
            return Ok(EchoEvent::Unavailable);
        }
        if self.phase != Phase::Echo {
            return Err(EspError::State);
        }
        let _ = self.port.pending_rx().map_err(EspError::Rx)?;
        if self.capture != Capture::Complete {
            self.phase = Phase::Failed;
            if let Some(error) = self.capture_error.take() {
                return Err(error);
            }
            return Ok(EchoEvent::Unavailable);
        }
        if self.echo_pos < self.echo_len {
            let byte = self.echo[self.echo_pos];
            self.echo_pos += 1;
            return Ok(EchoEvent::Byte(byte));
        }
        // A ninth byte is an extra echo, not a valid complete frame.
        // Transport will already have rejected it before reaching End.
        if self.echo_len == self.echo.len() {
            self.phase = Phase::Failed;
            return Ok(EchoEvent::Unavailable);
        }
        self.phase = Phase::Reading;
        Ok(EchoEvent::End)
    }

    fn try_transcript(
        &mut self,
        from: Tick,
        idle_through: Tick,
        delivery_through: Tick,
        bytes: &mut [u8],
    ) -> Result<TranscriptEvent, Self::Error> {
        if !self.transcript {
            return Ok(TranscriptEvent::Unavailable);
        }
        if self.phase != Phase::Reading
            || !self.tx.is_idle()
            || from > idle_through
            || idle_through > delivery_through
            || bytes.len() != 13
        {
            return Err(EspError::State);
        }
        // Arm the independent edge latch before the idle interval. Rearm
        // during the response only; activity in the idle interval fails.
        let idle = self.try_idle(from, idle_through)?;
        let reached = Self::clock() >= delivery_through;
        let count = self
            .port
            .read_clean_snapshot(&mut bytes[self.transcript_len..])
            .map_err(EspError::Rx)?;
        self.transcript_len += count;
        if self.transcript_len >= bytes.len() {
            self.phase = Phase::Failed;
            return Err(EspError::TranscriptOverflow);
        }
        if count != 0 || !reached || idle != Progress::Complete(()) {
            return Ok(TranscriptEvent::Pending);
        }
        // Empty observation after the absolute delivery boundary, with
        // every preceding byte retained. Do not silently drain a tail.
        let len = self.transcript_len;
        #[cfg(feature = "uart-qualification")]
        if let Some(q) = self.qualification.filter(|q| q.tracing_overflow()) {
            q.record_transcript(bytes, len);
        }
        if self.activity() {
            return Err(EspError::IdleUnproven);
        }
        self.reset_idle();
        self.transcript_len = 0;
        self.phase = Phase::Quiet;
        Ok(TranscriptEvent::Complete(len))
    }

    fn try_read(&mut self, bytes: &mut [u8]) -> Result<usize, Self::Error> {
        if self.phase != Phase::Reading || self.transcript {
            return Err(EspError::State);
        }
        let len = bytes.len().min(128);
        self.port
            .read_clean_snapshot(&mut bytes[..len])
            .map_err(EspError::Rx)
    }

    fn try_cancel(&mut self) -> Result<Progress<Tick>, Self::Error> {
        // No new bytes may be queued. Complete any accepted prefix, bounded
        // by the transport's polling allowance; no blocking HAL flush.
        if matches!(
            self.phase,
            Phase::Uninitialized | Phase::StartupFailed | Phase::RecoveryFailed
        ) {
            return Err(EspError::State);
        }
        if self.rx_reset.is_some() {
            self.phase = Phase::RecoveryFailed;
            return Err(EspError::State);
        }
        if self.phase != Phase::Cancelled {
            self.reset_idle();
            self.recovery_faults = None;
            self.phase = Phase::Cancelled;
        }
        let before = Self::clock();
        let status = self.port.tx_status();
        let after = Self::clock();
        // Always use the independent drain bound for a live or unproven
        // submission. The returned timestamp anchors a new recovery interval.
        let result = self.tx.cancel(
            before,
            after,
            status,
            self.bounds.timing.bit,
            self.bounds.tx_guard,
        );
        #[cfg(feature = "uart-qualification")]
        if let Some(q) = self.qualification {
            q.cancel(before, after, status, &result);
        }
        match result {
            Ok(progress) => Ok(progress),
            Err(error) => {
                self.phase = Phase::RecoveryFailed;
                Err(Self::proof_error(error))
            }
        }
    }

    fn try_idle(&mut self, from: Tick, through: Tick) -> Result<Progress<()>, Self::Error> {
        if !matches!(self.phase, Phase::Reading | Phase::Cancelled)
            || !self.tx.is_idle()
            || from > through
            || self.rx_reset.is_some()
        {
            return Err(EspError::State);
        }
        if self.idle_interval != Some((from, through)) {
            self.reset_idle();
            self.idle_interval = Some((from, through));
        }
        if !self.idle_armed || self.activity() {
            // Rearming is allowed only with provably enough time before from.
            self.arm_idle(from)?;
            return Ok(Progress::Pending);
        }
        if Self::clock() < Self::add(through, self.bounds.gpio_guard)? {
            return Ok(Progress::Pending);
        }
        if self.activity() {
            return Err(EspError::IdleUnproven);
        }
        Ok(Progress::Complete(()))
    }

    fn try_finish_rx(&mut self, through: Tick) -> Result<TailEvent, Self::Error> {
        if self.phase != Phase::Reading || !self.tx.is_idle() || self.transcript {
            return Err(EspError::State);
        }
        let reached = Self::clock() >= through;
        let mut tail = [0; 1];
        let count = self
            .port
            .read_clean_snapshot(&mut tail)
            .map_err(EspError::Rx)?;
        if count != 0 {
            self.phase = Phase::Failed;
            return Ok(TailEvent::Byte(tail[0]));
        }
        if !reached {
            return Ok(TailEvent::Pending);
        }
        if self.activity() {
            return Err(EspError::IdleUnproven);
        }
        self.reset_idle();
        self.phase = Phase::Quiet;
        Ok(TailEvent::Empty)
    }

    fn try_drain(&mut self, through: Tick) -> Result<Progress<()>, Self::Error> {
        if self.phase != Phase::Cancelled || !self.tx.is_idle() {
            return Err(EspError::State);
        }
        let (_, idle_through) = self.idle_interval.ok_or(EspError::IdleUnproven)?;
        if !self.idle_armed || self.activity() {
            return Err(EspError::IdleUnproven);
        }
        let ready = rx::drain_ready(
            Self::clock(),
            idle_through,
            self.bounds.timing.delivery,
            self.bounds.gpio_guard,
            through,
        )
        .map_err(|error| match error {
            rx::DrainBoundaryError::State => EspError::State,
            rx::DrainBoundaryError::Clock => EspError::Clock,
        })?;
        if !ready {
            return Ok(Progress::Pending);
        }
        match self.drain_quiet() {
            Ok(Progress::Complete(())) => {}
            Ok(Progress::Pending) => return Ok(Progress::Pending),
            Err(error) => {
                self.phase = Phase::RecoveryFailed;
                return Err(error);
            }
        }
        self.reset_idle();
        self.echo_len = 0;
        self.echo_pos = 0;
        self.capture = Capture::Collecting;
        self.capture_error = None;
        self.tx_len = 0;
        self.phase = Phase::Quiet;
        Ok(Progress::Complete(()))
    }
}
