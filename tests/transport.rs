use rust_tmc2209::transport::{
    Echo, EchoEvent, Error, Limit, Progress, Tick, Timing, TranscriptEvent, Transport, Uart,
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
    transcript_count: Option<usize>,
    clock: std::collections::VecDeque<Tick>,
    tail: Option<rust_tmc2209::transport::TailEvent>,
    tail_events: std::collections::VecDeque<rust_tmc2209::transport::TailEvent>,
}

impl Uart for Fake {
    type Error = &'static str;

    fn now(&mut self) -> Tick {
        self.clock.pop_front().unwrap_or(self.time)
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

    fn try_transcript(
        &mut self,
        _from: Tick,
        _idle_through: Tick,
        _delivery_through: Tick,
        bytes: &mut [u8],
    ) -> Result<TranscriptEvent, Self::Error> {
        self.time += self.step;
        if self.fault {
            return Err("framing");
        }
        if self.zero {
            return Ok(TranscriptEvent::Pending);
        }
        let Some(count) = self.transcript_count else {
            return Ok(TranscriptEvent::Unavailable);
        };
        bytes[..self.reads.len()].copy_from_slice(&self.reads);
        Ok(TranscriptEvent::Complete(count))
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

    fn try_finish_rx(
        &mut self,
        _through: Tick,
    ) -> Result<rust_tmc2209::transport::TailEvent, Self::Error> {
        self.time += self.step;
        if self.fault {
            return Err("framing");
        }
        Ok(self
            .tail_events
            .pop_front()
            .or(self.tail)
            .unwrap_or(rust_tmc2209::transport::TailEvent::Unavailable))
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

#[test]
fn transcript_exact_length_prefix_and_completion_boundary() {
    let request = [5, 0, 6, 9];
    let mut raw = request.to_vec();
    raw.extend_from_slice(&[5, 255, 6, 1, 2, 3, 4, 8]);
    for count in 0..=14 {
        let mut transport = Transport::new(Fake {
            reads: raw.clone(),
            transcript_count: Some(count),
            step: 30,
            ..Fake::default()
        });
        let mut reply = [0xaa; 8];
        let result = transport.transcript(&request, &mut reply, 10, 20, 30, limit());
        if count == 12 {
            assert_eq!(result, Ok(()));
            assert_eq!(reply, raw[4..]);
        } else {
            assert_eq!(
                result,
                Err(if count > 13 {
                    Error::InvalidCount
                } else {
                    Error::TranscriptLength {
                        expected: 12,
                        received: count,
                    }
                })
            );
            assert_eq!(reply, [0xaa; 8]);
        }
    }
    raw[0] ^= 1;
    let mut transport = Transport::new(Fake {
        reads: raw,
        transcript_count: Some(12),
        step: 30,
        ..Fake::default()
    });
    let mut reply = [0xaa; 8];
    assert_eq!(
        transport.transcript(&request, &mut reply, 10, 20, 30, limit()),
        Err(Error::EchoMismatch {
            expected: 5,
            received: 4
        })
    );
    assert_eq!(reply, [0xaa; 8]);
}

#[test]
fn transcript_never_accepts_early_unsupported_or_unbounded_completion() {
    let mut t = Transport::new(Fake::default());
    assert_eq!(
        t.transcript(&[5; 8], &mut [], 10, 20, 30, limit()),
        Err(Error::TranscriptUnavailable)
    );
    assert_eq!(
        t.verify_echo(Echo::Transcript, &[5; 8], limit()),
        Err(Error::TranscriptUnavailable)
    );
    assert_eq!(
        t.transcript(&[5; 8], &mut [], 20, 10, 30, limit()),
        Err(Error::InvalidInterval)
    );
    let mut t = Transport::new(Fake {
        transcript_count: Some(8),
        ..Fake::default()
    });
    assert_eq!(
        t.transcript(&[5; 8], &mut [], 10, 20, 30, limit()),
        Err(Error::InvalidTimestamp)
    );
    let mut t = Transport::new(Fake {
        zero: true,
        ..Fake::default()
    });
    assert_eq!(
        t.transcript(&[5; 8], &mut [], 10, 20, 30, limit()),
        Err(Error::PollBudget)
    );
    let mut t = Transport::new(Fake {
        zero: true,
        step: 100,
        ..Fake::default()
    });
    assert_eq!(
        t.transcript(&[5; 8], &mut [], 10, 20, 30, limit()),
        Err(Error::Deadline)
    );
    let mut t = Transport::new(Fake {
        fault: true,
        ..Fake::default()
    });
    assert_eq!(
        t.transcript(&[5; 8], &mut [], 10, 20, 30, limit()),
        Err(Error::Adapter("framing"))
    );
}

#[test]
fn tmc21_clock_between_primitives() {
    let mut transport = Transport::new(Fake {
        clock: [10, 10, 10, 9, 9, 9].into(),
        ..Fake::default()
    });
    transport.arm_rx(limit()).unwrap();
    assert_eq!(transport.arm_rx(limit()), Err(Error::ClockRegression));
}

#[test]
fn tmc21_clock_within_primitive_and_latched() {
    let mut transport = Transport::new(Fake {
        clock: [10, 10, 9, 20, 20, 20].into(),
        ..Fake::default()
    });
    assert_eq!(transport.arm_rx(limit()), Err(Error::ClockRegression));
    assert_eq!(transport.now(), Err(Error::ClockRegression));
    assert_eq!(transport.cancel(limit()), Err(Error::ClockRegression));
}

#[test]
fn tmc21_clock_equal_max_and_wrap() {
    let mut transport = Transport::new(Fake {
        time: Tick::MAX - 1,
        ..Fake::default()
    });
    let edge = Limit {
        deadline: Tick::MAX,
        polls: 1,
    };
    assert_eq!(transport.arm_rx(edge), Ok(()));
    assert_eq!(transport.now(), Ok(Tick::MAX - 1));
    let mut transport = Transport::new(Fake {
        clock: [Tick::MAX - 1, Tick::MAX, 0].into(),
        ..Fake::default()
    });
    assert_eq!(transport.arm_rx(edge), Err(Error::Deadline));
    assert_eq!(transport.now(), Err(Error::ClockRegression));
}

#[test]
fn tmc21_nominal_boundary_oracles() {
    use rust_tmc2209::transport::TailEvent;
    for (event, step, expected) in [
        (TailEvent::Empty, 20, Ok(())),
        (TailEvent::Empty, 0, Err(Error::InvalidTimestamp)),
        (TailEvent::Byte(0xaa), 0, Err(Error::UnexpectedRx(0xaa))),
        (TailEvent::Unavailable, 0, Err(Error::RxBoundaryUnavailable)),
        (TailEvent::Pending, 0, Err(Error::PollBudget)),
        (TailEvent::Pending, 100, Err(Error::Deadline)),
    ] {
        let mut transport = Transport::new(Fake {
            tail: Some(event),
            step,
            ..Fake::default()
        });
        assert_eq!(transport.finish_rx(20, limit()), expected);
    }
}

#[test]
fn tmc21_delayed_tail_at_delivery_boundary() {
    use rust_tmc2209::transport::TailEvent;
    for (last, expected) in [
        (TailEvent::Empty, Ok(())),
        (TailEvent::Byte(0x55), Err(Error::UnexpectedRx(0x55))),
    ] {
        let mut transport = Transport::new(Fake {
            tail_events: [TailEvent::Pending, TailEvent::Pending, last].into(),
            step: 10,
            ..Fake::default()
        });
        assert_eq!(transport.finish_rx(30, limit()), expected);
        assert_eq!(transport.now(), Ok(30));
    }
}
