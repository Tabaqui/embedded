#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use defmt::info;
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::dma::aligned::DmaAlignedMut;
use esp_hal::time::{Duration, Instant};
use esp_hal::{
    dma::{DmaRxBuf, DmaTxBuf},
    dma_buffers,
    spi::{
        Mode,
        master::{Config as SpiConfig, Spi},
    },
    time::Rate,
};
use esp_hal::{dma_rx_buffer, dma_tx_buffer, main};
use esp_println as _;
use smart_leds::{RGB8, SmartLedsWrite};
use ws2812_spi::prerendered::Ws2812;

// Allocate DMA buffers (12 SPI bytes per LED + ~140 bytes reset padding)
const NUM_LEDS: usize = 30;
const BUF_SIZE: usize = NUM_LEDS * 12 + 140;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    // generator version: 2.0.0
    // generator parameters: -o esp32c3 -o defmt -o esp-backtrace -o neovim-rustaceanvim

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    let dma_rx_buf = dma_rx_buffer!(4).unwrap();
    let dma_tx_buf = dma_tx_buffer!(1024).unwrap(); // Route SPI2 MOSI to your existing WS2812 data GPIO (e.g., GPIO4)
    let spi = Spi::new(
        peripherals.SPI2,
        SpiConfig::default()
            .with_frequency(Rate::from_mhz(3))
            .with_mode(Mode::_0),
    )
    .unwrap()
    .with_mosi(peripherals.GPIO8)
    .with_dma(peripherals.DMA_CH0)
    .with_buffers(dma_rx_buf, dma_tx_buf);

    // Prerendered buffer sends the entire frame in one DMA burst
    let mut render_buf = [0u8; BUF_SIZE];
    let mut ws = Ws2812::new(spi, &mut render_buf);

    let pixels = [RGB8::new(10, 0, 20); NUM_LEDS];

    loop {
        info!("Hello world!");

        ws.write(pixels.iter().cloned()).unwrap();
        let delay_start = Instant::now();
        while delay_start.elapsed() < Duration::from_millis(500) {}
    }

    // for inspiration have a look at the examples at https://github.com/esp-rs/esp-hal/tree/esp-hal-v1.2.2/examples
}
