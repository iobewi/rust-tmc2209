# Public API usage

The generic core owns no GPIO. The optional experimental [ESP32-S3 adapter](esp-integration.md)
has functional bench evidence, not a physical timing guarantee.
An application supplies a bounded Uart implementation, a conservative
Timing model and a fixed address topology. Read [architecture](architecture.md) before
implementing the adapter. Echo::Absent is valid only when local echo
is genuinely absent. Echo::Present requires independent classification;
Echo::Transcript is the opt-in complete transcript policy with the
limitations described in [operating limits](limitations.md).


Keep ENN high and STEP inhibited during initialization and configuration.
Use stable low SPREAD for the supported configuration profile. No
successful software operation authorizes activation by itself.

## Start a bus

Provide an implementation of `transport::Uart` for the target hardware.
Every primitive must return within an independently established finite
bound, including error paths; the synchronous core cannot preempt a
blocked primitive. Use one monotonic non-wrapping tick unit for all
timing bounds and deadlines. Implement independent echo classification,
a complete transcript, or an actually echo-free path as appropriate.
Do not implement proof methods as unconditional success. See the trait
documentation for the required completion, RX tail, cancellation,
drainage and idle contracts.

The following generic function accepts the initialized hardware adapter,
the justified timing/profile, and separate fresh absolute budgets.
The application has already established electrical quiescence and
inhibition. All bootstrap writes and reads are guarded; successful IOIN
does not prove physical uniqueness of a strapped address.

```rust
use rust_tmc2209::{
    address::Address,
    bus::{Budget, Bus, BusError},
    registers::Ioin,
    transport::{Echo, Timing, Transport, Uart},
};

fn connect<U: Uart>(
    uart: U,
    address: Address,
    timing: Timing,
    echo: Echo,
    init: Budget,
    identify: Budget,
    diagnostics: Budget,
) -> Result<Bus<U>, BusError<U::Error>> {
    let mut bus = Bus::new(Transport::new(uart), &[address], timing, echo)?;
    bus.initialize(init)?;
    let _identity = bus.read::<Ioin>(address, identify)?;
    let _snapshot = bus.diagnostics(address, diagnostics)?;
    Ok(bus)
}
```

The budgets contain `deadline`, `total_polls` and `stage_polls`.
Calculate each from the target's monotonic clock and conservative
operation reservation; ensure each remains fresh when the operation
starts. Initialize all physical addresses together for a multi-node bus
instead of creating independent owners for the same wire.

## Configure and command

Example (illustrative, not a recommended motor tuning):

```rust
use rust_tmc2209::{
    address::Address,
    bus::{Budget, Bus},
    config::{ChopperMode, MotionMode, MotorConfig},
    helpers::{current::{Reference, Vsense}, velocity},
    registers::{Chopconf, Pwmconf, Vactual},
    transport::Uart,
};

fn configure<U: Uart>(bus: &mut Bus<U>, address: Address, budget: Budget)
    -> Result<(), &'static str>
{
    let config = MotorConfig {
        sense_microohms: 110_000,
        vsense: Vsense::High,
        reference: Reference::Internal,
        clock_hz: 12_000_000,
        run_rms_microamps: 900_000,
        hold_rms_microamps: 450_000,
        microsteps: 16,
        interpolate: true,
        reverse: false,
        chopper: ChopperMode::StealthChop { upper_step_millihz: None },
        motion: MotionMode::InternalVelocity,
        powerdown_min_microseconds: 50_000,
        hold_delay_min_microseconds: 25_000,
        chopconf: Chopconf::from_write(0x10010053).map_err(|_| "chopper")?,
        pwmconf: Pwmconf::from_write(0xc10d0024).map_err(|_| "PWM")?,
        stall: None,
    }.prepare().map_err(|_| "configuration")?;
    bus.apply_config(address, &config, budget).map_err(|_| "apply")?;
    Ok(())
}

fn command<U: Uart>(bus: &mut Bus<U>, address: Address, budget: Budget)
    -> Result<(), &'static str>
{
    let speed = velocity::from_milli_rpm(60_000, 12_000_000, 200, 16)
        .map_err(|_| "speed")?;
    let value = Vactual::from_write(0)
        .and_then(|v| v.with_velocity(speed.code()))
        .map_err(|_| "velocity")?;
    bus.write(address, value, budget).map_err(|_| "write")
}
```

The example simplifies error reporting; real applications should retain
BusError and ApplyError including uncertain writes and confirmed prefix.
Initialize the full bus before configure. Call command only after explicit
application authorization and with compatible configuration. Budget deadlines
are absolute adapter ticks, not durations; choose a fresh suitable budget
for each operation. For external STEP/DIR, use the corresponding motion
profile and application-controlled pulses. VACTUAL=0 selects external STEP
and is not an emergency stop.

Use bus.diagnostics(address, budget) for a sequential read-only acquisition.
Raw words and decoded indications are not simultaneous measurements.

On communication or reset failure, inhibit motion independently of UART,
inspect the error, and use bounded recover followed by initialize. Recovery
does not restore motor settings or movement. Explicitly reapply configuration
and reauthorize motion. A Faulted bus requires external reinitialization
with established quiescence. Consume the instance with
`Bus::into_transport` to regain ownership if needed; this performs no
cancellation, quiescence check, reset or motion inhibition. A fresh Bus
starts a new evidence lifetime, and old epoch values cannot be compared
across instances. Never blindly retry an uncertain write.
`Ready` describes communication, not motor readiness.
`clear_status` confirms acceptance of a GSTAT W1C command; a persisting
fault can leave drv_err set. Consult the observed GSTAT or fresh diagnostics.
Threshold and TSTEP helper frequencies count effective microstep events:
with DEDGE=1 that is twice the full STEP pulse-cycle frequency. The
threshold helpers use nominal counts, not hysteresis-adjusted counts.
At TCOOLTHRS = 0xFFFFF, a saturated TSTEP = 0xFFFFF satisfies the nominal
register inequality TCOOLTHRS >= TSTEP > TPWMTHRS when TPWMTHRS is lower
(datasheet rev. 1.09, pp. 28–29). This is not evidence that StallGuard or
CoolStep is operational at standstill or the actual speed is in range:
TSTEP saturation represents standstill or overflow, and hysteresis and
the physical operating conditions still apply. Treat saturated diagnostic
samples as such, not as finite measured speeds. The maximum threshold
remains a valid encoding; no new configuration restriction is imposed.

The full simulated lifecycle is exercised by tests/integration.rs.
