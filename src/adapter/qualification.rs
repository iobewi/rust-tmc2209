//! Opt-in inhibited qualification only. No raw handle or arbitrary TX API.
use core::cell::{Cell, RefCell};

use super::{tx, EspError, EspPort, EspUart, Phase, RxFaults, RxIo};
use crate::{
    bus::Budget,
    transport::{Progress, Tick},
};

#[path = "qualification_model.rs"]
mod model;
pub use model::Histogram;
use model::{DelayGate, OVERFLOW_BATCHES, OVERFLOW_FRAME};

#[derive(Clone, Copy, Debug)]
pub struct Observation {
    pub before: Tick,
    pub after: Tick,
    pub done: bool,
    pub idle: bool,
    pub complete: Option<Tick>,
    pub error: bool,
}

impl Observation {
    fn new(
        before: Tick,
        after: Tick,
        status: tx::Status,
        complete: Option<Tick>,
        error: bool,
    ) -> Self {
        Self {
            before,
            after,
            done: status.done,
            idle: status.idle,
            complete,
            error,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DelayRecord {
    pub start: Tick,
    pub finish: Tick,
    pub accepted: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub reads: Histogram,
    pub writes: Histogram,
    pub target_calls: u32,
    pub bootstrap_calls: [u32; 2],
    pub other_writes: u32,
    pub delayed: Option<DelayRecord>,
    pub preflight_count: u32,
    pub preflight_previous_done: u32,
    pub preflight_clean: u32,
    pub nominal_completions: u32,
    pub nominal_first_done: Option<Observation>,
    pub nominal_last: Option<Observation>,
    pub cancel_first: Option<Observation>,
    pub cancel_last: Option<Observation>,
    pub cancel_polls: u32,
}

impl Report {
    const fn new() -> Self {
        Self {
            reads: Histogram::new(),
            writes: Histogram::new(),
            target_calls: 0,
            bootstrap_calls: [0; 2],
            other_writes: 0,
            delayed: None,
            preflight_count: 0,
            preflight_previous_done: 0,
            preflight_clean: 0,
            nominal_completions: 0,
            nominal_first_done: None,
            nominal_last: None,
            cancel_first: None,
            cancel_last: None,
            cancel_polls: 0,
        }
    }
}

/// Raw register evidence; offsets are decoded offline against the pinned PAC.
#[derive(Clone, Copy, Debug)]
pub struct RxSnapshot {
    pub count: usize,
    pub faults: RxFaults,
    pub mem_rx_status: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Transcript {
    pub len: usize,
    pub bytes: [u8; 13],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OverflowTrace {
    pub before_drain: Option<RxSnapshot>,
    pub drained: Option<RxSnapshot>,
    pub reset: Option<RxSnapshot>,
    pub transcript: Option<Transcript>,
}

/// Single-threaded bounded telemetry. No logging or borrowed raw registers.
pub struct Telemetry {
    report: RefCell<Report>,
    delay: Cell<DelayGate>,
    overflow_trace: Cell<Option<OverflowTrace>>,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl Telemetry {
    pub const fn new() -> Self {
        Self {
            report: RefCell::new(Report::new()),
            delay: Cell::new(DelayGate::Disarmed),
            overflow_trace: Cell::new(None),
        }
    }

    /// Take and reset statistics only between transactions.
    pub fn take(&self) -> Report {
        self.report.replace(Report::new())
    }

    /// Separate overflow image only; no register reads or capture otherwise.
    pub fn enable_overflow_trace(&self) {
        self.overflow_trace.set(Some(OverflowTrace::default()));
    }

    pub fn overflow_trace(&self) -> Option<OverflowTrace> {
        self.overflow_trace.get()
    }

    pub(super) fn tracing_overflow(&self) -> bool {
        self.overflow_trace.get().is_some()
    }

    pub(super) fn record_before_drain(&self, snapshot: RxSnapshot) {
        if let Some(mut trace) = self
            .overflow_trace
            .get()
            .filter(|trace| trace.before_drain.is_none())
        {
            trace.before_drain = Some(snapshot);
            self.overflow_trace.set(Some(trace));
        }
    }

    pub(super) fn record_drained(&self, snapshot: RxSnapshot) {
        if let Some(mut trace) = self.overflow_trace.get() {
            trace.drained = Some(snapshot);
            self.overflow_trace.set(Some(trace));
        }
    }

    pub(super) fn record_reset(&self, snapshot: RxSnapshot) {
        if let Some(mut trace) = self.overflow_trace.get() {
            trace.reset = Some(snapshot);
            self.overflow_trace.set(Some(trace));
        }
    }

    pub(super) fn record_transcript(&self, bytes: &[u8], len: usize) {
        if let Some(mut trace) = self.overflow_trace.get() {
            let mut captured = [0; 13];
            captured[..len].copy_from_slice(&bytes[..len]);
            trace.transcript = Some(Transcript {
                len,
                bytes: captured,
            });
            self.overflow_trace.set(Some(trace));
        }
    }

    pub fn clear_transcript_trace(&self) {
        if let Some(mut trace) = self.overflow_trace.get() {
            trace.transcript = None;
            self.overflow_trace.set(Some(trace));
        }
    }

    /// Once only, the next node 0 VACTUAL=0 write delays F, not the HAL call.
    pub fn arm_delayed_zero(&self) -> bool {
        let mut gate = self.delay.get();
        let armed = gate.arm();
        self.delay.set(gate);
        armed
    }

    pub(super) fn take_delay(&self, bytes: &[u8]) -> bool {
        let mut gate = self.delay.get();
        let selected = gate.take(bytes);
        self.delay.set(gate);
        selected
    }

    pub(super) fn submission(
        &self,
        bytes: &[u8],
        start: Tick,
        finish: Tick,
        accepted: Option<usize>,
        delay: bool,
    ) {
        let mut r = self.report.borrow_mut();
        let histogram = if bytes.len() == 4 {
            &mut r.reads
        } else {
            &mut r.writes
        };
        histogram.observe(start, finish, accepted == Some(bytes.len()));
        r.nominal_first_done = None;
        if DelayGate::target(bytes) {
            r.target_calls += 1;
        } else if let [5, node @ 0..=1, 0x83, 0, 0, 2, 0, _] = bytes {
            r.bootstrap_calls[usize::from(*node)] += 1;
        } else if bytes.len() == 8 {
            r.other_writes += 1;
        }
        if delay {
            r.delayed = Some(DelayRecord {
                start,
                finish,
                accepted,
            });
        }
    }

    pub(super) fn preflight(&self, previous: tx::Status, current: tx::Status) {
        let mut r = self.report.borrow_mut();
        r.preflight_count += 1;
        if previous.done {
            r.preflight_previous_done += 1;
        }
        if current.idle && !current.done {
            r.preflight_clean += 1;
        }
    }

    pub(super) fn nominal(
        &self,
        before: Tick,
        after: Tick,
        status: tx::Status,
        result: &Result<Progress<Tick>, EspError>,
    ) {
        let mut r = self.report.borrow_mut();
        let complete = match result {
            Ok(Progress::Complete(end)) => Some(*end),
            _ => None,
        };
        let observed = Observation::new(before, after, status, complete, result.is_err());
        if status.done && r.nominal_first_done.is_none() {
            r.nominal_first_done = Some(observed);
        }
        if complete.is_some() {
            r.nominal_completions += 1;
        }
        r.nominal_last = Some(observed);
    }

    pub(super) fn cancel(
        &self,
        before: Tick,
        after: Tick,
        status: tx::Status,
        result: &Result<Progress<Tick>, tx::ProofError>,
    ) {
        let mut r = self.report.borrow_mut();
        let complete = match result {
            Ok(Progress::Complete(end)) => Some(*end),
            _ => None,
        };
        let observed = Observation::new(before, after, status, complete, result.is_err());
        if r.cancel_first.is_none() {
            r.cancel_first = Some(observed);
        }
        r.cancel_last = Some(observed);
        r.cancel_polls += 1;
    }
}

pub(super) fn wait_checked(duration: Tick) -> Result<(), EspError> {
    let mut last = EspUart::clock();
    let deadline = last.checked_add(duration).ok_or(EspError::Clock)?;
    for _ in 0..200_000 {
        let now = EspUart::clock();
        if now < last {
            return Err(EspError::Clock);
        }
        if now >= deadline {
            return Ok(());
        }
        last = now;
    }
    Err(EspError::Clock)
}

#[derive(Clone, Copy, Debug)]
pub struct Readback {
    pub baud: u32,
    pub fixed: bool,
    pub mem_conf: u32,
    pub conf0: u32,
    pub conf1: u32,
    pub flow_conf: u32,
    pub idle_conf: u32,
    pub clkdiv: u32,
    pub clk_conf: u32,
}

impl EspPort<'_> {
    /// Raw read-only register data, for independent offline field decoding.
    pub fn qualification_readback(&self) -> Readback {
        let regs = self.info.regs();
        Readback {
            baud: self.baud(),
            fixed: self.fixed_configuration(),
            mem_conf: regs.mem_conf().read().bits(),
            conf0: regs.conf0().read().bits(),
            conf1: regs.conf1().read().bits(),
            flow_conf: regs.flow_conf().read().bits(),
            idle_conf: regs.idle_conf().read().bits(),
            clkdiv: regs.clkdiv().read().bits(),
            clk_conf: regs.clk_conf().read().bits(),
        }
    }

    pub fn qualification_rx(&self) -> (usize, RxFaults) {
        (self.count(), self.faults())
    }

    pub(super) fn qualification_snapshot(&self) -> RxSnapshot {
        RxSnapshot {
            count: self.count(),
            faults: self.faults(),
            mem_rx_status: self.info.regs().mem_rx_status().read().bits(),
        }
    }
}

impl<'d> EspUart<'d> {
    pub fn attach_qualification(&mut self, telemetry: &'d Telemetry) -> Result<(), EspError> {
        if self.phase != Phase::Uninitialized || self.port.baud() != 230_400 {
            return Err(EspError::State);
        }
        self.qualification = Some(telemetry);
        Ok(())
    }

    /// Fixed 34 IOIN read requests to independently confirmed absent node 2.
    /// Never reads RX or clears RX flags. Qualification only; no retries.
    /// Each batch uses the same TX proof state and conservative drain bound.
    /// The caller must next run Transport::cancel/idle/drain, never normalize.
    pub fn qualification_overflow(
        &mut self,
        budget: Budget,
    ) -> Result<(usize, RxFaults), EspError> {
        if self.qualification.is_none()
            || self.phase != Phase::Quiet
            || self.port.pending_rx().map_err(EspError::Rx)? != 0
            || !self.monitor.is_high()
        {
            return Err(EspError::State);
        }
        self.reset_idle();
        self.phase = Phase::Failed;
        let mut remaining = budget.total_polls;
        let mut previous = Self::clock();
        let gap = self
            .bounds
            .timing
            .recovery_window()
            .ok_or(EspError::Clock)?;
        for _ in 0..OVERFLOW_BATCHES {
            if !self.tx.is_idle() || !self.port.tx_idle() || Self::clock() >= budget.deadline {
                return Err(EspError::StaleTx);
            }
            self.port
                .hal
                .clear_interrupts(super::UartInterrupt::TxDone.into());
            let status = self.port.tx_status();
            if status.done || !status.idle {
                return Err(EspError::StaleTxDone);
            }
            self.tx.begin().map_err(Self::proof_error)?;
            let start = Self::clock();
            if start < previous || start >= budget.deadline {
                return Err(EspError::Clock);
            }
            let result = self.port.hal.write(&OVERFLOW_FRAME);
            let finish = Self::clock();
            self.tx
                .record(
                    start,
                    finish,
                    OVERFLOW_FRAME.len(),
                    result.as_ref().ok().copied(),
                    self.bounds.master_bit_min,
                )
                .map_err(Self::proof_error)?;
            if result.map_err(EspError::Tx)? != OVERFLOW_FRAME.len() {
                return Err(EspError::PartialTx);
            }
            let mut stopped = false;
            for _ in 0..budget.stage_polls {
                remaining = remaining
                    .checked_sub(1)
                    .ok_or(EspError::InitializationBudget)?;
                let before = Self::clock();
                let status = self.port.tx_status();
                let after = Self::clock();
                if before < previous || after < before || after >= budget.deadline {
                    return Err(EspError::Clock);
                }
                previous = after;
                if matches!(
                    self.tx
                        .cancel(
                            before,
                            after,
                            status,
                            self.bounds.timing.bit,
                            self.bounds.tx_guard,
                        )
                        .map_err(Self::proof_error)?,
                    Progress::Complete(_)
                ) {
                    stopped = true;
                    break;
                }
            }
            if !stopped {
                return Err(EspError::InitializationBudget);
            }
            // Separate valid packet epochs; include the possible response,
            // release and RX publication windows, without consuming RX.
            let through = previous.checked_add(gap).ok_or(EspError::Clock)?;
            let mut spaced = false;
            for _ in 0..budget.stage_polls {
                remaining = remaining
                    .checked_sub(1)
                    .ok_or(EspError::InitializationBudget)?;
                let now = Self::clock();
                if now < previous || now >= budget.deadline {
                    return Err(EspError::Clock);
                }
                if !self.monitor.is_high() {
                    return Err(EspError::State);
                }
                previous = now;
                if now >= through {
                    spaced = true;
                    break;
                }
            }
            if !spaced {
                return Err(EspError::InitializationBudget);
            }
        }
        Ok(self.port.qualification_rx())
    }

    pub fn qualification_rx(&self) -> (usize, RxFaults) {
        self.port.qualification_rx()
    }
}
