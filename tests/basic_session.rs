#[path = "../examples/esp32-s3/src/basic_session.rs"]
mod basic_session;

use basic_session::{execute, Action, STATIONARY_MS};

#[test]
fn stationary_before_run_and_inhibit_before_clear() {
    let mut trace = Vec::new();
    assert_eq!(
        execute(true, |action| {
            trace.push(action);
            Ok::<_, ()>(true)
        }),
        Ok(true)
    );
    let first_run = trace.iter().position(|a| *a == Action::Run(0)).unwrap();
    let prefix = &trace[..first_run];
    assert_eq!(
        prefix
            .iter()
            .filter(|a| **a == Action::WaitMillisecond)
            .count(),
        200
    );
    assert!(prefix.contains(&Action::CheckStationary(0)));
    assert!(prefix.contains(&Action::CheckStationary(1)));
    assert_eq!(trace[1], Action::Enable);
    assert_eq!(
        &trace[trace.len() - 3..],
        &[Action::Inhibit, Action::Clear(0), Action::Clear(1)]
    );
}

#[test]
fn no_authorization_or_failed_stationary_check_means_no_motion() {
    for authorized in [false, true] {
        let mut trace = Vec::new();
        assert_eq!(
            execute(authorized, |action| {
                trace.push(action);
                Ok::<_, ()>(action != Action::CheckStationary(1))
            }),
            Ok(false)
        );
        assert!(!trace.iter().any(|a| matches!(a, Action::Run(_))));
        if !authorized {
            assert!(trace.is_empty());
        } else {
            assert!(trace.contains(&Action::Inhibit));
        }
    }
}

#[test]
fn stop_at_each_stationary_and_active_poll() {
    for stop_after in [
        0,
        1,
        STATIONARY_MS,
        STATIONARY_MS + 1,
        STATIONARY_MS + 3,
        STATIONARY_MS + 5,
        STATIONARY_MS + 100,
    ] {
        let mut polls = 0;
        let mut trace = Vec::new();
        assert_eq!(
            execute(true, |action| {
                trace.push(action);
                let keep_going = if action == Action::Continue {
                    let keep = polls < stop_after;
                    polls += 1;
                    keep
                } else {
                    true
                };
                Ok::<_, ()>(keep_going)
            }),
            Ok(false)
        );
        if stop_after == 0 {
            assert_eq!(trace, [Action::Continue]);
        } else {
            assert_eq!(
                &trace[trace.len() - 3..],
                &[Action::Inhibit, Action::Clear(0), Action::Clear(1)]
            );
        }
        if stop_after <= STATIONARY_MS + 2 {
            assert!(!trace.iter().any(|a| matches!(a, Action::Run(_))));
        }
    }
}

#[test]
fn errors_inhibit_and_never_replay_or_continue_cleanup() {
    for failure in [
        Action::CheckStationary(1),
        Action::Run(0),
        Action::Run(1),
        Action::Clear(0),
        Action::Clear(1),
    ] {
        let mut trace = Vec::new();
        assert_eq!(
            execute(true, |action| {
                trace.push(action);
                if action == failure {
                    Err(())
                } else {
                    Ok(true)
                }
            }),
            Err(())
        );
        assert_eq!(trace.iter().filter(|a| **a == failure).count(), 1);
        let inhibit = trace.iter().position(|a| *a == Action::Inhibit).unwrap();
        let error = trace.iter().position(|a| *a == failure).unwrap();
        if matches!(failure, Action::Clear(_)) {
            assert!(inhibit < error);
            assert_eq!(trace.last(), Some(&failure));
        } else {
            assert!(inhibit > error);
            assert_eq!(trace.last(), Some(&Action::Inhibit));
            assert!(!trace.iter().any(|a| matches!(a, Action::Clear(_))));
        }
    }
}

#[test]
fn stationary_register_indications_are_necessary_not_physical_proof() {
    use rust_tmc2209::{address::Address, diagnostics::RawDiagnostics, registers::*};
    let address = Address::new(1).unwrap();
    // Independently encoded: STST and stealth bits 31/30, CS_ACTUAL=8,
    // IOIN version 0x21, MS1=1, ENN/STEP/DIR/SPREAD all low.
    let nominal = RawDiagnostics {
        gstat_before: Gstat::from_observed(0),
        driver: DrvStatus::from_observed(0xc0080000),
        pins: Ioin::from_observed(0x21000004),
        stall: SgResult::from_observed(0),
        step: Tstep::from_observed(0xfffff),
        position: Mscnt::from_observed(0),
        phase_targets: Mscuract::from_observed(0),
        pwm_scale: PwmScale::from_observed(0x30),
        pwm_auto: PwmAuto::from_observed(0x000d0024),
        gstat_after: Gstat::from_observed(0),
    };
    assert!(basic_session::stationary_indications(nominal, address, 8));
    for raw in [
        RawDiagnostics {
            driver: DrvStatus::from_observed(0xc0030000),
            ..nominal
        },
        RawDiagnostics {
            driver: DrvStatus::from_observed(0x40080000),
            ..nominal
        },
        RawDiagnostics {
            pins: Ioin::from_observed(0x21000005),
            ..nominal
        },
        RawDiagnostics {
            gstat_after: Gstat::from_observed(1),
            ..nominal
        },
        RawDiagnostics {
            pwm_scale: PwmScale::from_observed(0x00010030),
            ..nominal
        },
    ] {
        assert!(!basic_session::stationary_indications(raw, address, 8));
    }
}
