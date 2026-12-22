#![no_std]
use core::str::FromStr;

use defmt::{error, info};
use embassy_futures::select::{self, select};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex,
    channel::{Channel, Sender},
};
use embassy_time::Timer;
use esp_hal::{Async, spi::master::SpiDma};
use heapless::String;
use rust_mqtt::Bytes;
use serde::Deserialize;
use smart_leds::{
    SmartLedsWriteAsync, brightness, gamma,
    hsv::{Hsv, hsv2rgb},
};
use ws2812_async::{Grb, Ws2812};

use crate::mqtt::{OtLedCmd, ot_led_as_json};
pub mod mqtt;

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
    let mut color = smart_leds::hsv::Hsv {
        hue: 0,
        sat: 0,
        val: 0,
    };
    let mut data = [smart_leds::hsv::hsv2rgb(color); COUNT];

    let mut i = 0;
    loop {
        (0..COUNT).into_iter().for_each(|l| {
            if l < 25 {
                color.hue = 0;
                color.sat = 255;
                color.val = 200;
            } else {
                color.hue = 100;
                color.val = 100;
                color.sat = 100;
            }
            // color.hue = hue.wrapping_add(start_hue);
            // Convert from the HSV color space (where we can easily transition from one
            // color to the other) to the RGB color space that we can then send to the LED

            data[l] = smart_leds::hsv::hsv2rgb(color);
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
        Timer::after_millis(5).await;

        if i == 100 {
            break;
        }
        i += 1;
    }

    let calibrate_channel: Channel<CriticalSectionRawMutex, usize, 10> = Channel::new();
    info!("Init LED strip is done");
    loop {
        let cmd = TO_LEDS_COMMANDS.receive().await;
        info!("cmd received {}", cmd);
        // info!("is empty {:?}", TO_LEDS_COMMANDS.is_empty());
        // info!("color {} {} {}", color.sat, color.val, color.hue);
        match cmd.value.as_str() {
            "Calibrate" => {
                fire_only_one::<50, 100>(0, &mut ws, &calibrate_channel.sender()).await;
            }
            "Next" => match calibrate_channel.try_receive() {
                Ok(current_num) => {
                    let next_num = current_num + 1;
                    if next_num == COUNT {
                        let cmd = OtLedCmd {
                            value: String::from_str("calibrate").unwrap(),
                            num: 100, //  !! suppose to be end or something
                        };
                        ot_led_as_json(cmd).await;
                        break;
                    }

                    fire_only_one::<20, 100>(next_num, &mut ws, &calibrate_channel.sender()).await;
                }
                Err(e) => {
                    error!("Next. Receive error. {:?}", e)
                }
            },
            _ => error!("Fail to receive"),
        }
    }
}

pub async fn to_led_as_cmd<'a>(cmd_message: Bytes<'a>) {
    let (cmd, _) = serde_json_core::from_slice::<ToLedCmd>(&cmd_message).unwrap();
    TO_LEDS_COMMANDS.send(cmd).await;
}

#[derive(Debug, Deserialize)]
struct ToLedCmd {
    value: String<32>,
}

impl defmt::Format for ToLedCmd {
    fn format(&self, fmt: defmt::Formatter) {
        defmt::write!(fmt, "to led {}", self.value);
    }
}

async fn fire_only_one<const BR: u8, const ST: u64>(
    the_one: usize,
    ws: &mut Ws2812<SpiDma<'_, Async>, Grb, BUF_SIZE>,
    calibrate_sender: &Sender<'_, CriticalSectionRawMutex, usize, 10>,
) {
    let mut data = [hsv2rgb(OFF_COLOR); COUNT];

    data[the_one] = hsv2rgb(ON_COLOR);

    ws.write(brightness(gamma(data.iter().cloned()), BR))
        .await
        .unwrap();
    if let Err(e) = calibrate_sender.try_send(the_one) {
        error!("Next. Send error, {:?}", e);
    }
    Timer::after_millis(5).await;

    let res = select(Timer::after_millis(ST), async {
        loop {
            ws.write(brightness(gamma(data.iter().cloned()), BR))
                .await
                .unwrap();
            Timer::after_millis(5).await;
            if !TO_LEDS_COMMANDS.is_empty() {
                break;
            }
        }
    })
    .await;

    match res {
        select::Either::First(()) => {
            // info!("send messge back to mqtt!, {:?}", next_num);
            let cmd = OtLedCmd {
                value: heapless::String::from_str("Fired").unwrap(),
                num: the_one,
            };
            ot_led_as_json(cmd).await;
        }
        select::Either::Second(()) => {
            error!("Can't happen");
        }
    }
}
