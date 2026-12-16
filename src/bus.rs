//! Serialized initialization-only UART bus. Ordinary traffic is not exposed.

use crate::{
    address::Address,
    datagram::{write_request, RegisterAddress},
    decoder::{DecodeError, Decoder, Event},
    transport::{Echo, Error, Limit, Tick, Timing, Transport, Uart},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Uninitialized,
    Initializing,
    Recovering,
    Faulted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BusError<E> {
    Topology,
    Timing,
    State,
    Transport(Error<E>),
    Decode(DecodeError),
    UnexpectedReply,
    Encoding,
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

/// Exclusive bus owner. Fixed topology and fixed timing for its lifetime.
/// The application must keep ENN high and independently establish a stable
/// topology, initial electrical quiescence and the adapter timing contract.
/// Faulted has no reset API: explicit external reinitialization is required.
pub struct Bus<U> {
    transport: Transport<U>,
    timing: Timing,
    echo: Echo,
    topology: u8,
    state: State,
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
        Ok(Self {
            transport,
            timing,
            echo,
            topology,
            state: State::Uninitialized,
        })
    }

    pub const fn state(&self) -> State {
        self.state
    }

    /// Bootstrap all enumerated nodes in ascending address order. Success
    /// means only that unconfirmed NODECONF writes and guards completed.
    /// No ordinary register access or Ready state exists at this stage.
    pub fn bootstrap(&mut self, budget: Budget) -> Result<(), BusError<U::Error>> {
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

    fn guard(&mut self, end: Tick, session: &mut Session) -> Result<(), BusError<U::Error>> {
        let (wire, _, recovery) = self.windows(end)?;
        let idle_end = recovery
            .checked_sub(self.timing.delivery)
            .ok_or(BusError::Timing)?;
        let limit = session.limit(session.budget.deadline)?;
        self.transport
            .idle(wire, idle_end, limit)
            .map_err(Self::transport_error)?;
        let limit = session.limit(session.budget.deadline)?;
        self.transport
            .drain(recovery, limit)
            .map_err(Self::transport_error)
    }

    // Private raw exchange; no production caller can issue arbitrary traffic.
    // The test harness exercises reads; TMC-07 will introduce typed probes.
    fn exchange(
        &mut self,
        frame: &[u8],
        expected: Option<RegisterAddress>,
        session: &mut Session,
    ) -> Result<Option<u32>, BusError<U::Error>> {
        let limit = session.limit(session.budget.deadline)?;
        self.transport
            .arm_rx(limit)
            .map_err(Self::transport_error)?;
        let limit = session.limit(session.budget.deadline)?;
        self.transport
            .write_all(frame, limit)
            .map_err(Self::transport_error)?;
        let limit = session.limit(session.budget.deadline)?;
        let end = self
            .transport
            .tx_complete(limit)
            .map_err(Self::transport_error)?;
        let (_, delivery, _) = self.windows(end)?;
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
        self.guard(end, session)?;
        Ok(value)
    }

    /// Recover after a failed bootstrap, without automatic replay.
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
        self.guard(end, session)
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
