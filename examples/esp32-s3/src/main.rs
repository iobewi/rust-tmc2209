#![no_std]
#![no_main]
#![forbid(unsafe_code)]

use core::panic::PanicInfo;
use esp_hal::{
    gpio::{Event, Input, InputConfig, Level, Output, OutputConfig, Pull},
    time::Instant,
};
use esp_println::println;
use rust_tmc2209::adapter::esp::{EspPort, EspProbe, ProbeFrame};

esp_bootloader_esp_idf::esp_app_desc!();

// Read-only IOIN probing on the installed bus by default.
// Loopback requires both TMC2209 modules to be physically disconnected.
const TMC_READ: bool = true;
const BAUD: u32 = if cfg!(feature = "uart-460800") && !cfg!(feature = "uart-production") {
    460_800
} else if cfg!(any(feature = "uart-production", feature = "uart-230400")) {
    230_400
} else if cfg!(feature = "uart-115200") {
    115_200
} else if cfg!(feature = "uart-57600") {
    57_600
} else {
    19_200
};
const INJECT_DELAY_US: u64 = 0;
const CAPTURE_US: u64 = 30_000;
const IDLE_TEST_US: u64 = 10_000;
const MAX_POLLS: u32 = 200_000;

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    println!("PANIC: {}", info);
    halt()
}

fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

fn now() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    // VL53X-1 (left) and VL53X-3 (right): both motors remain disabled.
    // External inhibition is required even during reset or boot.
    let _enn_left = Output::new(p.GPIO7, Level::High, OutputConfig::default());
    let _enn_right = Output::new(p.GPIO13, Level::High, OutputConfig::default());
    let _step_left = Output::new(p.GPIO16, Level::Low, OutputConfig::default());
    let _step_right = Output::new(p.GPIO21, Level::Low, OutputConfig::default());
    let _dir_left = Output::new(p.GPIO15, Level::Low, OutputConfig::default());
    let _dir_right = Output::new(p.GPIO14, Level::Low, OutputConfig::default());
    // VL53X-2: GPIO17 is connected to GPIO8, GPIO18 is an optional marker.
    let mut marker = Output::new(p.GPIO18, Level::Low, OutputConfig::default());
    let monitor_config = InputConfig::default().with_pull(Pull::None);
    let mut monitor = Input::new(p.GPIO17, monitor_config).into_flex();
    let mut uart = match EspPort::new(p.UART1, BAUD, p.GPIO9, p.GPIO8) {
        Ok(port) => EspProbe::new(port),
        Err(error) => {
            println!("UART_INIT_ERROR: {:?}", error);
            halt();
        }
    };

    println!(
        "probe baud={} tmc_read={} delay_us={}",
        BAUD, TMC_READ, INJECT_DELAY_US
    );

    // Two fixed frames for detached loopback, or one IOIN read per slave.
    let frames = if TMC_READ {
        [ProbeFrame::Ioin0, ProbeFrame::Ioin1]
    } else {
        [ProbeFrame::Loopback4, ProbeFrame::Loopback8]
    };

    for (index, frame) in frames.into_iter().enumerate() {
        let wire = frame.bytes();
        println!("REQUEST index={} bytes={:02x?}", index, wire);
        let mut bytes = [0u8; 32];
        let mut timestamps = [0u64; 32];
        let mut count = 0usize;
        let mut done = None;
        let mut rx_error = None;
        let mut full = false;
        // A stale RX byte or sticky fault prevents any probe transmission.
        match uart.pending_rx() {
            Ok(0) => {}
            Ok(count) => {
                println!("PRECONDITION_FAILED rx={}", count);
                break;
            }
            Err(error) => {
                println!("PRECONDITION_RX_ERROR: {:?}", error);
                break;
            }
        }
        if !uart.write_ready() {
            println!("PRECONDITION_TX_NOT_READY");
            break;
        }
        uart.clear_tx_done();
        if uart.tx_done() {
            println!("STALE_TX_DONE");
            break;
        }
        monitor.unlisten();
        monitor.clear_interrupt();
        monitor.listen(Event::AnyEdge);
        if !monitor.is_listening() {
            println!("MONITOR_ARM_FAILED");
            break;
        }
        let start = now();
        marker.set_high();
        let accepted = uart.submit(frame);
        let submitted = now();
        let accepted = match accepted {
            Ok(count) => count,
            Err(error) => {
                marker.set_low();
                println!("TX_ERROR: {:?}", error);
                break;
            }
        };
        if accepted != wire.len() {
            marker.set_low();
            println!("PARTIAL_TX accepted={}", accepted);
            break;
        }

        // Intentionally delayed polling can be enabled for negative tests.
        // Capture is observational: never classify these bytes as echo.
        for _ in 0..MAX_POLLS {
            let t = now();
            if t.saturating_sub(start) >= CAPTURE_US {
                break;
            }
            if submitted.saturating_add(INJECT_DELAY_US) > t {
                continue;
            }
            if done.is_none() && uart.tx_done() {
                done = Some(now());
                marker.set_low();
            }
            if count == bytes.len() {
                full = true;
                break;
            }
            match uart.read_clean_snapshot(&mut bytes[count..count + 1]) {
                Ok(0) => {}
                Ok(1) => {
                    timestamps[count] = now();
                    count += 1;
                }
                Ok(_) => {
                    full = true;
                    break;
                }
                Err(error) => {
                    rx_error = Some(error);
                    break;
                }
            }
        }
        marker.set_low();
        if rx_error.is_none() {
            // Detect a sticky error raised after the last byte snapshot.
            match uart.pending_rx() {
                Ok(0) => {}
                Ok(pending) => {
                    println!("RX_PENDING_AFTER_CAPTURE count={}", pending);
                    full = true;
                }
                Err(error) => rx_error = Some(error),
            }
        }
        let ended = now();
        let edge = monitor.is_interrupt_set() || !monitor.is_listening();
        println!(
            "FRAME len={} start={} submitted={} done={:?} end={} rx={} error={:?} full={} edge={}",
            wire.len(),
            start,
            submitted,
            done,
            ended,
            count,
            rx_error,
            full,
            edge
        );
        if rx_error.is_none() {
            for i in 0..count {
                println!(
                    "RX index={} byte={:02x} observed_us={}",
                    i, bytes[i], timestamps[i]
                );
            }
        } else {
            println!("RX_INVALIDATED; captured bytes not published");
        }
        if done.is_none() || rx_error.is_some() || full || ended.saturating_sub(start) < CAPTURE_US
        {
            println!("CAPTURE_INCOMPLETE");
            break;
        }

        // No UART transmission during this interval. External pulse
        // injection is optional. This tests latch retention, not proof.
        monitor.unlisten();
        monitor.clear_interrupt();
        monitor.listen(Event::AnyEdge);
        if !monitor.is_listening() {
            println!("IDLE_ARM_FAILED");
            break;
        }
        let idle_start = now();
        let high_start = monitor.is_high();
        marker.set_high();
        for _ in 0..MAX_POLLS {
            if now().saturating_sub(idle_start) >= IDLE_TEST_US {
                break;
            }
        }
        let high_end = monitor.is_high();
        let edge = monitor.is_interrupt_set() || !monitor.is_listening();
        let elapsed = now().saturating_sub(idle_start);
        marker.set_low();
        println!(
            "IDLE elapsed_us={} high_start={} high_end={} edge={} complete={}",
            elapsed,
            high_start,
            high_end,
            edge,
            elapsed >= IDLE_TEST_US
        );
        if elapsed < IDLE_TEST_US {
            println!("IDLE_INCOMPLETE");
            break;
        }
    }

    println!("PROBE_FINISHED; reset to repeat");
    halt();
}
