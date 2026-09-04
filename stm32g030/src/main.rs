#![no_main]
#![no_std]


use defmt::*;

use embassy_stm32::gpio::{Input, OutputType, Pull};
use embassy_stm32::time::khz;
use defmt_rtt as _;
use panic_probe as _;
use embassy_executor::Spawner;
use embassy_time::Timer;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_stm32::exti::ExtiInput;


#[embassy_executor::main]
async fn main(_spawner: Spawner) {


    let p = embassy_stm32::init(Default::default());
    info!("Hello World!");

    let mut a  = 1;
    let led_pin = PwmPin::new(p.PA8, OutputType::PushPull);
    let mut pwm = SimplePwm::new(p.TIM1, Some(led_pin), None, None, None, khz(40), Default::default());
    pwm.ch1().set_duty_cycle_fraction(a, 16);
    pwm.ch1().enable();


    let mut btn_pin = ExtiInput::new(p.PA4, p.EXTI4, Pull::None);

    
    let step: u16 = 1;
    let mut max_a: bool = false;
    loop {
        Timer::after_millis(80).await;
        if max_a == true {
            a = a - step;
        } else {
            a = a + step;
        }
        if a == 16 {
            max_a = true;
        }
    
        if a == 0 {
            max_a = false;
        }
        pwm.ch1().set_duty_cycle_fraction(a, 16);
        if a == 0 {
            Timer::after_millis(200).await;
        }
        btn_pin.wait_for_falling_edge().await;
        info!("By!");
    }

}


