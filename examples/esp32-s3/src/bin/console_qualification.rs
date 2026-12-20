#![no_std]
#![no_main]
#![forbid(unsafe_code)]

// TMC-22 C4 T07: deliberately inhibited console test, never executes commands.
use core::{fmt::Debug, panic::PanicInfo};
use esp_hal::{
    gpio::{Level, Output, OutputConfig},
    time::Instant,
};
use esp_println::println;
use rust_tmc2209::adapter::esp::EspPort;

#[path = "../console_abort.rs"]
mod console_abort;
#[path = "../console_order.rs"]
mod console_order;
#[allow(dead_code)]
#[path = "../vibration_plan.rs"]
mod vibration_plan;
use vibration_plan::{CommandGate, GatePoll};

esp_bootloader_esp_idf::esp_app_desc!();

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    halt()
}

fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

fn must<T, E: Debug>(label: &str, result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => {
            println!("FAIL {}: {:?}", label, error);
            halt()
        }
    }
}

fn require(label: &str, condition: bool) {
    if !condition {
        println!("FAIL {}", label);
        halt();
    }
}

fn now() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

fn wait_for_activity(console: &EspPort<'_>) -> Result<(), console_abort::AbortSignal> {
    let start = now();
    let mut last = start;
    for _ in 0..50_000_000 {
        let current = now();
        if current < last || current - start >= 10_000_000 {
            return Ok(());
        }
        last = current;
        console_abort::check_abort(console)?;
    }
    Ok(())
}

fn wait_no_consume() -> bool {
    let start = now();
    let mut last = start;
    for _ in 0..50_000_000 {
        let current = now();
        if current < last {
            return false;
        }
        if current - start >= 5_000_000 {
            return true;
        }
        last = current;
    }
    false
}

fn gate_line(gate: &mut CommandGate, bytes: &[u8]) -> GatePoll {
    let mut input = bytes.iter().copied();
    match gate.poll(|| Ok::<_, core::convert::Infallible>(input.next())) {
        Ok(result) => result,
        Err(never) => match never {},
    }
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    let mut enn0 = Output::new(p.GPIO7, Level::High, OutputConfig::default());
    let mut enn1 = Output::new(p.GPIO13, Level::High, OutputConfig::default());
    let mut step0 = Output::new(p.GPIO16, Level::Low, OutputConfig::default());
    let mut step1 = Output::new(p.GPIO21, Level::Low, OutputConfig::default());
    let mut dir0 = Output::new(p.GPIO15, Level::Low, OutputConfig::default());
    let mut dir1 = Output::new(p.GPIO14, Level::Low, OutputConfig::default());

    let mut console = must(
        "console",
        EspPort::new(p.UART0, 115_200, p.GPIO43, p.GPIO44),
    );
    let _uart = must("uart", EspPort::new(p.UART1, 230_400, p.GPIO9, p.GPIO8));
    require("clean console", must("pending", console.pending_rx()) == 0);
    // Simulate an already consumed gate, never execute the command.
    let old = b"BASE 1234abcd\n";
    let mut gate = CommandGate::new(0x1234_abcd);
    require(
        "simulated gate consumed",
        matches!(gate_line(&mut gate, old), GatePoll::Ready(_)),
    );
    println!("T07_STOP_READY send STOP LF now; inhibited");
    let result = wait_for_activity(&console);
    // Exactly the same local inhibit primitive as the vibration firmware.
    console_order::inhibit_then(
        || {
            console_abort::inhibit(&mut enn0, &mut step0, &mut dir0);
            console_abort::inhibit(&mut enn1, &mut step1, &mut dir1);
        },
        || {
            require(
                "STOP activity",
                matches!(result, Err(console_abort::AbortSignal::Activity)),
            );
            println!("T07_STOP_INHIBITED before discard/parse");
        },
    );
    require(
        "old consumed nonce rejected",
        gate_line(&mut gate, old) == GatePoll::Pending,
    );
    // Allow remainder of host line to arrive before bounded discard.
    require("settle STOP", wait_no_consume());
    let mut bytes = [0; 128];
    let count = must("discard STOP", console.read_clean_snapshot(&mut bytes));
    require("STOP content", &bytes[..count] == b"STOP\n");
    require(
        "clean after STOP",
        must("pending", console.pending_rx()) == 0,
    );
    let mut fresh = must(
        "fresh gate",
        console_order::prepare_gate(
            |discard| console.read_clean_snapshot(discard),
            || CommandGate::new(0x1234_abce),
        ),
    );
    require(
        "old nonce rejected by fresh gate",
        gate_line(&mut fresh, old) == GatePoll::Pending,
    );
    require(
        "fresh nonce accepted (not executed)",
        matches!(
            gate_line(&mut fresh, b"BASE 1234abce\n"),
            GatePoll::Ready(_)
        ),
    );
    println!("T07_STOP PASS; fresh gate simulated; no command executed");

    println!("T07_OVERFLOW_READY send exactly 136 zero bytes within 5 seconds; inhibited");
    let waited = wait_no_consume();
    let abort = console_abort::check_abort(&console);
    console_order::inhibit_then(
        || {
            console_abort::inhibit(&mut enn0, &mut step0, &mut dir0);
            console_abort::inhibit(&mut enn1, &mut step1, &mut dir1);
        },
        || {
            let (count, flags) = console.qualification_rx();
            println!(
                "T07_OVERFLOW_INHIBITED count={} flags={:?} abort={:?}",
                count, flags, abort
            );
            if let Err(console_abort::AbortSignal::Fault(error)) = &abort {
                println!("T07_CONSOLE_ERROR {:?}", error);
            }
            require("wait", waited);
            require(
                "real console overflow",
                flags.overflow && matches!(abort, Err(console_abort::AbortSignal::Fault(_))),
            );
            let mut gate_created = false;
            let blocked = console_order::prepare_gate(
                |discard| console.read_clean_snapshot(discard),
                || {
                    gate_created = true;
                    CommandGate::new(0x1234_abcf)
                },
            );
            require(
                "sticky RX fault blocks fresh gate",
                matches!(blocked, Err(console_order::GateStartError::Receive(_)))
                    && !gate_created
                    && console.pending_rx().is_err(),
            );
        },
    );
    println!("T07_OVERFLOW PASS UART0 logger intact; external reinitialization required");
    halt()
}
