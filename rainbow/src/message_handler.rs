use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use rust_mqtt::Bytes;

use crate::ToLedCmd;

static TO_LEDS_COMMANDS: Channel<CriticalSectionRawMutex, ToLedCmd, 10> = Channel::new();

pub async fn send_decoded(msg: Bytes<'_>) {
    let (cmd, _) = serde_json_core::from_slice::<ToLedCmd>(msg.as_bytes()).expect("Argh");
    TO_LEDS_COMMANDS.try_send(cmd).expect("Send to leds error");
}
