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
    registers::{Chopconf, Gconf, Pwmconf, Vactual},
    transport::{Echo, Progress, Tick, Timing, Transport, Uart},
};

struct Model {
    words: [[u32; 128]; 2],
    counters: [u8; 2],
    frames: Vec<(u8, u8, u32)>,
    lose_confirmation: bool,
    suppress_reply: bool,
}

impl Default for Model {
    fn default() -> Self {
        let mut words = [[0; 128]; 2];
        for node in &mut words {
            node[1] = 1;
            node[6] = 0x21000001;
            node[0x41] = 200;
        }
        Self {
            words,
            counters: [254; 2],
            frames: Vec::new(),
            lose_confirmation: false,
            suppress_reply: false,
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
        self.armed = true;
        self.offset = 8;
        Ok(())
    }

    fn try_write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
        assert!(self.armed);
        self.armed = false;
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
        if self.offset == 8 {
            self.now += 1;
            return Ok(0);
        }
        bytes[0] = self.reply[self.offset];
        self.offset += 1;
        Ok(1)
    }

    fn try_tx_complete(&mut self) -> Result<Progress<Tick>, Self::Error> {
        Ok(Progress::Complete(self.end))
    }

    fn try_cancel(&mut self) -> Result<Progress<Tick>, Self::Error> {
        Ok(Progress::Complete(self.end))
    }

    fn try_finish_rx(
        &mut self,
        through: Tick,
    ) -> Result<rust_tmc2209::transport::TailEvent, Self::Error> {
        use rust_tmc2209::transport::TailEvent;
        if self.offset < self.reply.len() {
            return Ok(TailEvent::Byte(self.reply[self.offset]));
        }
        self.now = self.now.max(through);
        Ok(TailEvent::Empty)
    }

    fn try_drain(&mut self, through: Tick) -> Result<Progress<()>, Self::Error> {
        self.now = self.now.max(through);
        self.offset = 8;
        Ok(Progress::Complete(()))
    }

    fn try_idle(&mut self, from: Tick, through: Tick) -> Result<Progress<()>, Self::Error> {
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
            };
            let result = Bus::new(Transport::new(adapter), &[address], timing, requested);
            if actual == requested {
                assert!(result.is_ok());
            } else {
                assert!(matches!(result, Err(BusError::AdapterConfiguration)));
            }
        }
        for mismatch in [
            Timing {
                bit: 6,
                ..timing
            },
            Timing {
                gaps: 8,
                ..timing
            },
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
            };
            assert!(matches!(
                Bus::new(Transport::new(adapter), &[address], mismatch, actual),
                Err(BusError::AdapterConfiguration)
            ));
        }
    }
    assert!(model.borrow().frames.is_empty());
}
