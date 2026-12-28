use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal,
};
use serde::Serialize;

static OT_LEDS_COMMANDS: Channel<CriticalSectionRawMutex, OtLedState, 3> = Channel::new();
static CALIBRATED_SIGNAL: Signal<CriticalSectionRawMutex, u8> = Signal::new();

#[derive(Debug, Serialize, defmt::Format)]
#[serde(tag = "state")]
pub enum OtLedState {
    Fired(usize),
    Calibrated, // pub value: String<32>,
}

pub async fn ot_led_as_json(cmd: OtLedState) {
    OT_LEDS_COMMANDS.send(cmd).await
}

pub async fn calibrated_signal() {
    CALIBRATED_SIGNAL.signal(1);
}
