//! Public API lifecycle test with a simulated two-node UART.
//! The simulator is not an embedded adapter or a physical timing proof.
use std::{cell::RefCell, rc::Rc};

use rust_tmc2209::{
    address::Address,
    bus::{Budget, Bus, BusError, State},
    config::{ChopperMode, MotionMode, MotorConfig},
    helpers::{
        current::{Reference, Vsense},
        velocity,
    },
    registers::{Chopconf, Gconf, Gstat, Pwmconf, Vactual},
    transport::{Echo, EchoEvent, Progress, Tick, Timing, TranscriptEvent, Transport, Uart},
};

struct Model {
    words: [[u32; 128]; 2],
    counters: [u8; 2],
    frames: Vec<(u8, u8, u32)>,
    lose_confirmation: bool,
    suppress_reply: bool,
    polls: Vec<&'static str>,
}

impl Default for Model {
    fn default() -> Self {
        let mut words = [[0; 128]; 2];
        for (address, node) in words.iter_mut().enumerate() {
            node[1] = 1;
            node[6] = 0x21000001 | ((address as u32) << 2);
            node[0x41] = 200;
        }
        Self {
            words,
            counters: [254; 2],
            frames: Vec::new(),
            lose_confirmation: false,
            suppress_reply: false,
            polls: Vec::new(),
        }
    }
}

struct Adapter {
    configuration: Option<(Timing, Echo)>,
    model: Rc<RefCell<Model>>,
    now: Tick,
    end: Tick,
    armed: bool,
    reply: [u8; 8],
    offset: usize,
    request: Vec<u8>,
    echo_offset: usize,
}

// Independent bit-serial CRC formulation: reverse the input byte and
// perform an ordinary MSB-first polynomial division.
fn crc(bytes: &[u8]) -> u8 {
    let mut remainder = 0u8;
    for byte in bytes {
        remainder ^= byte.reverse_bits();
        for _ in 0..8 {
            remainder = if remainder & 0x80 != 0 {
                (remainder << 1) ^ 7
            } else {
                remainder << 1
            };
        }
    }
    remainder
}

impl Uart for Adapter {
    type Error = ();

    fn configuration(&self) -> Option<(Timing, Echo)> {
        self.configuration
    }

    fn now(&mut self) -> Tick {
        self.now
    }

    fn arm_rx(&mut self) -> Result<(), Self::Error> {
        self.model.borrow_mut().polls.push("arm");
        self.armed = true;
        self.offset = 8;
        Ok(())
    }

    fn try_write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
        self.model.borrow_mut().polls.push("write");
        assert!(self.armed);
        self.armed = false;
        self.request = bytes.to_vec();
        self.echo_offset = 0;
        assert!(bytes.len() == 4 || bytes.len() == 8);
        assert_eq!(bytes[0], 5);
        assert_eq!(crc(&bytes[..bytes.len() - 1]), bytes[bytes.len() - 1]);
        let node = usize::from(bytes[1]);
        let register = usize::from(bytes[2] & 0x7f);
        let mut model = self.model.borrow_mut();
        self.now += bytes.len() as u64 * 10;
        self.end = self.now;
        if bytes.len() == 8 {
            assert_ne!(bytes[2] & 0x80, 0);
            assert_ne!(register, 4);
            let value = u32::from_be_bytes(bytes[3..7].try_into().unwrap());
            model.frames.push((bytes[1], bytes[2], value));
            model.counters[node] = model.counters[node].wrapping_add(1);
            if register == 1 {
                model.words[node][1] &= !value;
            } else {
                model.words[node][register] = value;
            }
            if register == 0x22 && value != 0 && model.lose_confirmation {
                model.lose_confirmation = false;
                model.suppress_reply = true;
            }
        } else {
            assert_eq!(bytes[2] & 0x80, 0);
            model.frames.push((bytes[1], bytes[2], 0));
            if model.suppress_reply {
                model.suppress_reply = false;
            } else {
                let value = if register == 2 {
                    u32::from(model.counters[node])
                } else {
                    model.words[node][register]
                };
                let [a, b, c, d] = value.to_be_bytes();
                self.reply = [5, 255, bytes[2], a, b, c, d, 0];
                self.reply[7] = crc(&self.reply[..7]);
                self.offset = 0;
            }
        }
        Ok(bytes.len())
    }

    fn try_read(&mut self, bytes: &mut [u8]) -> Result<usize, Self::Error> {
        self.model.borrow_mut().polls.push("read");
        if self.offset == 8 {
            self.now += 1;
            return Ok(0);
        }
        bytes[0] = self.reply[self.offset];
        self.offset += 1;
        Ok(1)
    }

    fn try_echo(&mut self) -> Result<EchoEvent, Self::Error> {
        self.model.borrow_mut().polls.push("echo");
        if let Some(&byte) = self.request.get(self.echo_offset) {
            self.echo_offset += 1;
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
    ) -> Result<TranscriptEvent, Self::Error> {
        self.model.borrow_mut().polls.push("transcript");
        assert!(from <= idle_through && idle_through <= delivery_through);
        self.now = self.now.max(delivery_through);
        let mut captured = self.request.clone();
        captured.extend_from_slice(&self.reply[self.offset..]);
        self.offset = 8;
        bytes[..captured.len()].copy_from_slice(&captured);
        Ok(TranscriptEvent::Complete(captured.len()))
    }

    fn try_tx_complete(&mut self) -> Result<Progress<Tick>, Self::Error> {
        self.model.borrow_mut().polls.push("complete");
        Ok(Progress::Complete(self.end))
    }

    fn try_cancel(&mut self) -> Result<Progress<Tick>, Self::Error> {
        self.model.borrow_mut().polls.push("cancel");
        Ok(Progress::Complete(self.end))
    }

    fn try_finish_rx(
        &mut self,
        through: Tick,
    ) -> Result<rust_tmc2209::transport::TailEvent, Self::Error> {
        self.model.borrow_mut().polls.push("finish");
        use rust_tmc2209::transport::TailEvent;
        if self.offset < self.reply.len() {
            return Ok(TailEvent::Byte(self.reply[self.offset]));
        }
        self.now = self.now.max(through);
        Ok(TailEvent::Empty)
    }

    fn try_drain(&mut self, through: Tick) -> Result<Progress<()>, Self::Error> {
        self.model.borrow_mut().polls.push("drain");
        self.now = self.now.max(through);
        self.offset = 8;
        Ok(Progress::Complete(()))
    }

    fn try_idle(&mut self, from: Tick, through: Tick) -> Result<Progress<()>, Self::Error> {
        self.model.borrow_mut().polls.push("idle");
        assert!(from <= through);
        self.now = self.now.max(through);
        Ok(Progress::Complete(()))
    }
}

fn budget() -> Budget {
    Budget {
        deadline: 10_000_000,
        total_polls: 100_000,
        stage_polls: 20,
    }
}

fn config(motion: MotionMode) -> MotorConfig {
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
        motion,
        powerdown_min_microseconds: 50_000,
        hold_delay_min_microseconds: 25_000,
        chopconf: Chopconf::from_write(0x10010053).unwrap(),
        pwmconf: Pwmconf::from_write(0xc10d0024).unwrap(),
        stall: None,
    }
}

#[test]
fn public_api_lifecycle() {
    let model = Rc::new(RefCell::new(Model::default()));
    let adapter = Adapter {
        configuration: None,
        model: Rc::clone(&model),
        now: 0,
        end: 0,
        armed: false,
        reply: [0; 8],
        offset: 8,
        request: Vec::new(),
        echo_offset: 0,
    };
    let a = Address::new(0).unwrap();
    let b = Address::new(1).unwrap();
    let mut bus = Bus::new(
        Transport::new(adapter),
        &[a, b],
        Timing {
            bit: 1,
            gaps: 7,
            margin: 3,
            delivery: 5,
        },
        Echo::Absent,
    )
    .unwrap();
    assert_eq!(bus.read::<Gconf>(a, budget()), Err(BusError::State));
    bus.initialize(budget()).unwrap();
    assert_eq!(bus.state(), State::Ready);

    let internal = config(MotionMode::InternalVelocity).prepare().unwrap();
    let external = config(MotionMode::StepDir {
        double_edge: false,
        filter: true,
    })
    .prepare()
    .unwrap();
    assert_eq!(
        bus.apply_config(a, &internal, budget())
            .unwrap()
            .confirmed_writes,
        13
    );
    bus.apply_config(b, &external, budget()).unwrap();
    assert_eq!(model.borrow().words[0][0x22], 0);
    assert_eq!(model.borrow().words[1][0x22], 0);
    assert_eq!(model.borrow().words[0][0x10], 0x20f07);

    let speed = velocity::from_milli_rpm(60_000, 12_000_000, 200, 16).unwrap();
    let command = Vactual::from_write(0)
        .unwrap()
        .with_velocity(speed.code())
        .unwrap();
    bus.write(a, command, budget()).unwrap();
    assert_eq!(model.borrow().words[0][0x22], 4474);
    assert_eq!(model.borrow().words[1][0x22], 0);
    let first = bus.diagnostics(a, budget()).unwrap();
    assert_eq!(first.address(), a);
    assert_eq!(first.raw().stall.value(), 200);
    assert_eq!(bus.diagnostics(b, budget()).unwrap().address(), b);

    // Target write accepted, confirmation lost. No physical motion occurs
    // in this model; real motion inhibition is an application obligation.
    model.borrow_mut().lose_confirmation = true;
    assert!(matches!(
        bus.write(a, command, budget()),
        Err(BusError::UncertainWrite(_))
    ));
    assert_eq!(bus.state(), State::Recovering);
    assert_eq!(bus.shadow(a, 0x22).unwrap().accepted, None);
    assert_eq!(bus.shadow(b, 0x10).unwrap().accepted, None);
    let frame_count = model.borrow().frames.len();
    assert_eq!(bus.diagnostics(b, budget()), Err(BusError::State));
    assert_eq!(model.borrow().frames.len(), frame_count);

    bus.recover(budget()).unwrap();
    assert_eq!(bus.state(), State::Uninitialized);
    bus.initialize(budget()).unwrap();
    assert_eq!(bus.shadow(a, 0x22).unwrap().accepted, None);
    bus.apply_config(a, &internal, budget()).unwrap();
    bus.apply_config(b, &external, budget()).unwrap();
    assert_eq!(model.borrow().words[0][0x22], 0);
    let second = bus.diagnostics(a, budget()).unwrap();
    assert!(second.epoch() > first.epoch());
    bus.write(a, command, budget()).unwrap();
    assert_eq!(model.borrow().words[0][0x22], 4474);
    bus.write(a, Vactual::from_write(0).unwrap(), budget())
        .unwrap();
    assert_eq!(model.borrow().words[0][0x22], 0);
}

#[test]
fn fixed_adapter_profile_is_checked_before_bus_io() {
    let model = Rc::new(RefCell::new(Model::default()));
    let address = Address::new(0).unwrap();
    let timing = Timing {
        bit: 5,
        gaps: 7,
        margin: 3,
        delivery: 5,
    };
    let modes = [Echo::Absent, Echo::Present, Echo::Transcript];
    for actual in modes {
        for requested in modes {
            let adapter = Adapter {
                configuration: Some((timing, actual)),
                model: Rc::clone(&model),
                now: 0,
                end: 0,
                armed: false,
                reply: [0; 8],
                offset: 8,
                request: Vec::new(),
                echo_offset: 0,
            };
            let result = Bus::new(Transport::new(adapter), &[address], timing, requested);
            if actual == requested {
                assert!(result.is_ok());
            } else {
                assert!(matches!(result, Err(BusError::AdapterConfiguration)));
            }
        }
        for mismatch in [
            Timing { bit: 6, ..timing },
            Timing { gaps: 8, ..timing },
            Timing {
                margin: 4,
                ..timing
            },
            Timing {
                delivery: 6,
                ..timing
            },
        ] {
            let adapter = Adapter {
                configuration: Some((timing, actual)),
                model: Rc::clone(&model),
                now: 0,
                end: 0,
                armed: false,
                reply: [0; 8],
                offset: 8,
                request: Vec::new(),
                echo_offset: 0,
            };
            assert!(matches!(
                Bus::new(Transport::new(adapter), &[address], mismatch, actual),
                Err(BusError::AdapterConfiguration)
            ));
        }
    }
    assert!(model.borrow().frames.is_empty());
}

// Adapter call trace is external to Transport/Session: clock observations are
// deliberately excluded (the public budget counts adapter operations).
fn measured_bus() -> (Bus<Adapter>, Rc<RefCell<Model>>) {
    measured_bus_with_echo(Echo::Absent)
}

fn measured_bus_with_echo(echo: Echo) -> (Bus<Adapter>, Rc<RefCell<Model>>) {
    let (mut bus, model) = uninitialized_bus(echo);
    bus.initialize(budget()).unwrap();
    model.borrow_mut().polls.clear();
    model.borrow_mut().frames.clear();
    (bus, model)
}

fn uninitialized_bus(echo: Echo) -> (Bus<Adapter>, Rc<RefCell<Model>>) {
    let model = Rc::new(RefCell::new(Model::default()));
    let adapter = Adapter {
        configuration: None,
        model: Rc::clone(&model),
        now: 0,
        end: 0,
        armed: false,
        reply: [0; 8],
        offset: 8,
        request: Vec::new(),
        echo_offset: 0,
    };
    let bus = Bus::new(
        Transport::new(adapter),
        &[Address::new(0).unwrap(), Address::new(1).unwrap()],
        Timing {
            bit: 1,
            gaps: 7,
            margin: 3,
            delivery: 5,
        },
        echo,
    )
    .unwrap();
    (bus, model)
}

fn total(polls: u32) -> Budget {
    Budget {
        total_polls: polls,
        ..budget()
    }
}

#[test]
fn tmc24_budget_boundaries_and_actual_calls() {
    let a = Address::new(0).unwrap();
    // Hand-derived stage traces for Absent: ARM, WRITE, TX, zero-call ECHO,
    // eight one-byte reads, IDLE, FINISH. A write omits the eight reads.
    let read_trace = [
        "arm", "write", "complete", "read", "read", "read", "read", "read", "read", "read", "read",
        "idle", "finish",
    ];
    let write_trace = ["arm", "write", "complete", "idle", "finish"];
    for (name, boundary, expected) in [
        ("GSTAT", 261, read_trace.to_vec()),
        ("GCONF", 821, read_trace.repeat(3)),
        ("diagnostics", 2781, read_trace.repeat(10)),
        (
            "VACTUAL",
            1221,
            [
                read_trace.repeat(2),
                write_trace.to_vec(),
                read_trace.repeat(2),
            ]
            .concat(),
        ),
    ] {
        for polls in [0, 1, boundary - 1, boundary, boundary + 19, 100_000] {
            let (mut bus, model) = measured_bus();
            let result = match name {
                "GSTAT" => bus.read::<Gstat>(a, total(polls)).map(|_| ()),
                "GCONF" => bus.read::<Gconf>(a, total(polls)).map(|_| ()),
                "diagnostics" => bus.diagnostics(a, total(polls)).map(|_| ()),
                _ => bus.write(a, Vactual::from_write(1).unwrap(), total(polls)),
            };
            let m = model.borrow();
            assert!(m.polls.len() <= polls as usize);
            assert_eq!(result.is_ok(), polls >= boundary, "{name}, {polls}");
            if result.is_ok() {
                assert_eq!(m.polls, expected);
                assert_eq!(bus.state(), State::Ready);
            } else {
                assert_eq!(bus.state(), State::Recovering);
                assert!(expected.starts_with(&m.polls));
            }
            println!(
                "{name} total={polls} calls={} result={result:?}",
                m.polls.len()
            );
        }
    }
}

#[test]
fn tmc24_uncertain_write_and_recovery_budget() {
    let a = Address::new(0).unwrap();
    for allowance in [0, 1, 40, 41, 60, 100_000] {
        let (mut bus, model) = measured_bus();
        model.borrow_mut().lose_confirmation = true;
        let result = bus.write(a, Vactual::from_write(1).unwrap(), budget());
        assert!(matches!(result, Err(BusError::UncertainWrite(_))));
        assert_eq!(bus.state(), State::Recovering);
        assert_eq!(model.borrow().polls.len(), 54);
        assert_eq!(
            model.borrow().frames.iter().filter(|f| f.1 == 0xa2).count(),
            1
        );
        assert_eq!(
            bus.write(a, Vactual::from_write(1).unwrap(), budget()),
            Err(BusError::State)
        );
        model.borrow_mut().polls.clear();
        let recovery = bus.recover(total(allowance));
        let m = model.borrow();
        assert_eq!(recovery.is_ok(), allowance >= 41);
        assert_eq!(
            bus.state(),
            if allowance >= 41 {
                State::Uninitialized
            } else {
                State::Faulted
            }
        );
        assert!(m.polls.len() <= allowance as usize);
        assert!(["cancel", "idle", "drain"].starts_with(&m.polls));
        if recovery.is_ok() {
            assert_eq!(m.polls, ["cancel", "idle", "drain"]);
        }
        assert_eq!(m.frames.iter().filter(|f| f.1 == 0xa2).count(), 1);
        println!(
            "uncertain calls=54 recovery total={allowance} calls={} result={recovery:?}",
            m.polls.len()
        );
    }
}

#[test]
fn tmc24_public_mirror_provenance_across_epochs() {
    use rust_tmc2209::driver::{Sample, Shadow};
    let a = Address::new(0).unwrap();
    let b = Address::new(1).unwrap();
    let (mut bus, model) = measured_bus();
    let stamp = |value, epoch, sequence| {
        Some(Sample {
            value,
            epoch,
            sequence,
        })
    };
    assert_eq!(bus.shadow(a, 3).unwrap().accepted, stamp(512, 1, 0));
    assert_eq!(bus.shadow(a, 0), Some(Shadow::default()));
    assert_eq!(bus.shadow(Address::new(2).unwrap(), 0), None);
    bus.write(a, Gconf::from_write(0x101).unwrap(), budget())
        .unwrap();
    bus.read::<Gconf>(b, budget()).unwrap();
    model.borrow_mut().words[0][0] = 0x180;
    bus.read::<Gconf>(a, budget()).unwrap();
    let independent = Shadow {
        requested: Some(0x101),
        accepted: stamp(0x101, 1, 1),
        observed: stamp(0x180, 1, 3),
    };
    assert_eq!(bus.shadow(a, 0), Some(independent));
    assert_eq!(
        bus.shadow(b, 0),
        Some(Shadow {
            requested: None,
            accepted: None,
            observed: stamp(0, 1, 2)
        })
    );
    bus.write(b, Gconf::from_write(0).unwrap(), budget())
        .unwrap();
    assert_eq!(bus.shadow(a, 0), Some(independent));
    assert_eq!(bus.shadow(b, 0).unwrap().accepted, stamp(0, 1, 4));
    assert_eq!(bus.shadow(b, 0).unwrap().requested, Some(0));
    assert_eq!(bus.shadow(b, 6).unwrap().observed, None);
    assert_eq!(bus.shadow(a, 6).unwrap().observed, None); // A's preceding write invalidated its IOIN.
    model.borrow_mut().lose_confirmation = true;
    assert!(matches!(
        bus.write(a, Vactual::from_write(1).unwrap(), budget()),
        Err(BusError::UncertainWrite(_))
    ));
    assert_eq!(
        bus.shadow(a, 0),
        Some(Shadow {
            requested: Some(0x101),
            accepted: None,
            observed: None
        })
    );
    assert_eq!(
        bus.shadow(b, 0),
        Some(Shadow {
            requested: Some(0),
            accepted: None,
            observed: None
        })
    );
    assert_eq!(
        bus.shadow(a, 0x22),
        Some(Shadow {
            requested: Some(1),
            accepted: None,
            observed: None
        })
    );
    bus.recover(budget()).unwrap();
    bus.initialize(budget()).unwrap();
    assert_eq!(bus.shadow(a, 0), Some(Shadow::default()));
    assert_eq!(bus.shadow(b, 0), Some(Shadow::default()));
    assert_eq!(bus.shadow(a, 0x22), Some(Shadow::default()));
    assert_eq!(bus.shadow(a, 3).unwrap().accepted, stamp(512, 2, 0));
    bus.read::<Gconf>(a, budget()).unwrap();
    assert_eq!(bus.shadow(a, 0).unwrap().observed, stamp(0x180, 2, 1));
    model.borrow_mut().words[1][1] = 1;
    assert_eq!(
        bus.read::<Gstat>(b, budget()),
        Err(BusError::ResetDetected(b))
    );
    assert_eq!(bus.shadow(a, 0), Some(Shadow::default()));
    assert_eq!(bus.shadow(b, 3).unwrap().accepted, None);
}

#[test]
fn tmc24_echo_modes_and_stage_caps() {
    let a = Address::new(0).unwrap();
    // In transcript mode a read exchange asks for four distinct adapter
    // operations. It does not allocate byte-wise echo or reply stages.
    let transcript = ["arm", "write", "complete", "transcript"];
    for (mode, minimum, calls) in [
        (Echo::Absent, 261, 13),
        (Echo::Present, 261, 18),
        (Echo::Transcript, 61, 4),
    ] {
        for polls in [minimum - 1, minimum, 100_000] {
            let (mut bus, model) = measured_bus_with_echo(mode);
            let result = bus.read::<Gstat>(a, total(polls));
            assert_eq!(result.is_ok(), polls >= minimum);
            if result.is_ok() {
                assert_eq!(model.borrow().polls.len(), calls);
            }
            assert!(model.borrow().polls.len() <= polls as usize);
            println!(
                "{mode:?} GSTAT total={polls} calls={} result={result:?}",
                model.borrow().polls.len()
            );
        }
    }
    for (name, boundary, calls) in [
        ("GCONF", 221, 12),
        ("VACTUAL", 381, 20),
        ("diagnostics", 781, 40),
    ] {
        for polls in [boundary - 1, boundary, 100_000] {
            let (mut bus, model) = measured_bus_with_echo(Echo::Transcript);
            let result = match name {
                "GCONF" => bus.read::<Gconf>(a, total(polls)).map(|_| ()),
                "diagnostics" => bus.diagnostics(a, total(polls)).map(|_| ()),
                _ => bus.write(a, Vactual::from_write(1).unwrap(), total(polls)),
            };
            assert_eq!(result.is_ok(), polls >= boundary);
            assert!(model.borrow().polls.len() <= polls as usize);
            if result.is_ok() {
                assert_eq!(model.borrow().polls, transcript.repeat(calls / 4));
            }
            println!(
                "Transcript {name} total={polls} calls={} result={result:?}",
                model.borrow().polls.len()
            );
        }
    }
    // Two initially reset nodes, ten exchanges each locally and one final
    // reset check per node. Four adapter calls per transcript exchange.
    for polls in [1740, 1741, 1760, 100_000] {
        let (mut bus, model) = uninitialized_bus(Echo::Transcript);
        let result = bus.initialize(total(polls));
        assert_eq!(result.is_ok(), polls >= 1741);
        if result.is_ok() {
            assert_eq!(model.borrow().polls, transcript.repeat(22));
        }
        assert!(model.borrow().polls.len() <= polls as usize);
        println!(
            "Transcript init 2 nodes total={polls} calls={} result={result:?}",
            model.borrow().polls.len()
        );
    }
    for budget in [
        Budget {
            total_polls: 3,
            stage_polls: 1,
            ..budget()
        },
        Budget {
            stage_polls: 0,
            ..budget()
        },
    ] {
        let (mut bus, model) = measured_bus_with_echo(Echo::Transcript);
        assert!(bus.read::<Gstat>(a, budget).is_err());
        assert!(model.borrow().polls.len() <= budget.total_polls as usize);
        if budget.stage_polls == 0 {
            assert!(model.borrow().polls.is_empty());
        }
    }
    let (mut bus, model) = measured_bus_with_echo(Echo::Transcript);
    bus.read::<Gstat>(
        a,
        Budget {
            total_polls: 4,
            stage_polls: 1,
            ..budget()
        },
    )
    .unwrap();
    assert_eq!(model.borrow().polls, transcript);
    let (mut bus, model) = measured_bus_with_echo(Echo::Present);
    assert!(matches!(
        bus.read::<Gstat>(
            a,
            Budget {
                stage_polls: 1,
                ..budget()
            }
        ),
        Err(BusError::Transport(
            rust_tmc2209::transport::Error::PollBudget
        ))
    ));
    assert_eq!(model.borrow().polls, ["arm", "write", "complete", "echo"]);
    let (mut bus, model) = measured_bus_with_echo(Echo::Transcript);
    model.borrow_mut().lose_confirmation = true;
    assert!(matches!(
        bus.write(a, Vactual::from_write(1).unwrap(), budget()),
        Err(BusError::UncertainWrite(_))
    ));
    assert_eq!(model.borrow().polls, transcript.repeat(4));
    assert_eq!(
        model.borrow().frames.iter().filter(|f| f.1 == 0xa2).count(),
        1
    );
    println!("Transcript uncertain calls=16");
}
