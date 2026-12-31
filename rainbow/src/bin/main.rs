#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use defmt::Debug2Format;
use defmt::error;
use defmt::info;
use embassy_executor::Spawner;
use embassy_net::Runner;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Timer};
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::timer::timg::TimerGroup;
use esp_println as _;
use esp_radio::wifi::{ControllerConfig, Interface, WifiController};
use rainbow::led::OtLedStatus;
use rainbow::led::ToLedCmd;
use rainbow::led_settigs::storage_task;
use rust_mqtt::buffer::AllocBuffer;
use static_cell::StaticCell;
extern crate alloc;

use esp_hal::{
    dma_rx_buffer, dma_tx_buffer,
    spi::{Mode, master::Config as SpiConfig},
    time::Rate,
};
// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

const SSID: &str = env!("SSID");
const PASSWORD: &str = env!("PASSWORD");

static A_B: StaticCell<AllocBuffer> = StaticCell::new();
static RX: StaticCell<[u8; 4096]> = StaticCell::new();
static TX: StaticCell<[u8; 4096]> = StaticCell::new();
static TO_LED_CHANNEL: Channel<CriticalSectionRawMutex, ToLedCmd, 3> = Channel::new();
static OT_LED_CHANNEL: Channel<CriticalSectionRawMutex, OtLedStatus, 3> = Channel::new();
// static TO_LED_SENDER: StaticCell<Sender<CriticalSectionRawMutex, ToLedCmd, 3>> = StaticCell::new();

// When you are okay with using a nightly compiler it's better to use https://docs.rs/static_cell/2.1.0/static_cell/macro.make_static.html
macro_rules! mk_static {
    ($t:ty,$val:expr) => {{
        static STATIC_CELL: static_cell::StaticCell<$t> = static_cell::StaticCell::new();
        #[deny(unused_attributes)]
        let x = STATIC_CELL.uninit().write($val);
        x
    }};
}

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    // generator version: 2.0.0
    // generator parameters: -o esp32c3 -o unstable-hal -o embassy -o alloc -o wifi -o defmt -o esp-backtrace
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    let w_t_r = storage_task(peripherals.FLASH);
    match w_t_r {
        Ok(token) => {
            info!(" WT token. {:?}", token.id());
            spawner.spawn(token);
        }
        Err(e) => {
            error!("WTE {:?}", Debug2Format(&e));
        }
    }

    let led_pin = peripherals.GPIO8;

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 66320);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0, peripherals.FROM_CPU_INTR0);

    info!("Embassy initialized!");

    let dma_rx_buf = dma_rx_buffer!(4).unwrap();
    let dma_tx_buf = dma_tx_buffer!(1024).unwrap();

    let spi = esp_hal::spi::master::Spi::new(
        peripherals.SPI2,
        SpiConfig::default()
            .with_frequency(Rate::from_mhz(3))
            .with_mode(Mode::_0),
    )
    .unwrap()
    .with_mosi(led_pin)
    .with_dma(peripherals.DMA_CH0)
    .with_buffers(dma_rx_buf, dma_tx_buf)
    .into_async(); // <-- переводим SpiDmaBus в async-режим

    let station_config = esp_radio::wifi::Config::Station(
        esp_radio::wifi::sta::StationConfig::default()
            .with_ssid(SSID.try_into().unwrap())
            .with_authentication(esp_radio::wifi::AuthenticationMethodConfig::Wpa2Personal(
                PASSWORD.try_into().unwrap(),
            )),
    );

    let mut _wifi_controller = esp_radio::wifi::WifiController::new(
        peripherals.WIFI,
        ControllerConfig::default().with_initial_config(station_config),
    )
    .expect("Failed to initialize Wi-Fi controller");

    let wifi_interface = esp_radio::wifi::Interface::station();

    let dhcp_config = embassy_net::Config::dhcpv4(Default::default());
    let rng = esp_hal::rng::Rng::new();
    let seed = (rng.random() as u64) << 32 | rng.random() as u64;

    let (stack, runner) = embassy_net::new(
        wifi_interface,
        dhcp_config,
        mk_static!(
            embassy_net::StackResources<3>,
            embassy_net::StackResources::<3>::new()
        ),
        seed,
    );

    info!("Scan");
    let scan_config = esp_radio::wifi::scan::ScanConfig::default().with_max(10);
    let result = _wifi_controller.scan_async(&scan_config).await.unwrap();
    for ap in result {
        info!("{:?}", ap);
    }
    // TODO: Spawn some tasks
    // let _ = spawner;

    spawner.spawn(connection(_wifi_controller).unwrap());
    spawner.spawn(net_task(runner).unwrap());
    info!("Waiting for config is up");
    stack.wait_config_up().await;
    if let Some(config) = stack.config_v4() {
        info!("Got IP: {}", config.address);
    }
    let a_b = A_B.init(AllocBuffer);
    let rx_b = RX.init([0u8; 4096]);
    let tx_b = TX.init([0u8; 4096]);
    spawner.spawn(
        rainbow::mqtt::mqtt_task(
            stack,
            rx_b,
            tx_b,
            a_b,
            TO_LED_CHANNEL.sender(),
            OT_LED_CHANNEL.receiver(),
        )
        .unwrap(),
    );

    spawner.spawn(
        rainbow::led::led_strip_task(spi, OT_LED_CHANNEL.sender(), TO_LED_CHANNEL.receiver())
            .unwrap(),
    );

    loop {
        Timer::after_millis(10).await;
        // info!("Hit!");
    }
}

#[embassy_executor::task]
async fn connection(mut controller: WifiController<'static>) {
    info!("start connection task");

    loop {
        info!("About to connect...");

        match controller.connect_async().await {
            Ok(info) => {
                info!("Wifi connected to {:?}", info);

                // wait until we're no longer connected
                let info = controller.wait_for_disconnect_async().await.ok();
                info!("Disconnected: {:?}", info);
            }
            Err(e) => {
                error!("Failed to connect to wifi: {:?}", e);
            }
        }

        Timer::after(Duration::from_millis(5000)).await
    }
}

#[embassy_executor::task]
async fn net_task(mut runner: Runner<'static, Interface>) {
    runner.run().await
}
