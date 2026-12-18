#[path = "../examples/esp32-s3/src/vibration_plan.rs"]
mod vibration_plan;

use vibration_plan::{
    parse_command, prepare, trial, velocity, Command, CommandGate, GatePoll, Window, RESOLUTIONS,
    SAMPLE_COUNT,
};

#[test]
fn sweep_covers_every_pair_twice_and_speed_is_resolution_scaled() {
    let mut counts = [[0; 5]; 2];
    for index in 0..20 {
        let case = trial(index).unwrap();
        let r = RESOLUTIONS
            .iter()
            .position(|&x| x == case.microsteps)
            .unwrap();
        counts[case.node][r] += 1;
        let config = prepare(case.microsteps).unwrap();
        assert_eq!((config.chopconf().raw() >> 24) & 15, 4 - r as u32);
        assert_eq!(config.current().raw(), 0x20c05);
        assert_eq!(config.pwmconf().raw(), 0xc10d0024);
        let speed = velocity(case.microsteps, vibration_plan::RPM_MILLI).unwrap();
        let reverse = velocity(case.microsteps, -vibration_plan::RPM_MILLI).unwrap();
        assert_eq!(speed.code(), -reverse.code());
        let expected = 100.0 * f64::from(case.microsteps) * 16777216.0 / 12000000.0;
        assert!((f64::from(speed.code()) - expected).abs() <= 0.5);
    }
    assert_eq!(counts, [[2; 5]; 2]);
    assert!(trial(20).is_none());
}

#[test]
fn integer_stats_remove_dc_and_detect_clipping() {
    let mut window = Window::new();
    assert_eq!(window.axes[0].rms_milli_lsb(0), None);
    for index in 0..SAMPLE_COUNT {
        let v = if index % 2 == 0 { 900 } else { 1100 };
        assert!(window.push([v, -v, 123, 0, 1000, -1000]));
    }
    assert_eq!(window.axes[0].rms_milli_lsb(window.count), Some(100_000));
    assert_eq!(window.axes[1].rms_milli_lsb(window.count), Some(100_000));
    assert_eq!(window.axes[2].rms_milli_lsb(window.count), Some(0));
    assert!(!window.push([0; 6]));
    let mut rejected = Window::new();
    assert!(!rejected.push([i16::MIN, 0, 0, 0, 0, 0]));
    assert_eq!(rejected.count, 0);
}

#[test]
fn commands_are_challenge_bound_and_limited() {
    let nonce = 0x12ab34cd;
    assert_eq!(
        parse_command(b"BASE 12ab34cd", nonce),
        Some(Command::Baseline)
    );
    assert_eq!(
        parse_command(b"SWEEP 12ab34cd", nonce),
        Some(Command::Sweep)
    );
    assert_eq!(
        parse_command(b"RUN 12ab34cd 1 256 -30", nonce),
        Some(Command::Run {
            node: 1,
            microsteps: 256,
            milli_rpm: -30_000
        })
    );
    for invalid in [
        &b"RUN 12ab34ce 1 256 30"[..],
        b"RUN 12ab34cd 2 256 30",
        b"RUN 12ab34cd 0 8 30",
        b"RUN 12ab34cd 0 16 31",
        b"RUN 12ab34cd 0 16 0",
        b"RUN 12ab34cd 0 16 -9223372036854775808",
        b"RUN 12ab34cd 0 16 5 extra",
        b"START 12ab34cd",
        b"STOP",
    ] {
        assert_eq!(parse_command(invalid, nonce), None);
    }

    let mut gate = CommandGate::new(nonce);
    for _ in 0..65 {
        assert_eq!(gate.push(b'A'), None);
    }
    assert_eq!(gate.push(b'\n'), None);
    for &byte in b"BASE 12ab34cd\r" {
        assert_eq!(gate.push(byte), None);
    }
    assert_eq!(gate.push(b'\n'), Some(Command::Baseline));
    for &byte in b"SWEEP 12ab34cd\n" {
        assert_eq!(gate.push(byte), None);
    }
}

#[test]
fn nonce_requires_eight_ascii_hex_digits() {
    let nonce = 0x02ab34cd;
    assert_eq!(
        parse_command(b"BASE 02ab34cd", nonce),
        Some(Command::Baseline)
    );
    assert_eq!(
        parse_command(b"BASE 02AB34CD", nonce),
        Some(Command::Baseline)
    );
    for invalid in [
        &b"BASE +2ab34cd"[..],
        b"BASE 2ab34cd",
        b"BASE 002ab34cd",
        b"BASE -2ab34cd",
        b"BASE 02ab34cg",
    ] {
        assert_eq!(parse_command(invalid, nonce), None);
    }
}

#[test]
fn queued_trailing_input_cancels_without_reusing_challenge() {
    let challenge = 0x12ab34cd;
    for input in [
        &b"RUN 12ab34cd 0 16 30\n\n"[..],
        b"RUN 12ab34cd 0 16 30\r\nSTOP\n",
        b"RUN 12ab34cd 0 16 30\nBASE 12ab34cd\n",
    ] {
        let mut gate = CommandGate::new(challenge);
        let mut bytes = input.iter().copied();
        assert_eq!(
            gate.poll(|| Ok::<_, ()>(bytes.next())),
            Ok(GatePoll::TrailingInput)
        );

        let mut replay = b"BASE 12ab34cd\n".iter().copied();
        assert_eq!(
            gate.poll(|| Ok::<_, ()>(replay.next())),
            Ok(GatePoll::Pending)
        );
    }

    // The next command window requires a new challenge; CRLF is valid.
    let mut gate = CommandGate::new(0x12345678);
    let mut stale = b"BASE 12ab34cd\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(stale.next())),
        Ok(GatePoll::Pending)
    );
    let mut fresh = b"BASE 12345678\r\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(fresh.next())),
        Ok(GatePoll::Ready(Command::Baseline))
    );
}

#[test]
fn command_poll_is_bounded_and_propagates_rx_faults() {
    let mut gate = CommandGate::new(0x12ab34cd);
    let mut reads = 0;
    assert_eq!(
        gate.poll(|| {
            reads += 1;
            Ok::<_, ()>(Some(b'A'))
        }),
        Ok(GatePoll::Pending)
    );
    assert_eq!(reads, 32);

    // In particular, a real RX fault on the final queue check never arms.
    let mut gate = CommandGate::new(0x12ab34cd);
    let mut bytes = b"BASE 12ab34cd\n".iter().copied();
    assert_eq!(gate.poll(|| bytes.next().map(Some).ok_or("RX")), Err("RX"));
}
