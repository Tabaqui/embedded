#![no_std]

use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::Timer;
use esp_hal::{Async, spi::master::SpiDma};
use rust_mqtt::Bytes;
use serde::Deserialize;
use smart_leds::{
    SmartLedsWriteAsync, brightness, gamma,
    hsv::{Hsv, hsv2rgb},
};
use ws2812_async::{Grb, Ws2812};

use crate::mqtt::{OtLedState, calibrated_signal, ot_led_as_json};
pub mod led;
pub mod message_handler;
pub mod mqtt;
pub mod mqtt2;
static TO_LEDS_COMMANDS: Channel<CriticalSectionRawMutex, ToLedCmd, 10> = Channel::new();

const COUNT: usize = 50;

const BUF_SIZE: usize = COUNT * 12 + 140;
const OFF_COLOR: Hsv = Hsv {
    hue: 0,
    sat: 0,
    val: 0,
};

const ON_COLOR: Hsv = Hsv {
    hue: 0,
    sat: 255,
    val: 255,
};

#[embassy_executor::task]
pub async fn init(spi_dma: SpiDma<'static, Async>) {
    let mut ws = Ws2812::<_, Grb, BUF_SIZE>::new(spi_dma);
    let color = Hsv {
        hue: 0,
        sat: 255,
        val: 200,
    };
    let mut data = [smart_leds::hsv::hsv2rgb(color); COUNT];

    let bluish_color = Hsv {
        hue: 100,
        val: 100,
        sat: 100,
    };
    (25..COUNT).into_iter().for_each(|l| {
        // color.hue = hue.wrapping_add(start_hue);
        // Convert from the HSV color space (where we can easily transition from one
        // color to the other) to the RGB color space that we can then send to the LED

        data[l] = smart_leds::hsv::hsv2rgb(bluish_color);
    });
    // When sending to the LED, we do a gamma correction first (see smart_leds
    // documentation for details) and then limit the brightness to 10 out of 255 so
    // that the output it's not too bright.

    ws.write(smart_leds::brightness(
        smart_leds::gamma(data.iter().cloned()),
        200,
    ))
    .await
    .unwrap();
    Timer::after_millis(1).await;
    ws.write(smart_leds::brightness(
        smart_leds::gamma(data.iter().cloned()),
        200,
    ))
    .await
    .unwrap();
    Timer::after_millis(500).await;

    let mut next_num_watcher: Option<usize> = None;
    info!("Init LED strip is done");
    loop {
        let cmd = TO_LEDS_COMMANDS.receive().await;
        info!("cmd received {}", cmd);
        match cmd {
            ToLedCmd::Calibrate => {
                info!("Came");
                fire_only_one::<50, 100>(0, &mut ws, &mut next_num_watcher).await;
            }
            ToLedCmd::Next => {
                let current_num = next_num_watcher.take().unwrap();
                warn!("took {:?}", current_num);
                let next_num = current_num + 1;
                if next_num == COUNT {
                    let cmd = OtLedState::Calibrated;
                    ot_led_as_json(cmd).await;
                    Timer::after_millis(100).await;
                    calibrated_signal().await;
                    break;
                } else {
                    fire_only_one::<20, 100>(next_num, &mut ws, &mut next_num_watcher).await;
                }
            }

            ToLedCmd::Calibrated => {
                todo!("This is for what?");
            }
        }
    }
}

pub async fn to_led_as_cmd<'a>(cmd_message: Bytes<'a>) {
    let cmd = serde_json::from_slice::<ToLedCmd>(cmd_message.as_bytes()).expect("Argh");
    TO_LEDS_COMMANDS.send(cmd).await;
}

#[derive(Debug, Deserialize, defmt::Format)]
#[serde(tag = "cmd")]
pub enum ToLedCmd {
    // value: String<32>,
    #[serde(rename = "calibrate")]
    Calibrate,
    #[serde(rename = "calibrated")]
    Calibrated,
    #[serde(rename = "next")]
    Next,
}

async fn fire_only_one<const BR: u8, const ST: u64>(
    the_one: usize,
    ws: &mut Ws2812<SpiDma<'_, Async>, Grb, BUF_SIZE>,
    next_num_wather: &mut Option<usize>,
) {
    let mut data = [hsv2rgb(OFF_COLOR); COUNT];

    data[the_one] = hsv2rgb(ON_COLOR);

    ws.write(brightness(gamma(data.iter().cloned()), BR))
        .await
        .unwrap();
    if next_num_wather.replace(the_one).is_none() {
        warn!("Hey heey heeey!")
    }
    let cmd = OtLedState::Fired(the_one);
    Timer::after_millis(5).await;
    ot_led_as_json(cmd).await;
    Timer::after_millis(100).await;

    match select(
        Timer::after_millis(100),
        TO_LEDS_COMMANDS.ready_to_receive(),
    )
    .await
    {
        Either::First(()) => {
            // Таймер честно дотикал до конца — новая команда не приходила, шлём отчёт в MQTT
            info!("Timer is done")
        }
        Either::Second(()) => {
            info!("New cmd has come")
            // В канале появилась новая команда — сразу выходим,
            // а на следующей итерации главного loop заберём её через TO_LEDS_COMMANDS.receive().await
        }
    }
}
