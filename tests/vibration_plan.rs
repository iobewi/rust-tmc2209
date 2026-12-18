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
        prepare_session, session_period_us, SESSION_HIGH_US, SESSION_PULSES, SESSION_SWITCH_SAMPLE,
    };

    let profile = prepare_session().unwrap();
    assert_eq!(profile.gconf().raw(), 0x1c0);
    assert_eq!(profile.chopconf().raw(), 0x14030053);
    assert_eq!(profile.pwmconf().raw(), 0xc10d0024);
    assert_eq!(profile.run().code, 8);
    assert_eq!(profile.hold().code, 3);
    assert_eq!(SESSION_PULSES, 803);
    assert_eq!(SESSION_SWITCH_SAMPLE, SAMPLE_COUNT / 2);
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
