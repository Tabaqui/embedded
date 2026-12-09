#![no_std]
use defmt::info;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::Timer;
use esp_hal::{
    Blocking,
    peripherals::{GPIO8, RMT},
    time::Rate,
};
use esp_hal_smartled::{
    RmtSmartLeds,
    color_order::{self},
};
use smart_leds::{
    RGB8, SmartLedsWrite,
    hsv::{Hsv, hsv2rgb},
};

pub mod mqtt;

static LEDS_COMMANDS: Channel<CriticalSectionRawMutex, u32, 3> = Channel::new();

const COUNT: usize = 50;
const FREQ: Rate = Rate::from_mhz(80);
type LedColor = RGB8;

const OFF_COLOR: Hsv = Hsv {
    hue: 0,
    sat: 0,
    val: 0,
};

const ON_COLOR: Hsv = Hsv {
    hue: 0,
    sat: 100,
    val: 100,
};

#[embassy_executor::task]
pub async fn init(led_pin: GPIO8<'static>, p_rmt: RMT<'static>) {
    let mut rmt_leds = {
        let rmt = esp_hal::rmt::Rmt::new(p_rmt, FREQ).expect("Failed to initialize RMT0");
        // Configure color order and timing implementation as needed.
        esp_hal_smartled::RmtSmartLeds::<
            { esp_hal_smartled::buffer_size::<LedColor>(COUNT) },
            _,
            LedColor,
            esp_hal_smartled::color_order::Grb,
        >::new_with_memsize(
            esp_hal_smartled::WS2812_TIMING.with_reset_us(50), // custom reset time
            rmt.channel0,
            led_pin,
            2,
            FREQ,
        )
        .unwrap()
    };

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

        rmt_leds
            .write(smart_leds::brightness(
                smart_leds::gamma(data.iter().cloned()),
                200,
            ))
            .unwrap();
        Timer::after_millis(5).await;

        if i == 100 {
            break;
        }
        i += 1;

        // info!("await");
    }
    info!("Init done");
    loop {
        let cmd = LEDS_COMMANDS.receive().await;
        info!("cmd received {}", cmd);
        info!("color {} {} {}", color.sat, color.val, color.hue);
        match cmd {
            0 => {
                let mut data = [smart_leds::hsv::hsv2rgb(color); COUNT];

                loop {
                    color_leds(OFF_COLOR, &mut data, &mut rmt_leds).await;
                    if !LEDS_COMMANDS.is_empty() {
                        break;
                    }
                }
            }
            1 => {
                let mut data = [smart_leds::hsv::hsv2rgb(color); COUNT];

                loop {
                    color_leds(ON_COLOR, &mut data, &mut rmt_leds).await;
                    if !LEDS_COMMANDS.is_empty() {
                        break;
                    }
                }
            }
            _ => {}
        }
        // val colorg
    }
    // for inspiration have a look at the examples at https://github.com/esp-rs/esp-hal/tree/esp-hal-v1.2.2/examples
}

pub async fn turn_off() {
    // LEDS_COMMANDS.init
    LEDS_COMMANDS.send(0).await;
}

pub async fn turn_on() {
    LEDS_COMMANDS.send(1).await;
}

async fn color_leds(
    color: Hsv,
    // count: usize,
    leds_data: &mut [LedColor; COUNT],
    rmt_leds: &mut RmtSmartLeds<
        'static,
        { esp_hal_smartled::buffer_size::<LedColor>(COUNT) },
        Blocking,
        LedColor,
        color_order::Grb,
    >,
) {
    (0..COUNT).into_iter().for_each(|l| {
        leds_data[l] = hsv2rgb(color);
    });
    rmt_leds
        .write(smart_leds::brightness(
            smart_leds::gamma(leds_data.iter().cloned()),
            10,
        ))
        .unwrap();
    Timer::after_millis(10).await;
    // // if !LEDS_COMMANDS.is_empty() {
    //     break;
    // }
}
