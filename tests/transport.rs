use rust_tmc2209::transport::{
    Echo, EchoEvent, Error, Limit, Progress, Tick, Timing, Transport, Uart,
};

#[derive(Default)]
struct Fake {
    time: Tick,
    step: Tick,
    writes: Vec<u8>,
    reads: Vec<u8>,
    offset: usize,
    echo: Vec<EchoEvent>,
    echo_offset: usize,
    zero: bool,
    bad_count: bool,
    fault: bool,
    complete: bool,
    end: Tick,
    armed: bool,
}

impl Uart for Fake {
    type Error = &'static str;

    fn now(&mut self) -> Tick {
        self.time
    }

    fn arm_rx(&mut self) -> Result<(), Self::Error> {
        self.armed = true;
        Ok(())
    }

    fn try_write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
        self.time += self.step;
        if self.fault {
            return Err("io");
        }
        if self.bad_count {
            return Ok(bytes.len() + 1);
        }
        if self.zero {
            return Ok(0);
        }
        self.writes.push(bytes[0]);
        Ok(1)
    }

    fn try_read(&mut self, bytes: &mut [u8]) -> Result<usize, Self::Error> {
        self.time += self.step;
        if self.fault {
            return Err("framing");
        }
        if self.bad_count {
            return Ok(bytes.len() + 1);
        }
        if self.zero || self.offset == self.reads.len() {
            return Ok(0);
        }
        bytes[0] = self.reads[self.offset];
        self.offset += 1;
        Ok(1)
    }

    fn try_echo(&mut self) -> Result<EchoEvent, Self::Error> {
        self.time += self.step;
        if self.fault {
            return Err("framing");
        }
        if self.zero {
            return Ok(EchoEvent::Pending);
        }
        let event = self
            .echo
            .get(self.echo_offset)
            .copied()
            .unwrap_or(EchoEvent::Unavailable);
        self.echo_offset += 1;
        Ok(event)
    }

    fn try_tx_complete(&mut self) -> Result<Progress<Tick>, Self::Error> {
        self.time += self.step;
        Ok(if self.complete {
            Progress::Complete(self.end)
        } else {
            Progress::Pending
        })
    }

    fn try_cancel(&mut self) -> Result<Progress<Tick>, Self::Error> {
        self.try_tx_complete()
    }

    fn try_drain(&mut self, through: Tick) -> Result<Progress<()>, Self::Error> {
        self.time += self.step;
        Ok(if self.complete && self.time >= through {
            Progress::Complete(())
        } else {
            Progress::Pending
        })
    }

    fn try_idle(&mut self, _from: Tick, through: Tick) -> Result<Progress<()>, Self::Error> {
        self.try_drain(through)
    }
}

fn limit() -> Limit {
    Limit {
        deadline: 100,
        polls: 10,
    }
}

#[test]
fn timing_checked() {
    let timing = Timing {
        bit: 2,
        gaps: 7,
        margin: 3,
        delivery: 5,
    };
    assert_eq!(timing.wire_window(), Some(418));
    assert_eq!(timing.recovery_window(), Some(575));
    assert_eq!(Timing { bit: 0, ..timing }.wire_window(), None);
    assert_eq!(
        Timing {
            bit: u64::MAX,
            ..timing
        }
        .recovery_window(),
        None
    );
}

#[test]
fn short_io_and_echo() {
    let mut transport = Transport::new(Fake {
        reads: vec![9, 8],
        echo: vec![
            EchoEvent::Byte(5),
            EchoEvent::Byte(1),
            EchoEvent::Byte(2),
            EchoEvent::End,
        ],
        step: 1,
        ..Fake::default()
    });
    transport.arm_rx(limit()).unwrap();
    transport.write_all(&[5, 1, 2], limit()).unwrap();
    transport
        .verify_echo(Echo::Present, &[5, 1, 2], limit())
        .unwrap();
    transport.verify_echo(Echo::Absent, &[99], limit()).unwrap();
    let mut reply = [0; 2];
    transport.read_exact(&mut reply, limit()).unwrap();
    assert_eq!(reply, [9, 8]);
    let fake = transport.into_inner();
    assert!(fake.armed);
    assert_eq!(fake.writes, [5, 1, 2]);
}

#[test]
fn bounded_zero_progress() {
    let mut transport = Transport::new(Fake {
        zero: true,
        ..Fake::default()
    });
    assert_eq!(transport.write_all(&[1], limit()), Err(Error::PollBudget));
    assert_eq!(
        transport.read_exact(&mut [0], limit()),
        Err(Error::PollBudget)
    );
    assert_eq!(transport.tx_complete(limit()), Err(Error::PollBudget));
    assert_eq!(transport.cancel(limit()), Err(Error::PollBudget));
    assert_eq!(transport.drain(0, limit()), Err(Error::PollBudget));
    assert_eq!(transport.idle(0, 0, limit()), Err(Error::PollBudget));
}

#[test]
fn deadline_after_operation() {
    let mut transport = Transport::new(Fake {
        step: 100,
        ..Fake::default()
    });
    assert_eq!(transport.write_all(&[1], limit()), Err(Error::Deadline));
    assert_eq!(transport.into_inner().writes, [1]);
}

#[test]
fn adapter_errors_and_counts() {
    let mut transport = Transport::new(Fake {
        fault: true,
        ..Fake::default()
    });
    assert_eq!(
        transport.write_all(&[1], limit()),
        Err(Error::Adapter("io"))
    );
    assert_eq!(
        transport.read_exact(&mut [0], limit()),
        Err(Error::Adapter("framing"))
    );
    let mut transport = Transport::new(Fake {
        bad_count: true,
        ..Fake::default()
    });
    assert_eq!(transport.write_all(&[1], limit()), Err(Error::InvalidCount));
    assert_eq!(
        transport.read_exact(&mut [0], limit()),
        Err(Error::InvalidCount)
    );
}

#[test]
fn echo_mismatch() {
    let mut transport = Transport::new(Fake {
        reads: vec![9],
        echo: vec![EchoEvent::Byte(6)],
        ..Fake::default()
    });
    assert_eq!(
        transport.verify_echo(Echo::Present, &[5], limit()),
        Err(Error::EchoMismatch {
            expected: 5,
            received: 6,
        })
    );
    assert_eq!(transport.into_inner().offset, 0);
}

#[test]
fn physical_completion_and_drain() {
    let mut transport = Transport::new(Fake {
        time: 10,
        step: 1,
        complete: true,
        end: 9,
        ..Fake::default()
    });
    assert_eq!(transport.tx_complete(limit()), Ok(9));
    assert_eq!(transport.cancel(limit()), Ok(9));
    assert_eq!(transport.drain(15, limit()), Ok(()));
    assert_eq!(transport.idle(15, 17, limit()), Ok(()));
    assert_eq!(transport.idle(18, 17, limit()), Err(Error::InvalidInterval));
    let mut transport = Transport::new(Fake {
        complete: true,
        end: 1,
        ..Fake::default()
    });
    assert_eq!(transport.tx_complete(limit()), Err(Error::InvalidTimestamp));
}

#[test]
fn truncated_echo_cannot_consume_reply() {
    let reply = [5, 255, 0x41, 0, 0, 0, 0, 0xd7];
    let mut transport = Transport::new(Fake {
        reads: reply.to_vec(),
        echo: vec![
            EchoEvent::Byte(0xb5),
            EchoEvent::Byte(2),
            EchoEvent::Byte(0x41),
            EchoEvent::End,
        ],
        ..Fake::default()
    });
    assert_eq!(
        transport.verify_echo(Echo::Present, &[0xb5, 2, 0x41, 5], limit()),
        Err(Error::EchoTruncated)
    );
    let fake = transport.into_inner();
    assert_eq!(fake.offset, 0);
    assert_eq!(fake.reads, reply);
}

#[test]
fn echo_requires_proven_end() {
    for (event, expected) in [
        (EchoEvent::Unavailable, Err(Error::EchoBoundaryUnavailable)),
        (EchoEvent::Byte(5), Err(Error::EchoExtra(5))),
        (EchoEvent::End, Ok(())),
    ] {
        let mut transport = Transport::new(Fake {
            echo: vec![EchoEvent::Byte(5), event],
            ..Fake::default()
        });
        assert_eq!(
            transport.verify_echo(Echo::Present, &[5], limit()),
            expected
        );
    }
    let mut transport = Transport::new(Fake {
        zero: true,
        ..Fake::default()
    });
    assert_eq!(
        transport.verify_echo(Echo::Present, &[5], limit()),
        Err(Error::PollBudget)
    );
}
