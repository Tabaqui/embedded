use defmt::info;
use embassy_futures::select::{Either, select};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex,
    channel::{Receiver, Sender},
};
use embassy_time::Timer;
use esp_hal::{Async, spi::master::SpiDma};
use serde::{Deserialize, Serialize};
use smart_leds::{
    SmartLedsWriteAsync,
    hsv::{Hsv, hsv2rgb},
};
use ws2812_async::{Grb, Ws2812};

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

struct LedStripDriver<'d> {
    ws: Ws2812<SpiDma<'d, Async>, Grb, BUF_SIZE>,
    next_num_watcher: Option<usize>,
}

impl<'d> LedStripDriver<'d> {
    fn new(spi_dma: SpiDma<'d, Async>) -> Self {
        LedStripDriver {
            ws: Ws2812::<_, _, _>::new(spi_dma),
            next_num_watcher: Some(0),
        }
    }

    async fn init_led(&mut self) {
        let red_color = Hsv {
            hue: 0,
            sat: 255,
            val: 200,
        };
        let mut data = [smart_leds::hsv::hsv2rgb(red_color); COUNT];

        let bluish_color = Hsv {
            hue: 100,
            val: 100,
            sat: 100,
        };
        (25..COUNT).into_iter().for_each(|l| {
            data[l] = smart_leds::hsv::hsv2rgb(bluish_color);
        });

        self.ws
            .write(smart_leds::brightness(
                smart_leds::gamma(data.iter().cloned()),
                200,
            ))
            .await
            .unwrap();
        Timer::after_millis(1).await;
        self.ws
            .write(smart_leds::brightness(
                smart_leds::gamma(data.iter().cloned()),
                200,
            ))
            .await
            .unwrap();
        Timer::after_millis(500).await;
    }

    async fn fire_next_led<F>(&mut self, brightness: u8, mut on_fire: F)
    where
        F: FnMut(OtLedStatus),
    {
        let mut data = [hsv2rgb(OFF_COLOR); COUNT];
        let the_one = self
            .next_num_watcher
            .replace(self.next_num_watcher.expect("Ipossibru") + 1)
            .expect("Ipossibru");

        data[the_one] = hsv2rgb(ON_COLOR);

        self.ws
            .write(smart_leds::brightness(
                smart_leds::gamma(data.iter().cloned()),
                brightness,
            ))
            .await
            .unwrap();
        let status = OtLedStatus::Fired { num: the_one };
        Timer::after_millis(5).await;

        on_fire(status);
        Timer::after_millis(100).await;
    }
}

#[derive(Debug, Serialize, defmt::Format, Clone, Copy)]
#[serde(tag = "state")]
pub enum OtLedStatus {
    Fired { num: usize },
    Calibrated,
}

#[embassy_executor::task]
pub async fn led_strip_task(
    spi_dma: SpiDma<'static, Async>,
    ot_led_sender: Sender<'static, CriticalSectionRawMutex, OtLedStatus, 3>,
    to_led_receiver: Receiver<'static, CriticalSectionRawMutex, ToLedCmd, 3>,
) {
    let mut led_strp_driver = LedStripDriver::new(spi_dma);
    led_strp_driver.init_led().await;
    loop {
        match to_led_receiver.receive().await {
            ToLedCmd::Calibrate => {
                info!("Came");

                led_strp_driver
                    .fire_next_led(50, |s| ot_led_sender.try_send(s).expect("Ot led send. 1"))
                    .await;
                match select(Timer::after_millis(100), to_led_receiver.ready_to_receive()).await {
                    Either::First(()) => {
                        info!("Timer is done")
                    }
                    Either::Second(()) => {
                        info!("New cmd has come")
                    }
                }
            }
            ToLedCmd::Next => {
                info!("Came");

                led_strp_driver
                    .fire_next_led(50, |s| ot_led_sender.try_send(s).expect("Ot led send. 2"))
                    .await;
                match select(Timer::after_millis(100), to_led_receiver.ready_to_receive()).await {
                    Either::First(()) => {
                        info!("Timer is done")
                    }
                    Either::Second(()) => {
                        info!("New cmd has come")
                    }
                }
            }
        }
    }
}
#[derive(Deserialize, Debug, defmt::Format)]
#[serde(tag = "cmd")]
pub enum ToLedCmd {
    Calibrate,
    Next,
}
