//! Public API lifecycle test with a simulated four-node UART.
//! The simulator is not an embedded adapter or a physical timing proof.
use std::{cell::RefCell, rc::Rc};

use rust_tmc2209::{
    address::Address,
    bus::{Budget, Bus, BusError},
    registers::{Gconf, Vactual},
    transport::{Echo, EchoEvent, Progress, Tick, Timing, TranscriptEvent, Transport, Uart},
};

struct Model {
    words: [[u32; 128]; 4],
    counters: [u8; 4],
    frames: Vec<(u8, u8, u32)>,
    lose_confirmation: bool,
    suppress_reply: bool,
    polls: Vec<&'static str>,
}

impl Default for Model {
    fn default() -> Self {
        let mut words = [[0; 128]; 4];
        for (address, node) in words.iter_mut().enumerate() {
            node[1] = 1;
            node[6] = 0x21000001 | ((address as u32) << 2);
            node[0x41] = 200;
        }
        Self {
            words,
            counters: [254; 4],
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

#[test]
fn independent_four_node_epoch_isolation() {
    use rust_tmc2209::driver::{Sample, Shadow};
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
    let addresses = [0, 1, 2, 3].map(|n| Address::new(n).unwrap());
    let mut bus = Bus::new(
        Transport::new(adapter),
        &addresses,
        Timing {
            bit: 1,
            gaps: 7,
            margin: 3,
            delivery: 5,
        },
        Echo::Transcript,
    )
    .unwrap();
    bus.initialize(budget()).unwrap();
    let values = [0x100, 0x101, 0x108, 0x109];
    for (i, a) in addresses.iter().copied().enumerate() {
        bus.write(a, Gconf::from_write(values[i]).unwrap(), budget())
            .unwrap();
    }
    for (i, a) in addresses.iter().copied().enumerate().rev() {
        model.borrow_mut().words[i][0] = 0x80 + i as u32;
        bus.read::<Gconf>(a, budget()).unwrap();
    }
    for (i, a) in addresses.iter().copied().enumerate() {
        assert_eq!(
            bus.shadow(a, 0),
            Some(Shadow {
                requested: Some(values[i]),
                accepted: Some(Sample {
                    value: values[i],
                    epoch: 1,
                    sequence: i as u64 + 1
                }),
                observed: Some(Sample {
                    value: 0x80 + i as u32,
                    epoch: 1,
                    sequence: 8 - i as u64
                })
            })
        );
    }
    model.borrow_mut().lose_confirmation = true;
    assert!(matches!(
        bus.write(addresses[3], Vactual::from_write(1).unwrap(), budget()),
        Err(BusError::UncertainWrite(_))
    ));
    for (i, a) in addresses.iter().copied().enumerate() {
        assert_eq!(
            bus.shadow(a, 0),
            Some(Shadow {
                requested: Some(values[i]),
                accepted: None,
                observed: None
            })
        );
    }
    bus.recover(budget()).unwrap();
    bus.initialize(budget()).unwrap();
    for a in addresses {
        assert_eq!(bus.shadow(a, 0), Some(Shadow::default()));
    }
    bus.read::<Gconf>(addresses[2], budget()).unwrap();
    assert_eq!(
        bus.shadow(addresses[2], 0).unwrap().observed,
        Some(Sample {
            value: 0x82,
            epoch: 2,
            sequence: 1
        })
    );
    for i in [0, 1, 3] {
        assert_eq!(bus.shadow(addresses[i], 0), Some(Shadow::default()));
    }
    println!("4 addresses isolated; epoch, acceptance/observation, uncertainty and reinitialization verified");
}
