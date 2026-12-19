#![no_std]
#![no_main]
#![forbid(unsafe_code)]

// TMC-22 C4: independent, inhibited, read-only overflow qualification.
use core::panic::PanicInfo;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_println::println;
use rust_tmc2209::{
    adapter::esp::{qualification::Telemetry, EspPort, EspUart},
    address::Address,
    transport::Transport,
};

#[path = "../uart_qualification_common.rs"]
mod common;
use common::{budget, check_absent, halt, must, raw_counters, recover, require, BOUNDS, PROFILE};

esp_bootloader_esp_idf::esp_app_desc!();

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    halt()
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    // Independent inhibition required through reset/flash. No enable path.
    let _enn0 = Output::new(p.GPIO7, Level::High, OutputConfig::default());
    let _enn1 = Output::new(p.GPIO13, Level::High, OutputConfig::default());
    let _step0 = Output::new(p.GPIO16, Level::Low, OutputConfig::default());
    let _step1 = Output::new(p.GPIO21, Level::Low, OutputConfig::default());
    let _dir0 = Output::new(p.GPIO15, Level::Low, OutputConfig::default());
    let _dir1 = Output::new(p.GPIO14, Level::Low, OutputConfig::default());

    let telemetry = Telemetry::new();
    let console = must(
        "console",
        EspPort::new(p.UART0, 115_200, p.GPIO43, p.GPIO44),
    );
    let uart = must(
        "uart",
        EspPort::new(p.UART1, PROFILE.baud, p.GPIO9, p.GPIO8),
    );
    println!("C4_OVERFLOW_BEGIN baud=230400 ENN=high STEP=low");
    let config0 = console.qualification_readback();
    let config1 = uart.qualification_readback();
    println!("CONFIG UART0 {:?}", config0);
    println!("CONFIG UART1 {:?}", config1);
    println!("BOOT_RAW {:?}", uart.qualification_rx());
    require("fixed configuration", config0.fixed && config1.fixed);
    let monitor = Input::new(p.GPIO17, InputConfig::default().with_pull(Pull::None));
    let mut adapter = must(
        "adapter",
        EspUart::new_with_transcript(uart, monitor, BOUNDS),
    );
    must("attach", adapter.attach_qualification(&telemetry));
    println!(
        "BOOT_RX {:?}",
        must("initialize RX", adapter.initialize_rx(budget()))
    );
    let addresses = [
        must("left", Address::new(0)),
        must("right", Address::new(1)),
    ];
    let mut transport = Transport::new(adapter);

    let baseline = check_absent(&mut transport, addresses);
    telemetry.enable_overflow_trace();

    // Exclusive injector after validated, clean raw read epochs.
    let mut adapter = transport.into_inner();
    let (count, faults) = must(
        "overflow injection",
        adapter.qualification_overflow(budget()),
    );
    println!(
        "T06_INJECTED batches=34 bytes=136 count={} faults={:?}",
        count, faults
    );
    if !faults.overflow {
        println!("T06 BLOCKED no real overflow latch");
        halt();
    }
    let mut transport = Transport::new(adapter);
    recover(&mut transport, Some(&telemetry));
    let trace = must(
        "overflow trace",
        telemetry.overflow_trace().ok_or("missing"),
    );
    require(
        "reset evidence",
        trace.before_drain.is_some_and(|s| s.faults.overflow)
            && trace.drained.is_some_and(|s| s.count == 0)
            && trace.reset.is_some(),
    );
    let adapter = transport.into_inner();
    let (count, after) = adapter.qualification_rx();
    println!(
        "T06_DRAIN count={} flags={:?} recorded={:?}",
        count,
        after,
        adapter.recovery_faults()
    );
    require(
        "drain clean",
        count == 0 && !after.any() && adapter.recovery_faults().is_some_and(|f| f.overflow),
    );
    let mut transport = Transport::new(adapter);
    require(
        "overflow IFCNT unchanged",
        raw_counters(&mut transport, addresses, Some(&telemetry)) == baseline,
    );
    println!("T06 PASS");

    println!("C4_OVERFLOW_FINISHED motors inhibited");
    halt()
}
