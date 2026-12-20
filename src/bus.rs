//! Serialized UART bus with verified initialization and typed transactions.

use crate::{
    address::Address,
    config::{AppliedConfig, ApplyCause, ApplyError, PreparedConfig, Stage},
    datagram::{write_request, RegisterAddress},
    decoder::{DecodeError, Decoder, Event},
    diagnostics::{Diagnostics, RawDiagnostics},
    driver::{Readable, Sample, Shadow, Writable},
    registers::{self, GstatClear, RegisterError},
    transport::{Echo, Error, Limit, Tick, Timing, Transport, Uart},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Uninitialized,
    Initializing,
    /// UART bootstrap and logical identity checks succeeded; not motion readiness.
    Ready,
    Recovering,
    /// Recovery failed; no further transactions on this bus instance.
    Faulted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BusError<E> {
    Topology,
    Timing,
    AdapterConfiguration,
    State,
    Transport(Error<E>),
    Decode(DecodeError),
    UnexpectedReply,
    Encoding,
    Register(RegisterError),
    ResetDetected(Address),
    CounterDelta {
        before: u8,
        after: u8,
    },
    ReadbackMismatch {
        expected: u32,
        observed: u32,
        mask: u32,
    },
    UncertainWrite(WriteFailure<E>),
    EpochExhausted,
    ResetClearForbidden,
    EmptyClear,
    UnsafeSenddelay,
    InvalidCounterWord(u32),
    /// IOIN.VERSION or address straps do not match the requested node.
    IdentityMismatch {
        address: Address,
        observed: u32,
    },
}

/// Cause of an error after a write may have reached a slave.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteFailure<E> {
    Transport(Error<E>),
    Decode(DecodeError),
    Timing,
    ResetDetected(Address),
    CounterDelta {
        before: u8,
        after: u8,
    },
    ReadbackMismatch {
        expected: u32,
        observed: u32,
        mask: u32,
    },
    InvalidCounterWord(u32),
    Other,
}

/// Limits for one entire bootstrap or recovery operation.
/// Each stage reserves at most stage_polls adapter operations.
/// The overall poll allowance is never replenished within an operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Budget {
    pub deadline: Tick,
    pub total_polls: u32,
    pub stage_polls: u32,
}

struct Session {
    budget: Budget,
    remaining: u32,
}

impl Session {
    fn new(budget: Budget) -> Self {
        Self {
            budget,
            remaining: budget.total_polls,
        }
    }

    fn limit<E>(&mut self, deadline: Tick) -> Result<Limit, BusError<E>> {
        let polls = self.remaining.min(self.budget.stage_polls);
        if polls == 0 {
            return Err(BusError::Transport(Error::PollBudget));
        }
        // Reserve conservatively, even if a stage uses fewer calls.
        self.remaining -= polls;
        Ok(Limit {
            deadline: deadline.min(self.budget.deadline),
            polls,
        })
    }
}

// Only the current initialization epoch can have valid evidence: initialize
// increments epoch and clears every slot before recording any new sample.
// Store each value and sequence separately; do not infer validity from a
// value or sequence (zero and u64::MAX are both legitimate). The public
// Shadow/Sample types retain their complete evidence and layout.
#[derive(Clone, Copy)]
struct StoredShadow {
    accepted_sequence: u64,
    observed_sequence: u64,
    requested: u32,
    accepted: u32,
    observed: u32,
    valid: u8,
}

impl StoredShadow {
    const REQUESTED: u8 = 1;
    const ACCEPTED: u8 = 2;
    const OBSERVED: u8 = 4;
    const EMPTY: Self = Self {
        accepted_sequence: 0,
        observed_sequence: 0,
        requested: 0,
        accepted: 0,
        observed: 0,
        valid: 0,
    };

    fn snapshot(self, epoch: u64) -> Shadow {
        Shadow {
            requested: (self.valid & Self::REQUESTED != 0).then_some(self.requested),
            accepted: (self.valid & Self::ACCEPTED != 0).then_some(Sample {
                value: self.accepted,
                epoch,
                sequence: self.accepted_sequence,
            }),
            observed: (self.valid & Self::OBSERVED != 0).then_some(Sample {
                value: self.observed,
                epoch,
                sequence: self.observed_sequence,
            }),
        }
    }

    fn request(&mut self, value: u32) {
        self.requested = value;
        self.valid |= Self::REQUESTED;
    }

    fn accept(&mut self, value: u32, sequence: u64) {
        self.accepted = value;
        self.accepted_sequence = sequence;
        self.valid |= Self::ACCEPTED;
    }

    fn observe(&mut self, value: u32, sequence: u64) {
        self.observed = value;
        self.observed_sequence = sequence;
        self.valid |= Self::OBSERVED;
    }

    fn invalidate_evidence(&mut self) {
        self.valid &= !(Self::ACCEPTED | Self::OBSERVED);
    }

    fn invalidate_observation(&mut self) {
        self.valid &= !Self::OBSERVED;
    }
}

/// Exclusive bus owner. Fixed topology and fixed timing for its lifetime.
/// The application must keep ENN high and independently establish a stable
/// topology, initial electrical quiescence and the adapter timing contract.
/// Faulted has no reset API: explicit external reinitialization is required.
/// Logical identity does not prove that exactly one physical IC responded.
pub struct Bus<U> {
    transport: Transport<U>,
    timing: Timing,
    echo: Echo,
    topology: u8,
    state: State,
    epoch: u64,
    sequence: u64,
    shadows: [[StoredShadow; 24]; 4],
    initial_reset: [Option<bool>; 4],
}

impl<U: Uart> Bus<U> {
    pub fn new(
        transport: Transport<U>,
        addresses: &[Address],
        timing: Timing,
        echo: Echo,
    ) -> Result<Self, BusError<U::Error>> {
        let mut topology = 0u8;
        if addresses.is_empty() || addresses.len() > 4 {
            return Err(BusError::Topology);
        }
        for address in addresses {
            let bit = 1u8 << address.get();
            if topology & bit != 0 {
                return Err(BusError::Topology);
            }
            topology |= bit;
        }
        if timing.recovery_window().is_none() {
            return Err(BusError::Timing);
        }
        if let Some(configuration) = transport.configuration() {
            if configuration != (timing, echo) {
                return Err(BusError::AdapterConfiguration);
            }
        }
        Ok(Self {
            transport,
            timing,
            echo,
            topology,
            state: State::Uninitialized,
            epoch: 0,
            sequence: 0,
            shadows: [[StoredShadow::EMPTY; 24]; 4],
            initial_reset: [None; 4],
        })
    }

    pub const fn state(&self) -> State {
        self.state
    }

    /// Consume the bus and return its transport, including after Faulted.
    /// No cancellation, idle proof, reset, replay or hardware inhibition is
    /// performed. The caller must independently inhibit motion and normalize
    /// the transport before creating and initializing a new bus. Evidence
    /// and epoch identifiers from this instance are not transferable.
    pub fn into_transport(self) -> Transport<U> {
        self.transport
    }

    /// Bootstrap all enumerated nodes in ascending address order. Success
    /// means only that unconfirmed NODECONF writes and guards completed.
    /// No ordinary register access or Ready state exists at this stage.
    #[cfg(test)]
    fn bootstrap(&mut self, budget: Budget) -> Result<(), BusError<U::Error>> {
        if self.state != State::Uninitialized {
            return Err(BusError::State);
        }
        self.state = State::Initializing;
        let result = self.bootstrap_inner(&mut Session::new(budget));
        if result.is_err() {
            self.state = State::Recovering;
        }
        result
    }

    fn configured(&self, address: Address) -> bool {
        self.topology & (1 << address.get()) != 0
    }

    fn slot(address: u8) -> Option<usize> {
        registers::REGISTERS
            .iter()
            .position(|reg| reg.address == address)
    }

    /// Last evidence for a configured register. Invalidated evidence is None.
    pub fn shadow(&self, address: Address, register: u8) -> Option<Shadow> {
        if !self.configured(address) {
            return None;
        }
        let slot = Self::slot(register)?;
        Some(self.shadows[usize::from(address.get())][slot].snapshot(self.epoch))
    }

    /// Reset flag recorded on the first GSTAT read in the current attempt.
    pub fn initial_reset(&self, address: Address) -> Option<bool> {
        if !self.configured(address) {
            return None;
        }
        self.initial_reset[usize::from(address.get())]
    }

    fn record_observed(&mut self, address: Address, register: u8, value: u32) {
        if let Some(slot) = Self::slot(register) {
            self.shadows[usize::from(address.get())][slot].observe(value, self.sequence);
        }
    }

    fn record_requested(&mut self, address: Address, register: u8, value: u32) {
        if let Some(slot) = Self::slot(register) {
            self.shadows[usize::from(address.get())][slot].request(value);
        }
    }

    fn record_accepted(&mut self, address: Address, register: u8, value: u32) {
        if let Some(slot) = Self::slot(register) {
            self.shadows[usize::from(address.get())][slot].accept(value, self.sequence);
        }
    }

    fn invalidate(&mut self) {
        for node in &mut self.shadows {
            for shadow in node {
                shadow.invalidate_evidence();
            }
        }
        self.state = State::Recovering;
    }

    fn invalidate_observations(&mut self, address: Address) {
        for shadow in &mut self.shadows[usize::from(address.get())] {
            shadow.invalidate_observation();
        }
    }

    fn finish<T>(
        &mut self,
        result: Result<T, BusError<U::Error>>,
    ) -> Result<T, BusError<U::Error>> {
        if result.is_err() {
            self.invalidate();
        }
        result
    }

    fn uncertain(error: BusError<U::Error>) -> BusError<U::Error> {
        let cause = match error {
            BusError::Transport(error) => WriteFailure::Transport(error),
            BusError::Decode(error) => WriteFailure::Decode(error),
            BusError::Timing => WriteFailure::Timing,
            BusError::InvalidCounterWord(raw) => WriteFailure::InvalidCounterWord(raw),
            BusError::ResetDetected(address) => WriteFailure::ResetDetected(address),
            BusError::CounterDelta { before, after } => {
                WriteFailure::CounterDelta { before, after }
            }
            BusError::ReadbackMismatch {
                expected,
                observed,
                mask,
            } => WriteFailure::ReadbackMismatch {
                expected,
                observed,
                mask,
            },
            _ => WriteFailure::Other,
        };
        BusError::UncertainWrite(cause)
    }

    fn raw_read(
        &mut self,
        address: Address,
        register: u8,
        session: &mut Session,
    ) -> Result<u32, BusError<U::Error>> {
        let register = RegisterAddress::new(register).map_err(|_| BusError::Encoding)?;
        let frame = crate::datagram::read_request(address, register);
        self.exchange(&frame, Some(register), session)?
            .ok_or(BusError::UnexpectedReply)
    }

    fn raw_write(
        &mut self,
        address: Address,
        register: u8,
        value: u32,
        session: &mut Session,
    ) -> Result<(), BusError<U::Error>> {
        let register = RegisterAddress::new(register).map_err(|_| BusError::Encoding)?;
        let frame = write_request(address, register, value).map_err(|_| BusError::Encoding)?;
        let mut attempted = false;
        let result = self.exchange_tracked(&frame, None, session, &mut attempted);
        match result {
            Ok(_) => Ok(()),
            Err(error) if attempted => Err(Self::uncertain(error)),
            Err(error) => Err(error),
        }
    }

    fn check_reset(
        &mut self,
        address: Address,
        session: &mut Session,
    ) -> Result<u32, BusError<U::Error>> {
        let status = self.raw_read(address, 1, session)?;
        if status & 1 != 0 {
            return Err(BusError::ResetDetected(address));
        }
        Ok(status)
    }

    fn counter(
        &mut self,
        address: Address,
        session: &mut Session,
    ) -> Result<u8, BusError<U::Error>> {
        let raw = self.raw_read(address, 2, session)?;
        u8::try_from(raw).map_err(|_| BusError::InvalidCounterWord(raw))
    }

    fn verify_delta(before: u8, after: u8) -> Result<(), BusError<U::Error>> {
        if after.wrapping_sub(before) != 1 {
            return Err(BusError::CounterDelta { before, after });
        }
        Ok(())
    }

    /// Complete initialization. The application must keep ENN high and
    /// establish stable supplies, exclusive master and adapter timing bounds.
    /// No implicit retry; a failed attempt requires explicit recovery.
    pub fn initialize(&mut self, budget: Budget) -> Result<(), BusError<U::Error>> {
        if self.state != State::Uninitialized {
            return Err(BusError::State);
        }
        self.epoch = self.epoch.checked_add(1).ok_or(BusError::EpochExhausted)?;
        self.sequence = 0;
        self.shadows = [[StoredShadow::EMPTY; 24]; 4];
        self.initial_reset = [None; 4];
        self.state = State::Initializing;
        let result = self.initialize_inner(&mut Session::new(budget));
        self.finish(result)?;
        self.state = State::Ready;
        Ok(())
    }

    fn initialize_inner(&mut self, session: &mut Session) -> Result<(), BusError<U::Error>> {
        self.bootstrap_inner(session)?;
        // SENDDELAY bootstrap is necessarily unverified. Identify every
        // responding node before clearing reset flags or configuring nodes.
        for raw in 0..4 {
            let address = Address::new(raw).map_err(|_| BusError::Topology)?;
            if self.configured(address) {
                let observed = self.raw_read(address, 6, session)?;
                let pins = registers::Ioin::from_observed(observed);
                if pins.version() != 0x21 || (pins.ms1() | (pins.ms2() << 1)) != u32::from(raw) {
                    return Err(BusError::IdentityMismatch { address, observed });
                }
                self.record_observed(address, 6, observed);
            }
        }
        for raw in 0..4 {
            let address = Address::new(raw).map_err(|_| BusError::Topology)?;
            if !self.configured(address) {
                continue;
            }
            let initial = self.raw_read(address, 1, session)?;
            let reset = initial & 1 != 0;
            self.initial_reset[usize::from(raw)] = Some(reset);
            if reset {
                self.raw_write(address, 1, 1, session)?;
                self.check_reset(address, session)
                    .map_err(Self::uncertain)?;
            } else {
                self.check_reset(address, session)?;
            }
            let otp = self.raw_read(address, 5, session)?;
            let before = self.counter(address, session)?;
            self.record_requested(address, 3, 0x200);
            self.raw_write(address, 3, 0x200, session)?;
            let after = self.counter(address, session).map_err(Self::uncertain)?;
            Self::verify_delta(before, after).map_err(Self::uncertain)?;
            let status = self
                .check_reset(address, session)
                .map_err(Self::uncertain)?;
            self.record_accepted(address, 3, 0x200);
            self.record_observed(address, 5, otp);
            self.record_observed(address, 2, u32::from(after));
            self.record_observed(address, 1, status);
        }
        // Recheck earlier nodes after the entire topology has been configured.
        for raw in 0..4 {
            let address = Address::new(raw).map_err(|_| BusError::Topology)?;
            if self.configured(address) {
                let status = self.check_reset(address, session)?;
                self.record_observed(address, 1, status);
            }
        }
        Ok(())
    }

    fn begin(&mut self, address: Address) -> Result<(), BusError<U::Error>> {
        if self.state != State::Ready || !self.configured(address) {
            return Err(BusError::State);
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or(BusError::EpochExhausted)?;
        Ok(())
    }

    /// Read a register through the sealed typed API. Reset checks bracket
    /// the read; reading GSTAT itself uses its returned reset flag.
    pub fn read<R: Readable>(
        &mut self,
        address: Address,
        budget: Budget,
    ) -> Result<R, BusError<U::Error>> {
        self.begin(address)?;
        let result = self.read_inner(address, R::ADDRESS, &mut Session::new(budget));
        self.finish(result).map(R::decode)
    }

    /// Acquire diagnostics sequentially under one cumulative budget.
    /// No writes or automatic clears. A reset or transport error aborts
    /// acquisition, invalidates evidence and requires normal recovery.
    /// Successful samples share an acquisition sequence, not a timestamp.
    pub fn diagnostics(
        &mut self,
        address: Address,
        budget: Budget,
    ) -> Result<Diagnostics, BusError<U::Error>> {
        self.begin(address)?;
        let result = self.diagnostics_inner(address, &mut Session::new(budget));
        self.finish(result)
    }

    fn diagnostics_inner(
        &mut self,
        address: Address,
        session: &mut Session,
    ) -> Result<Diagnostics, BusError<U::Error>> {
        let before = self.check_reset(address, session)?;
        macro_rules! read_sample {
            ($register:ident) => {{
                let word =
                    self.raw_read(address, registers::$register::DESCRIPTOR.address, session)?;
                registers::$register::from_observed(word)
            }};
        }
        let driver = read_sample!(DrvStatus);
        let pins = read_sample!(Ioin);
        let stall = read_sample!(SgResult);
        let step = read_sample!(Tstep);
        let position = read_sample!(Mscnt);
        let phase_targets = read_sample!(Mscuract);
        let pwm_scale = read_sample!(PwmScale);
        let pwm_auto = read_sample!(PwmAuto);
        let after = self.check_reset(address, session)?;
        let raw = RawDiagnostics {
            gstat_before: registers::Gstat::from_observed(before),
            driver,
            pins,
            stall,
            step,
            position,
            phase_targets,
            pwm_scale,
            pwm_auto,
            gstat_after: registers::Gstat::from_observed(after),
        };
        // Publish only after the final reset check. The initial GSTAT is
        // retained in the result; the shadow contains the latest GSTAT.
        for (register, value) in [
            (0x01, after),
            (0x6f, driver.raw()),
            (0x06, pins.raw()),
            (0x41, stall.raw()),
            (0x12, step.raw()),
            (0x6a, position.raw()),
            (0x6b, phase_targets.raw()),
            (0x71, pwm_scale.raw()),
            (0x72, pwm_auto.raw()),
        ] {
            self.record_observed(address, register, value);
        }
        Ok(Diagnostics {
            address,
            epoch: self.epoch,
            sequence: self.sequence,
            raw,
        })
    }

    fn read_inner(
        &mut self,
        address: Address,
        register: u8,
        session: &mut Session,
    ) -> Result<u32, BusError<U::Error>> {
        let value = if register == 1 {
            self.check_reset(address, session)?
        } else {
            self.check_reset(address, session)?;
            let value = self.raw_read(address, register, session)?;
            let status = self.check_reset(address, session)?;
            self.record_observed(address, 1, status);
            value
        };
        if register == 2 && value > 0xff {
            return Err(BusError::InvalidCounterWord(value));
        }
        self.record_observed(address, register, value);
        Ok(value)
    }

    /// Exactly one write, confirmed by IFCNT and reset checks. Readable
    /// configuration is additionally compared using its ordinary write mask,
    /// except pin-dependent GCONF.en_spreadCycle and pin-selected MRES.
    /// IFCNT confirms the UART write, not mechanical effects.
    pub fn write<W: Writable>(
        &mut self,
        address: Address,
        value: W,
        budget: Budget,
    ) -> Result<(), BusError<U::Error>> {
        let raw = value.encode().map_err(BusError::Register)?;
        if W::ADDRESS == 3 && self.topology.count_ones() > 1 && raw < 0x200 {
            return Err(BusError::UnsafeSenddelay);
        }
        self.begin(address)?;
        self.record_requested(address, W::ADDRESS, raw);
        let result = self.verified_write(
            address,
            W::ADDRESS,
            raw,
            W::READBACK_MASK,
            &mut Session::new(budget),
        );
        self.finish(result)
    }

    /// Apply a fully prepared configuration under one exclusive reservation
    /// and one cumulative poll budget. The caller must hold ENN high and
    /// inhibit STEP externally throughout; SPREAD must remain low.
    /// No automatic rollback or retry. A confirmed prefix is historical only.
    pub fn apply_config(
        &mut self,
        address: Address,
        config: &PreparedConfig,
        budget: Budget,
    ) -> Result<AppliedConfig, ApplyError<U::Error>> {
        let mut session = Session::new(budget);
        let mut confirmed = 0u8;
        self.begin(address).map_err(|error| ApplyError {
            stage: Stage::Preflight,
            confirmed_writes: 0,
            cause: ApplyCause::Bus(error),
        })?;
        self.config_pins(address, &mut session, Stage::Preflight, confirmed)?;

        macro_rules! apply {
            ($stage:ident, $value:expr) => {{
                self.config_write(address, $value, &mut session)
                    .map_err(|error| {
                        if confirmed != 0 {
                            self.invalidate();
                        }
                        ApplyError {
                            stage: Stage::$stage,
                            confirmed_writes: confirmed,
                            cause: ApplyCause::Bus(error),
                        }
                    })?;
                confirmed += 1;
            }};
        }

        apply!(StopVelocity, config.stopped);
        apply!(DisableChopper, config.disabled_chopconf);
        apply!(DisableCoolstep, config.disabled_coolconf);
        apply!(DisableStall, config.disabled_tcoolthrs);
        apply!(Global, config.gconf);
        apply!(Current, config.current);
        apply!(Powerdown, config.powerdown);
        apply!(Pwm, config.pwmconf);
        apply!(PwmThreshold, config.tpwmthrs);
        apply!(StallSensitivity, config.sgthrs);
        apply!(CoolThreshold, config.tcoolthrs);
        apply!(Coolstep, config.coolconf);
        apply!(FinalChopper, config.chopconf);
        self.config_pins(address, &mut session, Stage::FinalCheck, confirmed)?;
        Ok(AppliedConfig {
            confirmed_writes: confirmed,
        })
    }

    fn config_pins(
        &mut self,
        address: Address,
        session: &mut Session,
        stage: Stage,
        confirmed_writes: u8,
    ) -> Result<(), ApplyError<U::Error>> {
        let result = self.read_inner(address, 6, session);
        let raw = self.finish(result).map_err(|error| ApplyError {
            stage,
            confirmed_writes,
            cause: ApplyCause::Bus(error),
        })?;
        let pins = registers::Ioin::from_observed(raw);
        let cause = if pins.enn() == 0 {
            ApplyCause::EnablePinActive
        } else if pins.spread_en() != 0 {
            ApplyCause::SpreadPinHigh
        } else {
            return Ok(());
        };
        if confirmed_writes != 0 {
            self.invalidate();
        }
        Err(ApplyError {
            stage,
            confirmed_writes,
            cause,
        })
    }

    fn config_write<W: Writable>(
        &mut self,
        address: Address,
        value: W,
        session: &mut Session,
    ) -> Result<(), BusError<U::Error>> {
        let raw = value.encode().map_err(BusError::Register)?;
        // Separate logical sample sequence for each confirmed register write.
        self.begin(address)?;
        self.record_requested(address, W::ADDRESS, raw);
        let result = self.verified_write(address, W::ADDRESS, raw, W::READBACK_MASK, session);
        // Unlike an ordinary write, apply_config requires stable SPREAD low.
        // Its GCONF readback must therefore agree with the requested mode.
        let result = result.and_then(|()| {
            if W::ADDRESS == 0 {
                let observed = self
                    .shadow(address, 0)
                    .and_then(|shadow| shadow.observed)
                    .ok_or(BusError::UnexpectedReply)?
                    .value;
                if (observed ^ raw) & 4 != 0 {
                    return Err(Self::uncertain(BusError::ReadbackMismatch {
                        expected: raw,
                        observed,
                        mask: 4,
                    }));
                }
            }
            Ok(())
        });
        self.finish(result)
    }

    /// Acknowledge driver error explicitly. Reset acknowledgement is
    /// restricted to initialization: clearing it here could hide a reset.
    /// W1C commands are never cached as persistent configuration.
    /// Success confirms acceptance, not clearing a persistent fault: GSTAT
    /// drv_err can remain set while its cause persists. Inspect observed GSTAT
    /// (or acquire fresh diagnostics) to determine the reported flag state.
    pub fn clear_status(
        &mut self,
        address: Address,
        command: GstatClear,
        budget: Budget,
    ) -> Result<(), BusError<U::Error>> {
        let raw = command.write_bits();
        if raw == 0 {
            return Err(BusError::EmptyClear);
        }
        if raw & 1 != 0 {
            return Err(BusError::ResetClearForbidden);
        }
        self.begin(address)?;
        let result = self.verified_write(address, 1, raw, 0, &mut Session::new(budget));
        self.finish(result)
    }

    fn verified_write(
        &mut self,
        address: Address,
        register: u8,
        raw: u32,
        mask: u32,
        session: &mut Session,
    ) -> Result<(), BusError<U::Error>> {
        self.check_reset(address, session)?;
        let mask = if register == 0x6c {
            let gconf = self.raw_read(address, 0, session)?;
            if gconf & 0x80 == 0 {
                mask & !0x0f000000
            } else {
                mask
            }
        } else if register == 0 {
            // SPREAD can invert the configured mode (datasheet p. 23);
            // do not infer the programmed bit from a pin-dependent readback.
            mask & !4
        } else {
            mask
        };
        let before = self.counter(address, session)?;
        self.invalidate_observations(address);
        self.raw_write(address, register, raw, session)?;
        self.confirm_write(address, register, raw, mask, before, session)
            .map_err(Self::uncertain)
    }

    fn confirm_write(
        &mut self,
        address: Address,
        register: u8,
        raw: u32,
        mask: u32,
        before: u8,
        session: &mut Session,
    ) -> Result<(), BusError<U::Error>> {
        let after = self.counter(address, session)?;
        Self::verify_delta(before, after)?;
        let observed = if mask != 0 {
            let observed = self.raw_read(address, register, session)?;
            if (observed ^ raw) & mask != 0 {
                return Err(BusError::ReadbackMismatch {
                    expected: raw,
                    observed,
                    mask,
                });
            }
            Some(observed)
        } else {
            None
        };
        let status = self.check_reset(address, session)?;
        if register != 1 {
            self.record_accepted(address, register, raw);
        }
        if let Some(observed) = observed {
            self.record_observed(address, register, observed);
        }
        self.record_observed(address, 2, u32::from(after));
        self.record_observed(address, 1, status);
        Ok(())
    }

    fn bootstrap_inner(&mut self, session: &mut Session) -> Result<(), BusError<U::Error>> {
        let register = RegisterAddress::new(0x03).map_err(|_| BusError::Encoding)?;
        for raw in 0..4 {
            if self.topology & (1 << raw) != 0 {
                let address = Address::new(raw).map_err(|_| BusError::Topology)?;
                let frame =
                    write_request(address, register, 0x200).map_err(|_| BusError::Encoding)?;
                self.exchange(&frame, None, session)?;
            }
        }
        Ok(())
    }

    fn transport_error(error: Error<U::Error>) -> BusError<U::Error> {
        BusError::Transport(error)
    }

    fn windows(&self, end: Tick) -> Result<(Tick, Tick, Tick), BusError<U::Error>> {
        let wire = end
            .checked_add(self.timing.wire_window().ok_or(BusError::Timing)?)
            .ok_or(BusError::Timing)?;
        let delivery = wire
            .checked_add(self.timing.delivery)
            .ok_or(BusError::Timing)?;
        let recovery = end
            .checked_add(self.timing.recovery_window().ok_or(BusError::Timing)?)
            .ok_or(BusError::Timing)?;
        Ok((wire, delivery, recovery))
    }

    fn guard(
        &mut self,
        end: Tick,
        session: &mut Session,
        recovering: bool,
    ) -> Result<(), BusError<U::Error>> {
        let (wire, _, recovery) = self.windows(end)?;
        let idle_end = recovery
            .checked_sub(self.timing.delivery)
            .ok_or(BusError::Timing)?;
        let limit = session.limit(session.budget.deadline)?;
        self.transport
            .idle(wire, idle_end, limit)
            .map_err(Self::transport_error)?;
        let limit = session.limit(session.budget.deadline)?;
        if recovering {
            self.transport.drain(recovery, limit)
        } else {
            self.transport.finish_rx(recovery, limit)
        }
        .map_err(Self::transport_error)
    }

    // Private raw exchange; no production caller can issue arbitrary traffic.
    fn exchange(
        &mut self,
        frame: &[u8],
        expected: Option<RegisterAddress>,
        session: &mut Session,
    ) -> Result<Option<u32>, BusError<U::Error>> {
        self.exchange_tracked(frame, expected, session, &mut false)
    }

    fn exchange_tracked(
        &mut self,
        frame: &[u8],
        expected: Option<RegisterAddress>,
        session: &mut Session,
        attempted: &mut bool,
    ) -> Result<Option<u32>, BusError<U::Error>> {
        let limit = session.limit(session.budget.deadline)?;
        self.transport
            .arm_rx(limit)
            .map_err(Self::transport_error)?;
        let limit = session.limit(session.budget.deadline)?;
        self.transport
            .write_tracked(frame, limit, attempted)
            .map_err(Self::transport_error)?;
        let limit = session.limit(session.budget.deadline)?;
        let end = self
            .transport
            .tx_complete(limit)
            .map_err(Self::transport_error)?;
        let (wire, delivery, recovery) = self.windows(end)?;
        if self.echo == Echo::Transcript {
            let idle_end = recovery
                .checked_sub(self.timing.delivery)
                .ok_or(BusError::Timing)?;
            let limit = session.limit(session.budget.deadline)?;
            let mut response = [0; 8];
            let reply = if expected.is_some() {
                &mut response[..]
            } else {
                &mut response[..0]
            };
            self.transport
                .transcript(frame, reply, wire, idle_end, recovery, limit)
                .map_err(Self::transport_error)?;
            if let Some(register) = expected {
                let mut decoder = Decoder::new(register);
                let mut value = None;
                for byte in response {
                    match decoder.push(byte) {
                        Event::Pending => {}
                        Event::Rejected(error) => return Err(BusError::Decode(error)),
                        Event::Reply(reply) => value = Some(reply.value),
                    }
                }
                return value.map(Some).ok_or(BusError::UnexpectedReply);
            }
            return Ok(None);
        }
        let limit = session.limit(delivery)?;
        self.transport
            .verify_echo(self.echo, frame, limit)
            .map_err(Self::transport_error)?;
        let value = if let Some(register) = expected {
            let mut decoder = Decoder::new(register);
            let mut reply = None;
            for _ in 0..8 {
                let mut byte = [0];
                let limit = session.limit(delivery)?;
                self.transport
                    .read_exact(&mut byte, limit)
                    .map_err(Self::transport_error)?;
                match decoder.push(byte[0]) {
                    Event::Pending => {}
                    Event::Rejected(error) => return Err(BusError::Decode(error)),
                    Event::Reply(value) => reply = Some(value.value),
                }
            }
            Some(reply.ok_or(BusError::UnexpectedReply)?)
        } else {
            None
        };
        self.guard(end, session, false)?;
        Ok(value)
    }

    /// Recover after a failed transaction, without automatic replay.
    /// A separate, explicitly supplied bounded recovery allowance is required.
    /// Failure latches Faulted; success requires a new complete bootstrap.
    pub fn recover(&mut self, budget: Budget) -> Result<(), BusError<U::Error>> {
        if self.state != State::Recovering {
            return Err(BusError::State);
        }
        let result = self.recover_inner(&mut Session::new(budget));
        self.state = if result.is_ok() {
            State::Uninitialized
        } else {
            State::Faulted
        };
        result
    }

    fn recover_inner(&mut self, session: &mut Session) -> Result<(), BusError<U::Error>> {
        let limit = session.limit(session.budget.deadline)?;
        let end = self
            .transport
            .cancel(limit)
            .map_err(Self::transport_error)?;
        // Cancellation proves TX has stopped, not that an old idle interval
        // was observed. Anchor a new guard at the checked current time.
        let now = self.transport.now().map_err(Self::transport_error)?;
        self.guard(end.max(now), session, true)
    }

    #[cfg(test)]
    fn probe(
        &mut self,
        address: Address,
        register: RegisterAddress,
        budget: Budget,
    ) -> Result<u32, BusError<U::Error>> {
        if self.state != State::Initializing || self.topology & (1 << address.get()) == 0 {
            return Err(BusError::State);
        }
        let frame = crate::datagram::read_request(address, register);
        let result = self
            .exchange(&frame, Some(register), &mut Session::new(budget))
            .and_then(|value| value.ok_or(BusError::UnexpectedReply));
        if result.is_err() {
            self.state = State::Recovering;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{crc::crc8, transport::Progress};
    extern crate std;
    use std::vec::Vec;

    #[derive(Default)]
    struct Fake {
        time: Tick,
        end: Tick,
        armed: bool,
        blocked: bool,
        bad_idle: bool,
        frames: Vec<Vec<u8>>,
        drains: Vec<Tick>,
        idle: Vec<(Tick, Tick)>,
        rx: Vec<u8>,
        offset: usize,
    }

    impl Uart for Fake {
        type Error = ();

        fn now(&mut self) -> Tick {
            self.time
        }

        fn arm_rx(&mut self) -> Result<(), Self::Error> {
            self.armed = true;
            Ok(())
        }

        fn try_write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
            assert!(self.armed);
            self.armed = false;
            self.frames.push(bytes.to_vec());
            self.time += 80;
            self.end = self.time;
            if self.blocked {
                return Err(());
            }
            if bytes.len() == 4 {
                self.rx = Vec::from([5, 255, bytes[2], 0, 0, 0, bytes[1], 0]);
                self.rx[7] = crc8(&self.rx[..7]);
                self.offset = 0;
            }
            Ok(bytes.len())
        }

        fn try_read(&mut self, bytes: &mut [u8]) -> Result<usize, Self::Error> {
            if self.offset == self.rx.len() {
                self.time += 1;
                return Ok(0);
            }
            bytes[0] = self.rx[self.offset];
            self.offset += 1;
            Ok(1)
        }

        fn try_tx_complete(&mut self) -> Result<Progress<Tick>, Self::Error> {
            Ok(Progress::Complete(self.end))
        }

        fn try_cancel(&mut self) -> Result<Progress<Tick>, Self::Error> {
            self.blocked = false;
            Ok(Progress::Complete(self.end))
        }

        fn try_finish_rx(
            &mut self,
            through: Tick,
        ) -> Result<crate::transport::TailEvent, Self::Error> {
            use crate::transport::TailEvent;
            if let Some(&byte) = self.rx.get(self.offset) {
                return Ok(TailEvent::Byte(byte));
            }
            self.try_drain(through)?;
            Ok(TailEvent::Empty)
        }

        fn try_drain(&mut self, through: Tick) -> Result<Progress<()>, Self::Error> {
            self.time = self.time.max(through);
            self.drains.push(through);
            self.rx.clear();
            self.offset = 0;
            Ok(Progress::Complete(()))
        }

        fn try_idle(&mut self, from: Tick, through: Tick) -> Result<Progress<()>, Self::Error> {
            if self.bad_idle {
                return Err(());
            }
            self.time = self.time.max(through);
            self.idle.push((from, through));
            Ok(Progress::Complete(()))
        }
    }

    fn timing() -> Timing {
        Timing {
            bit: 1,
            gaps: 7,
            margin: 3,
            delivery: 5,
        }
    }

    fn budget() -> Budget {
        Budget {
            deadline: 10000,
            total_polls: 1000,
            stage_polls: 20,
        }
    }

    fn addr(raw: u8) -> Address {
        Address::new(raw).unwrap()
    }

    #[test]
    fn topology_and_bootstrap() {
        let mut bus = Bus::new(
            Transport::new(Fake::default()),
            &[addr(3), addr(0), addr(2), addr(1)],
            timing(),
            Echo::Absent,
        )
        .unwrap();
        bus.bootstrap(budget()).unwrap();
        assert_eq!(bus.state(), State::Initializing);
        assert_eq!(bus.bootstrap(budget()), Err(BusError::State));
        let fake = bus.transport.into_inner();
        assert_eq!(fake.frames.len(), 4);
        for (i, frame) in fake.frames.iter().enumerate() {
            assert_eq!(&frame[..7], &[5, i as u8, 0x83, 0, 0, 2, 0]);
            assert_eq!(frame[7], crc8(&frame[..7]));
        }
        assert_eq!(fake.drains, [375, 750, 1125, 1500]);
        assert_eq!(fake.idle[0], (294, 370));
    }

    #[test]
    fn duplicate_topology_rejected() {
        assert!(matches!(
            Bus::new(
                Transport::new(Fake::default()),
                &[addr(1), addr(1)],
                timing(),
                Echo::Absent
            ),
            Err(BusError::Topology)
        ));
    }

    #[test]
    fn probes_are_guarded() {
        let mut bus = Bus::new(
            Transport::new(Fake::default()),
            &[addr(0), addr(1)],
            timing(),
            Echo::Absent,
        )
        .unwrap();
        bus.bootstrap(budget()).unwrap();
        let register = RegisterAddress::new(1).unwrap();
        assert_eq!(bus.probe(addr(0), register, budget()), Ok(0));
        assert_eq!(bus.probe(addr(1), register, budget()), Ok(1));
        assert_eq!(bus.probe(addr(2), register, budget()), Err(BusError::State));
        let fake = bus.transport.into_inner();
        assert_eq!(fake.drains, [375, 750, 1125, 1500]);
    }

    #[test]
    fn recovery_and_fault_latch() {
        let mut bus = Bus::new(
            Transport::new(Fake {
                blocked: true,
                ..Fake::default()
            }),
            &[addr(0)],
            timing(),
            Echo::Absent,
        )
        .unwrap();
        assert!(bus.bootstrap(budget()).is_err());
        assert_eq!(bus.state(), State::Recovering);
        assert_eq!(bus.bootstrap(budget()), Err(BusError::State));
        bus.recover(budget()).unwrap();
        assert_eq!(bus.state(), State::Uninitialized);
        bus.bootstrap(budget()).unwrap();

        let mut bus = Bus::new(
            Transport::new(Fake {
                bad_idle: true,
                ..Fake::default()
            }),
            &[addr(0)],
            timing(),
            Echo::Absent,
        )
        .unwrap();
        assert!(bus.bootstrap(budget()).is_err());
        assert!(bus.recover(budget()).is_err());
        assert_eq!(bus.state(), State::Faulted);
        assert_eq!(bus.bootstrap(budget()), Err(BusError::State));
        assert_eq!(bus.recover(budget()), Err(BusError::State));
        let fake = bus.into_transport().into_inner();
        assert!(fake.bad_idle);
    }

    #[test]
    fn cumulative_budget() {
        let mut bus = Bus::new(
            Transport::new(Fake::default()),
            &[addr(0), addr(1)],
            timing(),
            Echo::Absent,
        )
        .unwrap();
        assert_eq!(
            bus.bootstrap(Budget {
                total_polls: 20,
                ..budget()
            }),
            Err(BusError::Transport(Error::PollBudget))
        );
        assert_eq!(bus.state(), State::Recovering);
        assert!(bus.transport.into_inner().frames.is_empty());
    }
}

#[cfg(test)]
mod verified_tests {
    use super::*;
    use crate::{
        config::{ChopperMode, MotionMode, MotorConfig},
        crc::crc8,
        helpers::current::{Reference, Vsense},
        registers::{Chopconf, Gconf, IholdIrun, Ioin, Nodeconf, Pwmconf},
        transport::Progress,
    };
    extern crate std;
    use std::vec::Vec;

    struct Model {
        time: Tick,
        end: Tick,
        counter: [u8; 4],
        status: [u32; 4],
        words: [[u32; 128]; 4],
        rx: [u8; 8],
        offset: usize,
        frames: Vec<(u8, u8, u32)>,
        drop_write: Option<u8>,
        mismatch: bool,
        reset_after_write: bool,
        counter_extra: u32,
        counter_extra_after_target: bool,
        target_seen: bool,
        pin_mres: Option<u32>,
        spread: bool,
        reset_earlier_on_node1: bool,
        tx_fault: Option<bool>,
        diagnostic_fault: Option<(u8, bool)>,
        truncate: bool,
        last_request: Vec<u8>,
        transcript_fault: Option<(u8, u8)>,
        extra: Option<(u8, usize)>,
        extra_left: usize,
        echo_pos: usize,
        cancel_delay: Tick,
        cancel_pending: u32,
        cancel_never: bool,
        cancellation_started: bool,
        cancel_completed: bool,
        recovery_idle: usize,
        recovery_drain: usize,
        strict_idle: bool,
        absent_node: Option<usize>,
        sticky_driver_error: bool,
        inject_fault: bool,
    }

    impl Default for Model {
        fn default() -> Self {
            Self {
                time: 0,
                end: 0,
                counter: [0; 4],
                status: [1; 4],
                words: {
                    let mut words = [[0; 128]; 4];
                    for (node, regs) in words.iter_mut().enumerate() {
                        regs[6] = 0x21000000 | ((node as u32) << 2);
                    }
                    words
                },
                rx: [0; 8],
                offset: 8,
                frames: Vec::new(),
                drop_write: None,
                mismatch: false,
                reset_after_write: false,
                counter_extra: 0,
                counter_extra_after_target: false,
                target_seen: false,
                pin_mres: None,
                spread: false,
                reset_earlier_on_node1: false,
                tx_fault: None,
                diagnostic_fault: None,
                truncate: false,
                last_request: Vec::new(),
                transcript_fault: None,
                extra: None,
                extra_left: 0,
                echo_pos: 0,
                cancel_delay: 0,
                cancel_pending: 0,
                cancel_never: false,
                cancellation_started: false,
                cancel_completed: false,
                recovery_idle: 0,
                recovery_drain: 0,
                strict_idle: false,
                absent_node: None,
                sticky_driver_error: false,
                inject_fault: true,
            }
        }
    }

    impl Uart for Model {
        type Error = ();

        fn now(&mut self) -> Tick {
            self.time
        }

        fn arm_rx(&mut self) -> Result<(), Self::Error> {
            self.offset = 8;
            self.cancellation_started = false;
            self.cancel_completed = false;
            Ok(())
        }

        fn try_write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
            if bytes.len() == 8 && bytes[2] == 0x90 {
                if let Some(error) = self.tx_fault {
                    return if error { Err(()) } else { Ok(0) };
                }
                self.target_seen = true;
            }
            self.last_request = bytes.to_vec();
            self.echo_pos = 0;
            // Existing fault scenarios target ordinary transactions, not
            // the new first identity read of each node.
            self.inject_fault = bytes[2] != 6
                || self
                    .frames
                    .iter()
                    .any(|frame| frame.0 == bytes[1] && frame.1 == 6);
            self.extra_left = self
                .extra
                .filter(|(reg, _)| *reg == bytes[2] && self.inject_fault)
                .map_or(0, |(_, n)| n);
            let node = usize::from(bytes[1]);
            let register = bytes[2] & 0x7f;
            let index = usize::from(register);
            self.time += (bytes.len() as u64) * 10;
            self.end = self.time;
            if bytes.len() == 8 {
                let value = u32::from_be_bytes([bytes[3], bytes[4], bytes[5], bytes[6]]);
                self.frames.push((bytes[1], bytes[2], value));
                if self.drop_write != Some(register) {
                    self.counter[node] = self.counter[node].wrapping_add(1);
                    if register == 1 {
                        self.status[node] &= !value;
                        if self.sticky_driver_error {
                            self.status[node] |= 2;
                        }
                    } else if !self.mismatch {
                        self.words[node][index] = value;
                    }
                    if self.reset_earlier_on_node1
                        && node == 1
                        && register == 3
                        && self.status[1] & 1 == 0
                    {
                        self.status[0] |= 1;
                    }
                    if self.reset_after_write && register != 1 {
                        self.status[node] |= 1;
                    }
                }
            } else {
                self.frames.push((bytes[1], register, 0));
                let value = match register {
                    1 => self.status[node],
                    2 => {
                        u32::from(self.counter[node])
                            | if !self.counter_extra_after_target || self.target_seen {
                                self.counter_extra
                            } else {
                                0
                            }
                    }
                    0 => self.words[node][index] | if self.spread { 4 } else { 0 },
                    0x6c if self.words[node][0] & 0x80 == 0 => {
                        let word = self.words[node][index];
                        self.pin_mres
                            .map_or(word, |mres| (word & !0x0f000000) | (mres << 24))
                    }
                    _ => self.words[node][index],
                };
                let [a, b, c, d] = value.to_be_bytes();
                self.rx = [5, 255, register, a, b, c, d, 0];
                self.rx[7] = crc8(&self.rx[..7]);
                self.offset = 0;
                if self.absent_node == Some(node) {
                    self.offset = 8;
                }
                if let Some((target, reset)) = self.diagnostic_fault {
                    if register == target && self.inject_fault {
                        if reset {
                            self.status[node] |= 1;
                        } else {
                            self.rx[7] ^= 1;
                        }
                    }
                }
            }
            Ok(bytes.len())
        }

        fn try_read(&mut self, bytes: &mut [u8]) -> Result<usize, Self::Error> {
            if self.offset == 8
                || (self.truncate
                    && self.inject_fault
                    && self.last_request[2] == 6
                    && self.offset == 7)
            {
                if self.extra_left != 0 {
                    self.extra_left -= 1;
                    bytes[0] = 0xaa;
                    return Ok(1);
                }
                self.time += 1;
                return Ok(0);
            }
            bytes[0] = self.rx[self.offset];
            self.offset += 1;
            Ok(1)
        }

        fn try_echo(&mut self) -> Result<crate::transport::EchoEvent, Self::Error> {
            use crate::transport::EchoEvent;
            if let Some(&byte) = self.last_request.get(self.echo_pos) {
                self.echo_pos += 1;
                Ok(EchoEvent::Byte(byte))
            } else {
                Ok(EchoEvent::End)
            }
        }

        fn try_transcript(
            &mut self,
            from: Tick,
            idle_through: Tick,
            delivery_through: Tick,
            bytes: &mut [u8],
        ) -> Result<crate::transport::TranscriptEvent, Self::Error> {
            assert_eq!(from, self.end + 214);
            assert_eq!(idle_through, self.end + 290);
            assert_eq!(delivery_through, self.end + 295);
            self.time = delivery_through;
            let mut raw = self.last_request.clone();
            if raw.len() == 4 {
                // A missing slave leaves offset at the end of RX: capture
                // the request echo alone instead of inventing a reply.
                raw.extend_from_slice(&self.rx[self.offset..]);
            }
            if self.truncate && self.inject_fault && self.last_request[2] == 6 {
                raw.pop();
            }
            if let Some((register, fault)) = self.transcript_fault {
                if self.last_request[2] == register && self.inject_fault {
                    match fault {
                        0 => {
                            raw.remove(0);
                        }
                        1 => raw.push(0xaa),
                        2 => raw[0] ^= 1,
                        3 => {
                            let last = raw.len() - 1;
                            raw[last] ^= 1;
                        }
                        4 => return Err(()),
                        5 => raw.extend_from_slice(&[0xaa, 0x55]),
                        _ => unreachable!(),
                    }
                }
            }
            if raw.len() > bytes.len() {
                return Err(());
            }
            bytes[..raw.len()].copy_from_slice(&raw);
            self.offset = 8;
            Ok(crate::transport::TranscriptEvent::Complete(raw.len()))
        }

        fn try_tx_complete(&mut self) -> Result<Progress<Tick>, Self::Error> {
            Ok(Progress::Complete(self.end))
        }

        fn try_cancel(&mut self) -> Result<Progress<Tick>, Self::Error> {
            self.cancellation_started = true;
            self.time += self.cancel_delay;
            if self.cancel_never || self.cancel_pending != 0 {
                self.cancel_pending = self.cancel_pending.saturating_sub(1);
                return Ok(Progress::Pending);
            }
            self.cancel_completed = true;
            Ok(Progress::Complete(self.end))
        }

        fn try_finish_rx(
            &mut self,
            through: Tick,
        ) -> Result<crate::transport::TailEvent, Self::Error> {
            use crate::transport::TailEvent;
            if self.offset < self.rx.len() {
                return Ok(TailEvent::Byte(self.rx[self.offset]));
            }
            if self.extra_left != 0 {
                return Ok(TailEvent::Byte(0xaa));
            }
            self.time = self.time.max(through);
            Ok(TailEvent::Empty)
        }

        fn try_drain(&mut self, through: Tick) -> Result<Progress<()>, Self::Error> {
            self.time = self.time.max(through);
            self.offset = 8;
            self.extra_left = 0;
            assert!(self.cancel_completed);
            self.recovery_drain += 1;
            Ok(Progress::Complete(()))
        }

        fn try_idle(&mut self, from: Tick, through: Tick) -> Result<Progress<()>, Self::Error> {
            if self.cancellation_started {
                assert!(self.cancel_completed);
                self.recovery_idle += 1;
            }
            if self.strict_idle && self.time >= from {
                return Err(());
            }
            self.time = self.time.max(through);
            Ok(Progress::Complete(()))
        }
    }

    fn budget() -> Budget {
        Budget {
            deadline: 1_000_000,
            total_polls: 100_000,
            stage_polls: 20,
        }
    }

    fn make(model: Model) -> Bus<Model> {
        Bus::new(
            Transport::new(model),
            &[Address::new(0).unwrap(), Address::new(1).unwrap()],
            Timing {
                bit: 1,
                gaps: 7,
                margin: 3,
                delivery: 5,
            },
            Echo::Absent,
        )
        .unwrap()
    }

    #[test]
    fn tmc21_surplus_absent() {
        tmc21_surplus(Echo::Absent);
    }

    #[test]
    fn tmc21_surplus_present() {
        tmc21_surplus(Echo::Present);
    }

    fn tmc21_surplus(echo: Echo) {
        for count in [1, 3] {
            let mut bus = make(Model {
                extra: Some((0x06, count)),
                ..Model::default()
            });
            bus.echo = echo;
            bus.initialize(budget()).unwrap();
            assert!(bus
                .read::<Ioin>(Address::new(0).unwrap(), budget())
                .is_err());
            assert_eq!(bus.state(), State::Recovering);
        }
    }

    #[test]
    fn tmc21_surplus_write_uncertain() {
        for echo in [Echo::Absent, Echo::Present] {
            let mut bus = make(Model {
                extra: Some((0x80, 1)),
                ..Model::default()
            });
            bus.echo = echo;
            bus.initialize(budget()).unwrap();
            let address = Address::new(0).unwrap();
            assert!(matches!(
                bus.write(address, Gconf::from_write(0x101).unwrap(), budget()),
                Err(BusError::UncertainWrite(_))
            ));
            assert_eq!(bus.shadow(address, 0).unwrap().accepted, None);
            bus.recover(budget()).unwrap();
            let model = bus.transport.into_inner();
            assert_eq!(
                model.frames.iter().filter(|frame| frame.1 == 0x80).count(),
                1
            );
        }
    }

    #[test]
    fn tmc21_late_cancel() {
        for echo in [Echo::Absent, Echo::Present, Echo::Transcript] {
            let mut bus = make(Model {
                cancel_delay: 1000,
                strict_idle: true,
                ..Model::default()
            });
            bus.echo = echo;
            bus.initialize(budget()).unwrap();
            let mut expired = budget();
            expired.deadline = 1;
            assert!(bus.read::<Ioin>(Address::new(0).unwrap(), expired).is_err());
            assert_eq!(bus.state(), State::Recovering);
            bus.recover(budget()).unwrap();
            assert_eq!(bus.state(), State::Uninitialized);
            bus.initialize(budget()).unwrap();
            assert!(bus.read::<Ioin>(Address::new(0).unwrap(), budget()).is_ok());
        }
    }

    #[test]
    fn tmc21_cancel_pending_and_recovery_budget() {
        for echo in [Echo::Absent, Echo::Present, Echo::Transcript] {
            for (never, short, expected) in [
                (false, false, true),
                (true, false, false),
                (false, true, false),
            ] {
                let mut bus = make(Model {
                    cancel_pending: 2,
                    cancel_never: never,
                    cancel_delay: 1,
                    strict_idle: true,
                    ..Model::default()
                });
                bus.echo = echo;
                bus.initialize(budget()).unwrap();
                // Expire within the outbound write, after accepting its bytes.
                let now = bus.transport.now().unwrap();
                let mut transaction = budget();
                transaction.deadline = now + 20;
                let address = Address::new(0).unwrap();
                assert!(matches!(
                    bus.read::<Ioin>(address, transaction),
                    Err(BusError::Transport(Error::Deadline))
                ));
                let mut recovery = budget();
                if short {
                    recovery.deadline = now + 100;
                }
                let recovered = bus.recover(recovery);
                if expected {
                    assert_eq!(recovered, Ok(()));
                    assert_eq!(bus.state(), State::Uninitialized);
                    bus.initialize(budget()).unwrap();
                    assert!(bus.read::<Ioin>(address, budget()).is_ok());
                } else {
                    assert!(matches!(
                        recovered,
                        Err(BusError::Transport(Error::Deadline | Error::PollBudget))
                    ));
                    assert_eq!(bus.state(), State::Faulted);
                }
                let model = bus.transport.into_inner();
                assert_eq!(model.recovery_drain, usize::from(expected));
                if never {
                    assert_eq!(model.recovery_idle, 0);
                    assert!(!model.cancel_completed);
                }
            }
        }
    }

    #[test]
    fn tmc21_nominal_and_corrupt_reply() {
        for echo in [Echo::Absent, Echo::Present, Echo::Transcript] {
            let address = Address::new(0).unwrap();
            let mut bus = make(Model::default());
            bus.echo = echo;
            bus.initialize(budget()).unwrap();
            assert!(bus.read::<Ioin>(address, budget()).is_ok());
            let mut bus = make(Model {
                diagnostic_fault: Some((0x06, false)),
                ..Model::default()
            });
            bus.echo = echo;
            bus.initialize(budget()).unwrap();
            assert!(matches!(
                bus.read::<Ioin>(address, budget()),
                Err(BusError::Decode(_))
            ));
        }
    }

    #[test]
    fn tmc21_truncated_reply() {
        for echo in [Echo::Absent, Echo::Present, Echo::Transcript] {
            let mut bus = make(Model {
                truncate: true,
                ..Model::default()
            });
            bus.echo = echo;
            bus.initialize(budget()).unwrap();
            assert!(bus
                .read::<Ioin>(Address::new(0).unwrap(), budget())
                .is_err());
            assert_eq!(bus.state(), State::Recovering);
        }
    }

    #[test]
    fn transcript_initializes_and_verifies_typed_write() {
        let mut bus = make(Model::default());
        bus.echo = Echo::Transcript;
        let address = Address::new(0).unwrap();
        bus.initialize(budget()).unwrap();
        bus.write(address, Gconf::from_write(0x101).unwrap(), budget())
            .unwrap();
        assert_eq!(bus.read::<Gconf>(address, budget()).unwrap().raw(), 0x101);
        assert_eq!(bus.state(), State::Ready);
        let model = bus.transport.into_inner();
        assert_eq!(model.counter[0], 4);
        assert_eq!(model.counter[1], 3);
    }

    #[test]
    fn transcript_rejects_malformed_reads_and_requires_recovery() {
        for fault in 0..6 {
            let mut bus = make(Model {
                transcript_fault: Some((0x06, fault)),
                ..Model::default()
            });
            bus.echo = Echo::Transcript;
            bus.initialize(budget()).unwrap();
            let address = Address::new(0).unwrap();
            assert!(bus.read::<Ioin>(address, budget()).is_err());
            assert_eq!(bus.state(), State::Recovering);
            assert!(bus.read::<Ioin>(address, budget()).is_err());
            bus.recover(budget()).unwrap();
            assert_eq!(bus.state(), State::Uninitialized);
        }
    }

    #[test]
    fn transcript_write_failure_is_uncertain_and_never_replayed() {
        for fault in [0, 1, 2, 4, 5] {
            let mut bus = make(Model {
                transcript_fault: Some((0x80, fault)),
                ..Model::default()
            });
            bus.echo = Echo::Transcript;
            bus.initialize(budget()).unwrap();
            let address = Address::new(0).unwrap();
            let value = Gconf::from_write(0x101).unwrap();
            assert!(matches!(
                bus.write(address, value, budget()),
                Err(BusError::UncertainWrite(_))
            ));
            assert_eq!(bus.state(), State::Recovering);
            assert_eq!(bus.shadow(address, 0).unwrap().accepted, None);
            assert!(bus.write(address, value, budget()).is_err());
            bus.recover(budget()).unwrap();
            assert_eq!(bus.shadow(address, 0).unwrap().accepted, None);
            let model = bus.transport.into_inner();
            assert_eq!(
                model.frames.iter().filter(|frame| frame.1 == 0x80).count(),
                1
            );
        }
    }

    #[test]
    fn initialize_all_then_typed_transactions() {
        let address = Address::new(0).unwrap();
        let mut bus = make(Model::default());
        assert_eq!(bus.read::<Ioin>(address, budget()), Err(BusError::State));
        bus.initialize(budget()).unwrap();
        assert_eq!(bus.state(), State::Ready);
        assert_eq!(bus.initial_reset(address), Some(true));
        assert_eq!(
            bus.shadow(address, 3).unwrap().accepted.unwrap().value,
            0x200
        );
        assert_eq!(bus.shadow(address, 3).unwrap().observed, None);
        let value = Gconf::from_write(0x101).unwrap();
        bus.write(address, value, budget()).unwrap();
        let shadow = bus.shadow(address, 0).unwrap();
        assert_eq!(shadow.requested, Some(0x101));
        assert_eq!(shadow.accepted.unwrap().value, 0x101);
        assert_eq!(shadow.observed.unwrap().value, 0x101);
        assert_eq!(bus.read::<Gconf>(address, budget()).unwrap().raw(), 0x101);
        let model = bus.transport.into_inner();
        assert_eq!(
            &model.frames[..4],
            &[(0, 0x83, 0x200), (1, 0x83, 0x200), (0, 6, 0), (1, 6, 0)]
        );
        assert_eq!(
            model.frames.iter().filter(|frame| frame.1 == 0x81).count(),
            2
        );
    }

    #[test]
    fn tmc23_identity_rejects_bad_version_address_and_absence() {
        let address = Address::new(1).unwrap();
        for word in [0x20000004, 0x21000008] {
            let mut model = Model::default();
            model.words[1][6] = word;
            let mut bus = make(model);
            assert_eq!(
                bus.initialize(budget()),
                Err(BusError::IdentityMismatch {
                    address,
                    observed: word,
                })
            );
            assert_eq!(bus.state(), State::Recovering);
            assert_eq!(bus.shadow(address, 6).unwrap().observed, None);
            let model = bus.into_transport().into_inner();
            assert_eq!(
                model.frames,
                [(0, 0x83, 0x200), (1, 0x83, 0x200), (0, 6, 0), (1, 6, 0)]
            );
        }
        let mut bus = make(Model {
            absent_node: Some(1),
            ..Model::default()
        });
        assert!(bus.initialize(budget()).is_err());
        assert_eq!(bus.state(), State::Recovering);
        let model = bus.into_transport().into_inner();
        assert_eq!(model.frames.len(), 4);
    }

    #[test]
    fn tmc23_transcript_missing_node_blocks_initialization() {
        for missing in [0, 1] {
            let mut bus = make(Model {
                absent_node: Some(missing),
                ..Model::default()
            });
            bus.echo = Echo::Transcript;
            assert_eq!(
                bus.initialize(budget()),
                Err(BusError::Transport(Error::TranscriptLength {
                    expected: 12,
                    received: 4,
                }))
            );
            assert_eq!(bus.state(), State::Recovering);
            for raw in [0, 1] {
                let address = Address::new(raw).unwrap();
                for register in [3, 6] {
                    let shadow = bus.shadow(address, register).unwrap();
                    assert_eq!(shadow.accepted, None);
                    assert_eq!(shadow.observed, None);
                }
                assert_eq!(bus.read::<Ioin>(address, budget()), Err(BusError::State));
                assert_eq!(
                    bus.write(address, Gconf::from_write(0x101).unwrap(), budget()),
                    Err(BusError::State)
                );
            }
            assert_eq!(bus.initialize(budget()), Err(BusError::State));
            bus.recover(budget()).unwrap();
            assert_eq!(bus.state(), State::Uninitialized);
            let model = bus.into_transport().into_inner();
            let expected = [(0, 0x83, 0x200), (1, 0x83, 0x200), (0, 6, 0), (1, 6, 0)];
            assert_eq!(model.frames, expected[..3 + missing]);
        }
    }

    #[test]
    fn tmc23_accepted_w1c_can_leave_live_fault() {
        let address = Address::new(0).unwrap();
        let mut bus = make(Model {
            sticky_driver_error: true,
            ..Model::default()
        });
        bus.initialize(budget()).unwrap();
        bus.clear_status(address, GstatClear::new(false, true), budget())
            .unwrap();
        let shadow = bus.shadow(address, 1).unwrap();
        assert_eq!(shadow.accepted, None);
        assert_eq!(shadow.observed.unwrap().value & 2, 2);
        let model = bus.into_transport().into_inner();
        assert_eq!(
            model
                .frames
                .iter()
                .filter(|frame| **frame == (0, 0x81, 2))
                .count(),
            1
        );
    }

    #[test]
    fn counter_wrap_and_all_deltas() {
        for before in 0..=u8::MAX {
            for after in 0..=u8::MAX {
                assert_eq!(
                    Bus::<Model>::verify_delta(before, after).is_ok(),
                    after == before.wrapping_add(1)
                );
            }
        }
        let mut bus = make(Model {
            counter: [253; 4],
            ..Model::default()
        });
        bus.initialize(budget()).unwrap();
        assert_eq!(
            bus.shadow(Address::new(0).unwrap(), 2)
                .unwrap()
                .observed
                .unwrap()
                .value,
            0
        );
    }

    #[test]
    fn lost_write_blocks_ready_and_invalidates() {
        let mut bus = make(Model {
            drop_write: Some(3),
            ..Model::default()
        });
        assert!(matches!(
            bus.initialize(budget()),
            Err(BusError::UncertainWrite(WriteFailure::CounterDelta { .. }))
        ));
        assert_eq!(bus.state(), State::Recovering);
        assert_eq!(
            bus.shadow(Address::new(0).unwrap(), 3).unwrap().accepted,
            None
        );
        bus.recover(budget()).unwrap();
        assert_eq!(bus.state(), State::Uninitialized);
    }

    #[test]
    fn reset_after_write_is_uncertain() {
        let mut bus = make(Model {
            reset_after_write: true,
            ..Model::default()
        });
        assert!(matches!(
            bus.initialize(budget()),
            Err(BusError::UncertainWrite(WriteFailure::ResetDetected(_)))
        ));
        assert_eq!(bus.state(), State::Recovering);
    }

    #[test]
    fn ordinary_write_mismatch_and_w1c_policy() {
        let address = Address::new(0).unwrap();
        let mut bus = make(Model {
            mismatch: true,
            ..Model::default()
        });
        bus.initialize(budget()).unwrap();
        assert_eq!(
            bus.clear_status(address, GstatClear::new(true, false), budget()),
            Err(BusError::ResetClearForbidden)
        );
        bus.clear_status(address, GstatClear::new(false, true), budget())
            .unwrap();
        assert_eq!(bus.shadow(address, 1).unwrap().accepted, None);
        bus.write(address, IholdIrun::from_write(0x1f00).unwrap(), budget())
            .unwrap();
        assert!(matches!(
            bus.write(address, Gconf::from_write(0x101).unwrap(), budget()),
            Err(BusError::UncertainWrite(
                WriteFailure::ReadbackMismatch { .. }
            ))
        ));
        assert_eq!(bus.state(), State::Recovering);
        assert_eq!(bus.shadow(address, 0x10).unwrap().accepted, None);
        assert_eq!(
            bus.shadow(Address::new(1).unwrap(), 3).unwrap().accepted,
            None
        );
        assert_eq!(bus.shadow(address, 0).unwrap().requested, Some(0x101));
        let model = bus.transport.into_inner();
        assert_eq!(
            model.frames.iter().filter(|frame| frame.1 == 0x80).count(),
            1
        );
    }

    #[test]
    fn regression_senddelay_and_empty_w1c() {
        let address = Address::new(0).unwrap();
        let mut bus = make(Model::default());
        bus.initialize(budget()).unwrap();
        let before = bus.shadow(address, 3).unwrap();
        for code in 0..2 {
            assert_eq!(
                bus.write(address, Nodeconf::from_write(code << 8).unwrap(), budget()),
                Err(BusError::UnsafeSenddelay)
            );
        }
        assert_eq!(
            bus.clear_status(address, GstatClear::new(false, false), budget()),
            Err(BusError::EmptyClear)
        );
        assert_eq!(bus.shadow(address, 3).unwrap(), before);
        assert_eq!(bus.state(), State::Ready);
        let model = bus.transport.into_inner();
        assert_eq!(model.counter[0], 3);
        assert_eq!(
            model.frames.iter().filter(|frame| frame.1 == 0x83).count(),
            4
        );
        assert_eq!(
            model.frames.iter().filter(|frame| frame.1 == 0x81).count(),
            2
        );
    }

    #[test]
    fn regression_pin_dependent_readback() {
        let address = Address::new(0).unwrap();
        let mut bus = make(Model {
            pin_mres: Some(5),
            spread: true,
            ..Model::default()
        });
        bus.initialize(budget()).unwrap();
        bus.write(address, Gconf::from_write(0x101).unwrap(), budget())
            .unwrap();
        assert_eq!(
            bus.shadow(address, 0).unwrap().observed.unwrap().value,
            0x105
        );
        let chop = Chopconf::from_write(0x10010053).unwrap();
        bus.write(address, chop, budget()).unwrap();
        assert_eq!(
            bus.shadow(address, 0x6c).unwrap().accepted.unwrap().value,
            0x10010053
        );
        assert_eq!(
            bus.shadow(address, 0x6c).unwrap().observed.unwrap().value,
            0x15010053
        );
        bus.write(address, Gconf::from_write(0x181).unwrap(), budget())
            .unwrap();
        bus.write(address, chop, budget()).unwrap();
        assert_eq!(
            bus.shadow(address, 0x6c).unwrap().observed.unwrap().value,
            0x10010053
        );
    }

    #[test]
    fn regression_ifcnt_reserved() {
        let address = Address::new(0).unwrap();
        let mut bus = make(Model {
            counter_extra: 0x100,
            ..Model::default()
        });
        assert!(
            matches!(bus.initialize(budget()), Err(BusError::InvalidCounterWord(word)) if word & 0x100 != 0)
        );
        assert_eq!(bus.shadow(address, 2).unwrap().observed, None);

        let mut bus = make(Model {
            counter_extra: 0x100,
            counter_extra_after_target: true,
            ..Model::default()
        });
        bus.initialize(budget()).unwrap();
        assert!(
            matches!(bus.write(address, IholdIrun::from_write(0x1f00).unwrap(), budget()), Err(BusError::UncertainWrite(WriteFailure::InvalidCounterWord(word))) if word & 0x100 != 0)
        );
        assert_eq!(bus.shadow(address, 2).unwrap().observed, None);
        assert_eq!(bus.shadow(address, 0x10).unwrap().accepted, None);
    }

    #[test]
    fn regression_target_tx_uncertainty() {
        let address = Address::new(0).unwrap();
        for error in [false, true] {
            let mut bus = make(Model {
                tx_fault: Some(error),
                ..Model::default()
            });
            bus.initialize(budget()).unwrap();
            let result = bus.write(address, IholdIrun::from_write(0x1f00).unwrap(), budget());
            if error {
                assert_eq!(
                    result,
                    Err(BusError::UncertainWrite(WriteFailure::Transport(
                        Error::Adapter(())
                    )))
                );
            } else {
                assert_eq!(result, Err(BusError::Transport(Error::PollBudget)));
            }
            assert_eq!(bus.state(), State::Recovering);
            assert_eq!(bus.shadow(address, 0x10).unwrap().accepted, None);
        }
    }

    #[test]
    fn regression_final_reset_sweep() {
        let address = Address::new(0).unwrap();
        let mut bus = make(Model {
            reset_earlier_on_node1: true,
            ..Model::default()
        });
        assert_eq!(
            bus.initialize(budget()),
            Err(BusError::ResetDetected(address))
        );
        assert_eq!(bus.state(), State::Recovering);
        for node in 0..2 {
            assert_eq!(
                bus.shadow(Address::new(node).unwrap(), 3).unwrap().accepted,
                None
            );
        }
    }

    fn motor_config() -> PreparedConfig {
        MotorConfig {
            sense_microohms: 110_000,
            vsense: Vsense::High,
            reference: Reference::Internal,
            clock_hz: 12_000_000,
            run_rms_microamps: 900_000,
            hold_rms_microamps: 450_000,
            microsteps: 16,
            interpolate: true,
            reverse: false,
            chopper: ChopperMode::StealthChop {
                upper_step_millihz: None,
            },
            motion: MotionMode::StepDir {
                double_edge: false,
                filter: true,
            },
            powerdown_min_microseconds: 50_000,
            hold_delay_min_microseconds: 0,
            chopconf: Chopconf::from_write(0x10010053).unwrap(),
            pwmconf: Pwmconf::from_write(0xc10d0024).unwrap(),
            stall: None,
        }
        .prepare()
        .unwrap()
    }

    #[test]
    fn tmc23_config_rejects_mode_mismatch_with_spread_low() {
        let address = Address::new(0).unwrap();
        let mut model = Model {
            spread: true,
            ..Model::default()
        };
        model.words[0][6] = 0x21000001;
        let mut bus = make(model);
        bus.initialize(budget()).unwrap();
        assert!(matches!(
            bus.apply_config(address, &motor_config(), budget()),
            Err(ApplyError {
                stage: Stage::Global,
                confirmed_writes: 4,
                cause: ApplyCause::Bus(BusError::UncertainWrite(WriteFailure::ReadbackMismatch {
                    mask: 4,
                    ..
                }))
            })
        ));
        assert_eq!(bus.state(), State::Recovering);
        let model = bus.into_transport().into_inner();
        assert!(!model.frames.iter().any(|frame| frame.1 == 0x90));
    }

    #[test]
    fn config_order_and_other_node() {
        let address = Address::new(0).unwrap();
        let mut model = Model::default();
        model.words[0][6] = 0x21000001;
        let mut bus = make(model);
        bus.initialize(budget()).unwrap();
        let other = bus.shadow(Address::new(1).unwrap(), 3);
        let config = motor_config();
        assert_eq!(
            bus.apply_config(address, &config, budget()),
            Ok(AppliedConfig {
                confirmed_writes: 13
            })
        );
        assert_eq!(bus.state(), State::Ready);
        assert_eq!(bus.shadow(Address::new(1).unwrap(), 3), other);
        assert_eq!(
            bus.shadow(address, 0x6c).unwrap().accepted.unwrap().value,
            config.chopconf().raw()
        );
        let model = bus.transport.into_inner();
        let writes: Vec<_> = model
            .frames
            .iter()
            .filter(|frame| frame.0 == 0 && frame.1 & 0x80 != 0)
            .copied()
            .collect();
        let actual: Vec<_> = writes[3..].iter().map(|frame| frame.1).collect();
        assert_eq!(
            actual,
            [0xa2, 0xec, 0xc2, 0x94, 0x80, 0x90, 0x91, 0xf0, 0x93, 0xc0, 0x94, 0xc2, 0xec]
        );
        assert_eq!(writes[3].2, 0);
        assert_eq!(writes[4].2 & 15, 0);
        assert_eq!(writes.last().unwrap().2, config.chopconf().raw());
        assert_eq!(model.counter[1], 3);
    }

    #[test]
    fn config_preflight_and_partial_failure() {
        let address = Address::new(0).unwrap();
        let mut bus = make(Model::default());
        let config = motor_config();
        assert!(matches!(
            bus.apply_config(address, &config, budget()),
            Err(ApplyError {
                stage: Stage::Preflight,
                confirmed_writes: 0,
                cause: ApplyCause::Bus(BusError::State)
            })
        ));
        bus.initialize(budget()).unwrap();
        assert!(matches!(
            bus.apply_config(address, &config, budget()),
            Err(ApplyError {
                stage: Stage::Preflight,
                confirmed_writes: 0,
                cause: ApplyCause::EnablePinActive
            })
        ));
        assert_eq!(bus.state(), State::Ready);
        assert_eq!(bus.transport.into_inner().counter[0], 3);

        let mut model = Model {
            drop_write: Some(0x10),
            ..Model::default()
        };
        model.words[0][6] = 0x21000001;
        let mut bus = make(model);
        bus.initialize(budget()).unwrap();
        assert!(matches!(
            bus.apply_config(address, &config, budget()),
            Err(ApplyError {
                stage: Stage::Current,
                confirmed_writes: 5,
                cause: ApplyCause::Bus(BusError::UncertainWrite(WriteFailure::CounterDelta { .. }))
            })
        ));
        assert_eq!(bus.state(), State::Recovering);
        assert_eq!(bus.shadow(address, 0).unwrap().accepted, None);
        let model = bus.transport.into_inner();
        assert_eq!(
            model.frames.iter().filter(|frame| frame.1 == 0x90).count(),
            1
        );
        assert!(!model.frames.iter().any(|frame| frame.1 == 0x91));
    }

    #[test]
    fn config_shared_budget() {
        let address = Address::new(0).unwrap();
        let mut model = Model::default();
        model.words[0][6] = 0x21000001;
        let mut bus = make(model);
        bus.initialize(budget()).unwrap();
        let error = bus
            .apply_config(
                address,
                &motor_config(),
                Budget {
                    total_polls: 2_000,
                    ..budget()
                },
            )
            .unwrap_err();
        assert!(error.confirmed_writes < 13);
        assert_eq!(bus.state(), State::Recovering);
        assert!(matches!(
            error.cause,
            ApplyCause::Bus(
                BusError::Transport(Error::PollBudget)
                    | BusError::UncertainWrite(WriteFailure::Transport(Error::PollBudget))
            )
        ));
    }

    #[test]
    fn config_sequence_exhaustion_invalidates_partial_application() {
        let address = Address::new(0).unwrap();
        let other = Address::new(1).unwrap();
        let mut model = Model::default();
        model.words[0][6] = 0x21000001;
        let mut bus = make(model);
        bus.initialize(budget()).unwrap();
        bus.sequence = u64::MAX - 3;
        assert_eq!(
            bus.apply_config(address, &motor_config(), budget()),
            Err(ApplyError {
                stage: Stage::DisableCoolstep,
                confirmed_writes: 2,
                cause: ApplyCause::Bus(BusError::EpochExhausted),
            })
        );
        assert_eq!(bus.state(), State::Recovering);
        assert_eq!(bus.shadow(address, 0x6c).unwrap().accepted, None);
        assert_eq!(bus.shadow(other, 3).unwrap().accepted, None);
        assert_eq!(bus.shadow(address, 0x6c).unwrap().observed, None);
        let model = bus.transport.into_inner();
        assert_eq!(model.counter[0], 5);
        assert!(!model.frames.iter().any(|frame| frame.1 == 0xc2));
    }

    #[test]
    fn diagnostic_acquisition_order_and_evidence() {
        let address = Address::new(0).unwrap();
        let other = Address::new(1).unwrap();
        let mut model = Model::default();
        model.words[0][0x6f] = 0x401f0001;
        model.words[0][6] = 0x21000001;
        model.words[0][0x41] = 510;
        let mut bus = make(model);
        bus.initialize(budget()).unwrap();
        let other_shadow = bus.shadow(other, 3);
        let snapshot = bus.diagnostics(address, budget()).unwrap();
        assert_eq!(snapshot.address(), address);
        assert_eq!(snapshot.epoch(), bus.epoch);
        assert_eq!(snapshot.sequence(), bus.sequence);
        assert_eq!(snapshot.raw().driver.raw(), 0x401f0001);
        assert_eq!(snapshot.raw().pins.raw(), 0x21000001);
        assert_eq!(snapshot.raw().stall.value(), 510);
        assert_eq!(bus.shadow(other, 3), other_shadow);
        for register in [1, 0x6f, 6, 0x41, 0x12, 0x6a, 0x6b, 0x71, 0x72] {
            let sample = bus.shadow(address, register).unwrap().observed.unwrap();
            assert_eq!(sample.epoch, snapshot.epoch());
            assert_eq!(sample.sequence, snapshot.sequence());
        }
        let model = bus.transport.into_inner();
        let actual: Vec<_> = model.frames[model.frames.len() - 10..]
            .iter()
            .map(|frame| (frame.0, frame.1))
            .collect();
        assert_eq!(
            actual,
            [
                (0, 1),
                (0, 0x6f),
                (0, 6),
                (0, 0x41),
                (0, 0x12),
                (0, 0x6a),
                (0, 0x6b),
                (0, 0x71),
                (0, 0x72),
                (0, 1)
            ]
        );
        assert_eq!(model.counter[0], 3);
        assert_eq!(model.counter[1], 3);
    }

    #[test]
    fn diagnostics_abort_without_publishing() {
        let address = Address::new(0).unwrap();
        for reset in [false, true] {
            let mut bus = make(Model {
                diagnostic_fault: Some((0x41, reset)),
                ..Model::default()
            });
            assert_eq!(bus.diagnostics(address, budget()), Err(BusError::State));
            bus.initialize(budget()).unwrap();
            let result = bus.diagnostics(address, budget());
            if reset {
                assert_eq!(result, Err(BusError::ResetDetected(address)));
            } else {
                assert!(matches!(result, Err(BusError::Decode(_))));
            }
            assert_eq!(bus.state(), State::Recovering);
            assert_eq!(bus.shadow(address, 0x6f).unwrap().observed, None);
            assert_eq!(bus.shadow(address, 3).unwrap().accepted, None);
            let model = bus.transport.into_inner();
            assert_eq!(model.counter[0], 3);
            assert_eq!(model.frames.last().unwrap().1, if reset { 1 } else { 0x41 });
        }
    }

    #[test]
    fn diagnostics_cumulative_budget() {
        let address = Address::new(0).unwrap();
        let mut bus = make(Model::default());
        bus.initialize(budget()).unwrap();
        assert_eq!(
            bus.diagnostics(
                address,
                Budget {
                    total_polls: 500,
                    ..budget()
                }
            ),
            Err(BusError::Transport(Error::PollBudget))
        );
        assert_eq!(bus.state(), State::Recovering);
        assert_eq!(bus.shadow(address, 0x6f).unwrap().observed, None);
        let model = bus.transport.into_inner();
        assert_eq!(model.counter[0], 3);
        assert!(!model.frames.iter().any(|frame| frame.1 == 0x72));
    }
}

#[cfg(test)]
mod stored_shadow_tests {
    use super::*;

    #[test]
    fn tmc24_storage_preserves_all_validity_combinations_and_full_sequences() {
        for epoch in [1, u64::MAX] {
            for sequence in [0, 1, u64::MAX] {
                for mask in 0..8 {
                    let mut stored = StoredShadow::EMPTY;
                    let mut expected = Shadow::default();
                    if mask & 1 != 0 {
                        stored.request(0);
                        expected.requested = Some(0);
                    }
                    if mask & 2 != 0 {
                        stored.accept(u32::MAX, sequence);
                        expected.accepted = Some(Sample {
                            value: u32::MAX,
                            epoch,
                            sequence,
                        });
                    }
                    if mask & 4 != 0 {
                        stored.observe(0, u64::MAX - sequence);
                        expected.observed = Some(Sample {
                            value: 0,
                            epoch,
                            sequence: u64::MAX - sequence,
                        });
                    }
                    assert_eq!(stored.snapshot(epoch), expected);
                    stored.invalidate_observation();
                    expected.observed = None;
                    assert_eq!(stored.snapshot(epoch), expected);
                    stored.invalidate_evidence();
                    expected.accepted = None;
                    assert_eq!(stored.snapshot(epoch), expected);
                    // A fresh epoch cannot re-label old evidence. Initialize
                    // replaces each stored slot with EMPTY before reuse.
                    assert_eq!(StoredShadow::EMPTY.snapshot(epoch), Shadow::default());
                }
            }
        }
    }
}
