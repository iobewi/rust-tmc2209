#![no_std]
#![no_main]
#![forbid(unsafe_code)]

use core::panic::PanicInfo;
use esp_hal::{
    gpio::{Event, Input, InputConfig, Level, Output, OutputConfig},
    time::Instant,
    uart::{Config, Uart, UartInterrupt},
};
use esp_println::println;

esp_bootloader_esp_idf::esp_app_desc!();

// Loopback ONLY for the first run. For TMC read-only probing use
// the generated IOIN request below.
const TMC_READ: bool = false;
const BAUD: u32 = 19_200;
const INJECT_DELAY_US: u64 = 0;
const CAPTURE_US: u64 = 30_000;
const IDLE_TEST_US: u64 = 10_000;
const MAX_POLLS: u32 = 200_000;

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

fn now() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

fn read_request() -> [u8; 4] {
    let mut frame = [5u8, 0, 6, 0];
    let mut crc = 0u8;
    for byte in &frame[..3] {
        for bit in 0..8 {
            let feedback = ((crc >> 7) ^ (byte >> bit)) & 1;
            crc <<= 1;
            if feedback != 0 {
                crc ^= 7;
            }
        }
    }
    frame[3] = crc;
    frame
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    // ENN high and STEP low: never enable a motor in this probe.
    let _enn = Output::new(p.GPIO8, Level::High, OutputConfig::default());
    let _step = Output::new(p.GPIO9, Level::Low, OutputConfig::default());
    let mut marker = Output::new(p.GPIO7, Level::Low, OutputConfig::default());
    let mut monitor = Input::new(p.GPIO6, InputConfig::default());
    let mut uart = Uart::new(p.UART1, Config::default().with_baudrate(BAUD))
        .unwrap()
        .with_tx(p.GPIO4)
        .with_rx(p.GPIO5);

    println!("probe baud={} tmc_read={} delay_us={}", BAUD, TMC_READ, INJECT_DELAY_US);
    monitor.listen(Event::AnyEdge);
    monitor.clear_interrupt();

    // Two fixed frames for loopback; a genuine TMC read only in bus mode.
    let request = read_request();
    let pattern = [0x55, 0xaa, 0x00, 0xff, 0x81, 0x7e, 0x35, 0xca];
    let frames: [&[u8]; 2] = if TMC_READ {
        [&request, &request]
    } else {
        [&pattern[..4], &pattern]
    };

    for frame in frames {
        let mut bytes = [0u8; 32];
        let mut timestamps = [0u64; 32];
        let mut count = 0usize;
        let mut done = None;
        let mut rx_error = false;
        let mut full = false;
        let mut stale = [0u8; 128];
        if uart.read_buffered(&mut stale).unwrap_or(1) != 0 || !uart.write_ready() {
            println!("PRECONDITION_FAILED");
            break;
        }
        uart.clear_interrupts(UartInterrupt::TxDone.into());
        monitor.clear_interrupt();
        let start = now();
        marker.set_high();
        let accepted = uart.write(frame);
        let submitted = now();
        let Ok(accepted) = accepted else {
            marker.set_low();
            println!("TX_ERROR");
            break;
        };
        if accepted != frame.len() {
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
            if t.saturating_sub(submitted) < INJECT_DELAY_US {
                continue;
            }
            if done.is_none() && uart.interrupts().contains(UartInterrupt::TxDone) {
                done = Some(now());
                marker.set_low();
            }
            if count == bytes.len() {
                full = true;
                break;
            }
            match uart.read_buffered(&mut bytes[count..count + 1]) {
                Ok(0) => {}
                Ok(1) => {
                    timestamps[count] = now();
                    count += 1;
                }
                _ => {
                    rx_error = true;
                    break;
                }
            }
        }
        marker.set_low();
        let ended = now();
        let edge = monitor.is_interrupt_set();
        println!(
            "FRAME len={} start={} submitted={} done={:?} end={} rx={} error={} full={} edge={}",
            frame.len(), start, submitted, done, ended, count, rx_error, full, edge
        );
        for i in 0..count {
            println!("RX index={} byte={:02x} observed_us={}", i, bytes[i], timestamps[i]);
        }
        if done.is_none() || rx_error || full || ended.saturating_sub(start) < CAPTURE_US {
            println!("CAPTURE_INCOMPLETE");
            break;
        }

        // No UART transmission during this interval. External pulse
        // injection is optional. This tests latch retention, not proof.
        monitor.clear_interrupt();
        let idle_start = now();
        let high_start = monitor.is_high();
        marker.set_high();
        for _ in 0..MAX_POLLS {
            if now().saturating_sub(idle_start) >= IDLE_TEST_US {
                break;
            }
        }
        marker.set_low();
        println!(
            "IDLE elapsed_us={} high_start={} high_end={} edge={}",
            now().saturating_sub(idle_start),
            high_start,
            monitor.is_high(),
            monitor.is_interrupt_set()
        );
    }

    println!("PROBE_FINISHED; reset to repeat");
    loop {
        core::hint::spin_loop();
    }
}
