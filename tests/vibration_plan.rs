#[path = "../examples/esp32-s3/src/session_trace.rs"]
mod session_trace;
#[path = "../examples/esp32-s3/src/vibration_plan.rs"]
mod vibration_plan;

use vibration_plan::{
    compare_sample_count, compare_trial, parse_command, prepare, prepare_point, trial, velocity,
    Command, CommandGate, CompareOrder, GatePoll, OperatingPoint, Regulation, RunCurrent, Window,
    COMPARE_COUNT, DEFAULT_POINT, MAX_SAMPLE_COUNT, RESOLUTIONS, SAMPLE_COUNT,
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

#[test]
fn tmc16_factorial_has_every_combination_and_reverse_order() {
    let mut seen = [[[0; 2]; 3]; 4];
    for index in 0..COMPARE_COUNT {
        let forward = compare_trial(index, CompareOrder::Forward).unwrap();
        let reverse = compare_trial(COMPARE_COUNT - 1 - index, CompareOrder::Reverse).unwrap();
        assert_eq!(forward, reverse);
        let speed = match forward.milli_rpm {
            5_000 => 0,
            10_000 => 1,
            20_000 => 2,
            30_000 => 3,
            _ => panic!("unexpected speed"),
        };
        let current = match forward.point.current {
            RunCurrent::Ma200 => 0,
            RunCurrent::Ma300 => 1,
            RunCurrent::Ma400 => 2,
        };
        let mode = match forward.point.regulation {
            Regulation::Stealth => 0,
            Regulation::Spread => 1,
        };
        seen[speed][current][mode] += 1;
    }
    assert_eq!(seen, [[[1; 2]; 3]; 4]);
    assert!(compare_trial(COMPARE_COUNT, CompareOrder::Forward).is_none());
    assert!(compare_trial(COMPARE_COUNT, CompareOrder::Reverse).is_none());
}

#[test]
fn tmc16_profiles_quantize_current_and_select_chopper_only() {
    let currents = [
        (RunCurrent::Ma200, 5, 2, 183_576, 91_788),
        (RunCurrent::Ma300, 8, 3, 275_364, 122_384),
        (RunCurrent::Ma400, 12, 5, 397_748, 183_576),
    ];
    for (current, irun, ihold, run_upper, hold_upper) in currents {
        for (regulation, gconf) in [(Regulation::Stealth, 0xe0), (Regulation::Spread, 0xe4)] {
            let profile = prepare_point(
                16,
                OperatingPoint {
                    regulation,
                    current,
                },
            )
            .unwrap();
            assert_eq!(profile.gconf().raw(), gconf);
            assert_eq!(profile.chopconf().raw(), 0x14030053);
            assert_eq!(profile.pwmconf().raw(), 0xc10d0024);
            assert_eq!(profile.run().code, irun);
            assert_eq!(profile.hold().code, ihold);
            assert_eq!(profile.run().estimate.rms_upper_microamps.ceil(), run_upper);
            assert_eq!(
                profile.hold().estimate.rms_upper_microamps.ceil(),
                hold_upper
            );
        }
    }
    for resolution in RESOLUTIONS {
        assert_eq!(
            prepare(resolution),
            prepare_point(resolution, DEFAULT_POINT)
        );
    }
}

#[test]
fn tmc16_longer_capture_has_bounded_sample_count_and_same_rms() {
    for (rpm, count) in [
        (5_000, 5992),
        (10_000, 2997),
        (20_000, 1499),
        (30_000, 1024),
    ] {
        assert_eq!(compare_sample_count(rpm), Some(count));
        assert_eq!(compare_sample_count(-rpm), Some(count));
        assert!((SAMPLE_COUNT..=MAX_SAMPLE_COUNT).contains(&count));
    }
    for rpm in [0, 4_999, -30_001, i64::MIN] {
        assert!(compare_sample_count(rpm).is_none());
    }
    assert!(Window::with_limit(SAMPLE_COUNT - 1).is_none());
    assert!(Window::with_limit(MAX_SAMPLE_COUNT + 1).is_none());
    let mut window = Window::with_limit(5992).unwrap();
    for index in 0..5992 {
        let value = if index % 2 == 0 { 900 } else { 1100 };
        assert!(window.push([value; 6]));
    }
    assert_eq!(window.axes[0].rms_milli_lsb(window.count), Some(100_000));
    assert!(!window.push([0; 6]));
}

#[test]
fn tmc16_commands_are_bounded_and_legacy_commands_unchanged() {
    let nonce = 0x12ab34cd;
    assert_eq!(
        parse_command(b"RUN 12ab34cd 1 16 -10 spread 300", nonce),
        Some(Command::RunPoint {
            node: 1,
            microsteps: 16,
            milli_rpm: -10_000,
            point: OperatingPoint {
                regulation: Regulation::Spread,
                current: RunCurrent::Ma300,
            },
        })
    );
    assert_eq!(
        parse_command(b"COMPARE 12ab34cd 0 fwd", nonce),
        Some(Command::Compare {
            node: 0,
            order: CompareOrder::Forward,
        })
    );
    assert_eq!(
        parse_command(b"COMPARE 12ab34cd 1 rev", nonce),
        Some(Command::Compare {
            node: 1,
            order: CompareOrder::Reverse,
        })
    );
    assert_eq!(
        parse_command(b"RUN 12ab34cd 1 16 30", nonce),
        Some(Command::Run {
            node: 1,
            microsteps: 16,
            milli_rpm: 30_000,
        })
    );
    for invalid in [
        &b"RUN 12ab34cd 0 16 30 stealth"[..],
        b"RUN 12ab34cd 0 16 30 spread 401",
        b"RUN 12ab34cd 0 16 30 spread 0",
        b"RUN 12ab34cd 0 16 30 spread 250",
        b"RUN 12ab34cd 0 16 30 unknown 400",
        b"RUN 12ab34cd 0 16 31 spread 400",
        b"RUN 12ab34cd 2 16 30 spread 400",
        b"RUN 12ab34cd 0 16 30 spread 400 surplus",
        b"COMPARE 12ab34cd 2 fwd",
        b"COMPARE 12ab34cd 0",
        b"COMPARE 12ab34cd 0 both",
        b"COMPARE 12ab34ce 0 rev",
    ] {
        assert_eq!(parse_command(invalid, nonce), None);
    }
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"COMPARE 12ab34cd 0 fwd\nSTOP\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::TrailingInput)
    );
}

#[test]
fn tmc17_acoustic_profiles_change_only_one_chopper_field() {
    use vibration_plan::{prepare_acoustic, AcousticProfile, ACOUSTIC_POINT};

    let reference = prepare_point(16, ACOUSTIC_POINT).unwrap();
    assert_eq!(
        prepare_acoustic(AcousticProfile::Reference).unwrap(),
        reference
    );
    assert_eq!(reference.current().raw(), 0x20803);
    let cases = [
        (AcousticProfile::Reference, 0x14030053, 0),
        (AcousticProfile::Toff2, 0x14030052, 0x0f),
        (AcousticProfile::Toff4, 0x14030054, 0x0f),
        (AcousticProfile::Hstrt3, 0x14030033, 0x70),
        (AcousticProfile::Hstrt7, 0x14030073, 0x70),
        (AcousticProfile::Hend2, 0x14030153, 0x780),
    ];
    for (profile, expected, mask) in cases {
        let config = prepare_acoustic(profile).unwrap();
        assert_eq!(config.chopconf().raw(), expected);
        let diff = config.chopconf().raw() ^ reference.chopconf().raw();
        assert_eq!(diff & !mask, 0);
        assert_eq!(diff == 0, mask == 0);
        assert_eq!(config.gconf(), reference.gconf());
        assert_eq!(config.current(), reference.current());
        assert_eq!(config.pwmconf(), reference.pwmconf());
        assert_eq!(config.run(), reference.run());
        assert_eq!(config.hold(), reference.hold());
        assert_eq!(config.motion(), reference.motion());
        assert_eq!(config.powerdown(), reference.powerdown());
        assert_eq!(config.tpwmthrs(), reference.tpwmthrs());
        assert_eq!(config.tcoolthrs(), reference.tcoolthrs());
        assert_eq!(config.sgthrs(), reference.sgthrs());
        assert_eq!(config.coolconf(), reference.coolconf());
        assert_eq!(
            config.powerdown_microseconds(),
            reference.powerdown_microseconds()
        );
        assert_eq!(
            config.hold_delay_microseconds(),
            reference.hold_delay_microseconds()
        );
    }
}

#[test]
fn tmc17_listen_parser_accepts_only_named_profiles_and_two_speeds() {
    use vibration_plan::AcousticProfile;

    let nonce = 0x12ab34cd;
    let profiles = [
        ("ref", AcousticProfile::Reference),
        ("toff2", AcousticProfile::Toff2),
        ("toff4", AcousticProfile::Toff4),
        ("hstrt3", AcousticProfile::Hstrt3),
        ("hstrt7", AcousticProfile::Hstrt7),
        ("hend2", AcousticProfile::Hend2),
    ];
    for node in 0..2 {
        for rpm in [10, 30] {
            for (name, profile) in profiles {
                let command = format!("LISTEN 12ab34cd {node} {rpm} {name}");
                assert_eq!(
                    parse_command(command.as_bytes(), nonce),
                    Some(Command::Listen {
                        node,
                        milli_rpm: rpm * 1000,
                        profile,
                    })
                );
            }
        }
    }
    for invalid in [
        &b"LISTEN 12ab34cd 0 0 ref"[..],
        b"LISTEN 12ab34cd 0 -10 ref",
        b"LISTEN 12ab34cd 0 5 ref",
        b"LISTEN 12ab34cd 0 20 ref",
        b"LISTEN 12ab34cd 0 31 ref",
        b"LISTEN 12ab34cd 2 10 ref",
        b"LISTEN 12ab34cd 0 10 toff0",
        b"LISTEN 12ab34cd 0 10 toff1",
        b"LISTEN 12ab34cd 0 10 hstrt8",
        b"LISTEN 12ab34cd 0 10 hend15",
        b"LISTEN 12ab34cd 0 10 14030053",
        b"LISTEN 12ab34cd 0 10 ref 400",
        b"LISTEN 12ab34cd 0 10 ref toff2",
        b"LISTEN 12ab34cd 0 10",
        b"LISTEN 12ab34ce 0 10 ref",
    ] {
        assert_eq!(parse_command(invalid, nonce), None);
    }
    let mut gate = CommandGate::new(nonce);
    let mut input = b"LISTEN 12ab34cd 0 10 toff2\nX".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(input.next())),
        Ok(GatePoll::TrailingInput)
    );
    let mut gate = CommandGate::new(nonce);
    let mut input = b"LISTEN 12ab34cd 1 30 hend2\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(input.next())),
        Ok(GatePoll::Ready(Command::Listen {
            node: 1,
            milli_rpm: 30_000,
            profile: AcousticProfile::Hend2,
        }))
    );
    let mut replay = b"LISTEN 12ab34cd 1 30 hend2\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(replay.next())),
        Ok(GatePoll::Pending)
    );
}

#[test]
fn tmc17_phase_c_extends_only_left_reference_listen() {
    use vibration_plan::{acoustic_sample_count, AcousticProfile};

    let nonce = 0x12ab34cd;
    for (rpm, code) in [(40, 2983), (50, 3728), (60, 4474)] {
        let milli_rpm = rpm * 1000;
        assert_eq!(
            parse_command(format!("LISTEN 12ab34cd 0 {rpm} ref").as_bytes(), nonce),
            Some(Command::Listen {
                node: 0,
                milli_rpm,
                profile: AcousticProfile::Reference,
            })
        );
        assert_eq!(
            acoustic_sample_count(milli_rpm, AcousticProfile::Reference),
            Some(SAMPLE_COUNT)
        );
        assert_eq!(velocity(16, milli_rpm).unwrap().code(), code);
        assert!(compare_sample_count(milli_rpm).is_none());
        for command in [
            format!("LISTEN 12ab34cd 1 {rpm} ref"),
            format!("LISTEN 12ab34cd 0 {rpm} toff2"),
            format!("RUN 12ab34cd 0 16 {rpm} spread 300"),
            format!("RUN 12ab34cd 0 16 {rpm}"),
        ] {
            assert_eq!(parse_command(command.as_bytes(), nonce), None);
        }
        for profile in [
            AcousticProfile::Toff2,
            AcousticProfile::Toff4,
            AcousticProfile::Hstrt3,
            AcousticProfile::Hstrt7,
            AcousticProfile::Hend2,
        ] {
            assert!(acoustic_sample_count(milli_rpm, profile).is_none());
        }
    }
    for rpm in [0, -40, 31, 39, 41, 49, 51, 59, 61, 100] {
        assert_eq!(
            parse_command(format!("LISTEN 12ab34cd 0 {rpm} ref").as_bytes(), nonce),
            None
        );
        assert!(acoustic_sample_count(rpm * 1000, AcousticProfile::Reference).is_none());
    }
    assert_eq!(
        acoustic_sample_count(10_000, AcousticProfile::Reference),
        Some(2997)
    );
    assert_eq!(
        acoustic_sample_count(30_000, AcousticProfile::Reference),
        Some(1024)
    );
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"LISTEN 12ab34cd 0 60 ref\nX".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::TrailingInput)
    );
}

#[test]
fn tmc18_session_commands_are_strict_and_one_shot() {
    use vibration_plan::SessionMode;

    let nonce = 0x12ab34cd;
    for (node, mode, token) in [
        (0, SessionMode::Hold, "hold"),
        (1, SessionMode::Release, "release"),
    ] {
        assert_eq!(
            parse_command(format!("SESSION 12ab34cd {node} {token}").as_bytes(), nonce),
            Some(Command::Session { node, mode })
        );
    }
    for line in [
        b"SESSION 12ab34ce 0 hold".as_slice(),
        b"SESSION 12ab34cd 2 hold",
        b"SESSION 12ab34cd +0 hold",
        b"SESSION 12ab34cd 0 HOLD",
        b"SESSION 12ab34cd 0",
        b"SESSION 12ab34cd 0 release 803",
    ] {
        assert_eq!(parse_command(line, nonce), None);
    }
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"SESSION 12ab34cd 0 hold\nX".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::TrailingInput)
    );
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"SESSION 12ab34cd 0 hold\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::Ready(Command::Session {
            node: 0,
            mode: SessionMode::Hold
        }))
    );
    let mut replay = b"SESSION 12ab34cd 0 hold\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(replay.next())),
        Ok(GatePoll::Pending)
    );
}

#[test]
fn tmc18_session_profile_and_ramp_are_fixed() {
    use vibration_plan::{
        prepare_session, session_period_us, SESSION_HIGH_US, SESSION_PULSES,
        SESSION_RELEASE_SAMPLE, SESSION_SWITCH_SAMPLE,
    };

    let profile = prepare_session().unwrap();
    assert_eq!(profile.gconf().raw(), 0x1c0);
    assert_eq!(profile.chopconf().raw(), 0x14030053);
    assert_eq!(profile.pwmconf().raw(), 0xc10d0024);
    assert_eq!(profile.run().code, 8);
    assert_eq!(profile.hold().code, 3);
    assert_eq!(SESSION_PULSES, 803);
    assert_eq!(SESSION_RELEASE_SAMPLE, SAMPLE_COUNT / 4);
    assert_eq!(SESSION_SWITCH_SAMPLE, 3 * SAMPLE_COUNT / 4);
    assert_eq!(
        SESSION_SWITCH_SAMPLE - SESSION_RELEASE_SAMPLE,
        SAMPLE_COUNT / 2
    );
    assert_eq!(session_period_us(0), 3750);
    assert_eq!(session_period_us(128), 1875);
    assert_eq!(session_period_us(SESSION_PULSES), 3750);
    for index in 0..SESSION_PULSES {
        let period = session_period_us(index);
        assert!((1875..=3750).contains(&period));
        assert!(period > SESSION_HIGH_US);
        assert_eq!(period, session_period_us(SESSION_PULSES - 1 - index));
        if index < 128 {
            assert!(period >= session_period_us(index + 1));
        }
    }
}

#[test]
fn tmc18_trace_preserves_all_frames_and_event_brackets() {
    use session_trace::{crc32_update, TraceBuffer, TraceEvent, BLOCK_FRAMES, FRAME_BYTES};
    use vibration_plan::{SESSION_RELEASE_SAMPLE, SESSION_SWITCH_SAMPLE};

    let buffer = TraceBuffer::new();
    let origin = 9_000_000_000;
    let mut trace = buffer.begin(origin).unwrap();
    assert!(buffer.begin(origin).is_none());
    assert_eq!(trace.origin_us(), origin);
    assert_eq!(trace.count(), 0);
    assert!(trace.frame(0).is_none());
    let mut expected = Vec::new();
    for index in 0..SAMPLE_COUNT {
        let stamp = origin + u64::from(index) * 2_404 + 10;
        if index == SESSION_RELEASE_SAMPLE || index == SESSION_SWITCH_SAMPLE {
            assert!(trace.record_event(TraceEvent {
                index,
                before_us: stamp - 100,
                after_us: stamp - 90,
                enn_before: index == SESSION_SWITCH_SAMPLE,
                enn_after: index == SESSION_RELEASE_SAMPLE,
            }));
        }
        let values = [i16::MIN, -1, 0, 1, index as i16, i16::MAX];
        assert!(trace.push(stamp, values));
        expected.extend_from_slice(&(stamp as u32).wrapping_sub(origin as u32).to_le_bytes());
        for value in values {
            expected.extend_from_slice(&value.to_le_bytes());
        }
    }
    assert!(trace.complete());
    assert_eq!(trace.count(), SAMPLE_COUNT);
    assert!(trace.frame(SAMPLE_COUNT).is_none());
    assert!(!trace.push(origin + 9_000_000, [0; 6]));
    let events = trace.events();
    assert_eq!(events[0].unwrap().index, SESSION_RELEASE_SAMPLE);
    assert_eq!(events[1].unwrap().index, SESSION_SWITCH_SAMPLE);
    let mut data = Vec::new();
    for index in 0..SAMPLE_COUNT {
        data.extend_from_slice(&trace.frame(index).unwrap());
    }
    assert_eq!(data, expected);
    assert_eq!(data.len(), SAMPLE_COUNT as usize * FRAME_BYTES);
    let streamed = data
        .chunks(BLOCK_FRAMES as usize * FRAME_BYTES)
        .fold(!0, crc32_update);
    assert_eq!(streamed, crc32_update(!0, &expected));
    assert_eq!(!crc32_update(!0, b"123456789"), 0xcbf4_3926);
    drop(trace);
    // Previous session bytes cannot be read from a new incomplete lease.
    let mut next = buffer.begin(0).unwrap();
    assert!(!next.complete());
    assert!(next.frame(0).is_none());
    assert!(next.push(1, [0; 6]));
    assert_eq!(
        next.frame(0).unwrap(),
        [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
}

#[test]
fn tmc18_trace_rejects_bad_time_and_missing_or_duplicate_markers() {
    use session_trace::{TraceBuffer, TraceEvent};
    use vibration_plan::SESSION_RELEASE_SAMPLE;

    let buffer = TraceBuffer::new();
    let mut trace = buffer.begin(100).unwrap();
    assert!(!trace.push(99, [0; 6]));
    assert!(!trace.push(100 + u64::from(u32::MAX) + 1, [0; 6]));
    assert!(trace.push(100, [0; 6]));
    assert!(!trace.push(100, [0; 6]));
    for index in 1..SESSION_RELEASE_SAMPLE {
        assert!(trace.push(100 + u64::from(index) * 2_400, [0; 6]));
    }
    let stamp = 100 + u64::from(SESSION_RELEASE_SAMPLE) * 2_400;
    assert!(!trace.push(stamp, [0; 6]));
    let mut event = TraceEvent {
        index: SESSION_RELEASE_SAMPLE,
        before_us: stamp - 100,
        after_us: stamp - 110,
        enn_before: false,
        enn_after: false,
    };
    assert!(!trace.record_event(event));
    event.before_us = stamp - 2_401;
    assert!(!trace.record_event(event));
    event.before_us = stamp - 100;
    event.after_us = stamp + 1;
    assert!(trace.record_event(event));
    assert!(!trace.record_event(event));
    assert!(!trace.push(stamp, [0; 6]));
    assert!(trace.push(stamp + 2, [0; 6]));
    assert!(!trace.complete());
}

#[test]
fn tmc18_dynamic_plan_is_fixed_and_stops_before_and_after_restart() {
    use vibration_plan::{prepare_dynamic, DYNAMIC_RPM, DYNAMIC_WRITE_BUDGET_US};

    assert_eq!(DYNAMIC_RPM, [0, 5, 10, 20, 30, 20, 10, 5, 0, 5, 10, 0]);
    assert_eq!(DYNAMIC_WRITE_BUDGET_US, 200_000);
    let config = prepare_dynamic().unwrap();
    assert_eq!(config.gconf().raw(), 0xe0);
    assert_eq!(config.chopconf().raw(), 0x14030053);
    assert_eq!(config.pwmconf().raw(), 0xc10d0024);
    assert_eq!(config.run().code, 8);
    assert_eq!(config.hold().code, 3);
    let codes = DYNAMIC_RPM.map(|rpm| velocity(16, rpm * 1000).unwrap().code());
    assert_eq!(
        codes,
        [0, 373, 746, 1491, 2237, 1491, 746, 373, 0, 373, 746, 0]
    );
}

#[test]
fn tmc18_dynamic_command_is_strict_and_consumes_nonce() {
    let nonce = 0x12ab34cd;
    assert_eq!(
        parse_command(b"DYNAMIC 12ab34cd 0", nonce),
        Some(Command::Dynamic { node: 0 })
    );
    assert_eq!(
        parse_command(b"DYNAMIC 12ab34cd 1", nonce),
        Some(Command::Dynamic { node: 1 })
    );
    for invalid in [
        b"DYNAMIC 12ab34ce 0".as_slice(),
        b"DYNAMIC 12ab34cd 2",
        b"DYNAMIC 12ab34cd -1",
        b"DYNAMIC 12ab34cd +0",
        b"DYNAMIC 12ab34cd 0 30",
        b"DYNAMIC 12ab34cd",
    ] {
        assert_eq!(parse_command(invalid, nonce), None);
    }
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"DYNAMIC 12ab34cd 0\nX".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::TrailingInput)
    );
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"DYNAMIC 12ab34cd 0\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::Ready(Command::Dynamic { node: 0 }))
    );
    let mut bytes = b"DYNAMIC 12ab34cd 0\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::Pending)
    );
}

#[test]
fn tmc18_ramp_plan_is_bounded_symmetric_and_has_fixed_holds() {
    use vibration_plan::{
        ramp_start_ok, ramp_step, RAMP_HOLD_US, RAMP_JITTER_US, RAMP_PERIOD_US, RAMP_RPM,
    };

    assert_eq!(RAMP_RPM.len(), 31);
    assert_eq!(RAMP_JITTER_US, 1_000);
    assert!(!ramp_start_ok(200_000, 199_999));
    assert!(ramp_start_ok(200_000, 200_000));
    assert!(ramp_start_ok(200_000, 201_000));
    assert!(!ramp_start_ok(200_000, 201_001));
    assert!(!ramp_start_ok(u64::MAX, 0));
    assert_eq!(RAMP_PERIOD_US, 200_000);
    assert_eq!(RAMP_HOLD_US, 2_000_000);
    assert_eq!(RAMP_RPM[0], 0);
    assert_eq!(RAMP_RPM[15], 30);
    assert_eq!(RAMP_RPM[30], 0);
    let mut total_us = 0;
    for (index, rpm) in RAMP_RPM.into_iter().enumerate() {
        let expected = 2 * index.min(30 - index) as i64;
        assert_eq!(rpm, expected);
        let (dwell, samples) = ramp_step(index).unwrap();
        assert_eq!(
            (dwell, samples),
            if index == 15 || index == 30 {
                (2_000_000, 512)
            } else {
                (200_000, 24)
            }
        );
        total_us += dwell;
        let code = velocity(16, 1000 * rpm).unwrap().code();
        let oracle = (rpm * 3200 * 16_777_216 + 360_000_000) / 720_000_000;
        assert_eq!(i64::from(code), oracle);
    }
    assert_eq!(total_us, 9_800_000);
    assert!(ramp_step(31).is_none());
    assert!(ramp_step(usize::MAX).is_none());
}

#[test]
fn tmc18_ramp_command_is_strict_and_consumes_nonce() {
    let nonce = 0x12ab34cd;
    assert_eq!(
        parse_command(b"RAMP 12ab34cd 0", nonce),
        Some(Command::Ramp { node: 0 })
    );
    assert_eq!(
        parse_command(b"RAMP 12ab34cd 1", nonce),
        Some(Command::Ramp { node: 1 })
    );
    for invalid in [
        b"RAMP 12ab34ce 0".as_slice(),
        b"RAMP 12ab34cd 2",
        b"RAMP 12ab34cd +0",
        b"RAMP 12ab34cd -1",
        b"RAMP 12ab34cd 0 30",
        b"RAMP 12ab34cd",
    ] {
        assert_eq!(parse_command(invalid, nonce), None);
    }
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"RAMP 12ab34cd 0\nX".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::TrailingInput)
    );
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"RAMP 12ab34cd 0\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::Ready(Command::Ramp { node: 0 }))
    );
    let mut bytes = b"RAMP 12ab34cd 0\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::Pending)
    );
}

#[test]
fn tmc18_reverse_plan_crosses_zero_with_fixed_holds_and_signed_words() {
    use rust_tmc2209::registers::Vactual;
    use vibration_plan::{reverse_step, REVERSE_RPM};

    assert_eq!(
        REVERSE_RPM,
        [0, 2, 4, 6, 8, 10, 8, 6, 4, 2, 0, -2, -4, -6, -8, -10, -8, -6, -4, -2, 0]
    );
    let mut total_us = 0;
    for (index, rpm) in REVERSE_RPM.into_iter().enumerate() {
        let (dwell, samples) = reverse_step(index).unwrap();
        assert_eq!(
            (dwell, samples),
            if matches!(index, 5 | 10 | 15 | 20) {
                (2_000_000, 512)
            } else {
                (200_000, 24)
            }
        );
        total_us += dwell;
        if index != 0 {
            assert_eq!((rpm - REVERSE_RPM[index - 1]).abs(), 2);
        }
        let magnitude = (rpm.abs() * 3200 * 16_777_216 + 360_000_000) / 720_000_000;
        let expected = (magnitude * rpm.signum()) as i32;
        let code = velocity(16, 1000 * rpm).unwrap().code();
        assert_eq!(code, expected);
        let word = Vactual::from_write(0).unwrap().with_velocity(code).unwrap();
        assert_eq!(word.raw(), (expected as u32) & 0x00ff_ffff);
    }
    assert_eq!(total_us, 11_400_000);
    assert!(reverse_step(21).is_none());
    assert!(reverse_step(usize::MAX).is_none());
}

#[test]
fn tmc18_reverse_command_is_strict_and_consumes_nonce() {
    let nonce = 0x12ab34cd;
    assert_eq!(
        parse_command(b"REVERSE 12ab34cd 0", nonce),
        Some(Command::Reverse { node: 0 })
    );
    assert_eq!(
        parse_command(b"REVERSE 12ab34cd 1", nonce),
        Some(Command::Reverse { node: 1 })
    );
    for invalid in [
        b"REVERSE 12ab34ce 0".as_slice(),
        b"REVERSE 12ab34cd 2",
        b"REVERSE 12ab34cd +0",
        b"REVERSE 12ab34cd -1",
        b"REVERSE 12ab34cd 0 -10",
        b"REVERSE 12ab34cd",
    ] {
        assert_eq!(parse_command(invalid, nonce), None);
    }
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"REVERSE 12ab34cd 0\nX".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::TrailingInput)
    );
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"REVERSE 12ab34cd 0\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::Ready(Command::Reverse { node: 0 }))
    );
    let mut bytes = b"REVERSE 12ab34cd 0\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::Pending)
    );
}

#[test]
fn tmc18_dual_plan_is_bounded_and_sign_changes_pass_through_zero() {
    use vibration_plan::{DualOrder, DUAL_RPM, DUAL_SAMPLES, RAMP_HOLD_US};

    assert_eq!(
        DUAL_RPM,
        [
            [0, 0],
            [10, 10],
            [10, 5],
            [5, 10],
            [0, 0],
            [10, -10],
            [0, 0],
            [-10, 10],
            [0, 0]
        ]
    );
    assert_eq!(DUAL_SAMPLES, 256);
    assert_eq!(RAMP_HOLD_US * DUAL_RPM.len() as u64, 18_000_000);
    assert_eq!(DualOrder::LeftFirst.nodes(), [0, 1]);
    assert_eq!(DualOrder::RightFirst.nodes(), [1, 0]);
    for node in 0..2 {
        let mut previous = 0;
        for pair in DUAL_RPM {
            let rpm = pair[node];
            assert!(rpm.abs() <= 10);
            assert!(rpm * previous >= 0);
            let code = velocity(16, rpm * 1000).unwrap().code();
            let expected = match rpm {
                0 => 0,
                5 => 373,
                10 => 746,
                -10 => -746,
                _ => unreachable!(),
            };
            assert_eq!(code, expected);
            previous = rpm;
        }
        assert_eq!(previous, 0);
    }
}

#[test]
fn tmc18_dual_command_is_strict_and_consumes_nonce() {
    use vibration_plan::DualOrder;

    let nonce = 0x12ab34cd;
    assert_eq!(
        parse_command(b"DUAL 12ab34cd lr", nonce),
        Some(Command::Dual {
            order: DualOrder::LeftFirst
        })
    );
    assert_eq!(
        parse_command(b"DUAL 12ab34cd rl", nonce),
        Some(Command::Dual {
            order: DualOrder::RightFirst
        })
    );
    for invalid in [
        b"DUAL 12ab34ce lr".as_slice(),
        b"DUAL 12ab34cd LR",
        b"DUAL 12ab34cd 0",
        b"DUAL 12ab34cd",
        b"DUAL 12ab34cd lr 10",
        b"DUAL 12ab34cd lr rl",
    ] {
        assert_eq!(parse_command(invalid, nonce), None);
    }
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"DUAL 12ab34cd lr\nX".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::TrailingInput)
    );
    let mut gate = CommandGate::new(nonce);
    let mut bytes = b"DUAL 12ab34cd rl\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::Ready(Command::Dual {
            order: DualOrder::RightFirst
        }))
    );
    let mut bytes = b"DUAL 12ab34cd lr\n".iter().copied();
    assert_eq!(
        gate.poll(|| Ok::<_, ()>(bytes.next())),
        Ok(GatePoll::Pending)
    );
}
