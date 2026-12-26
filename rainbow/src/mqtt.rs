use crate::to_led_as_cmd;
use core::{net::Ipv4Addr, num::NonZero};
use defmt::{error, info, warn};
use embassy_futures::select::{self, select3};
use embassy_net::{IpEndpoint, Stack, tcp::TcpSocket};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal,
};
use rust_mqtt::{
    Bytes,
    buffer::AllocBuffer,
    client::{
        Client,
        event::{Event, Suback},
        options::{
            ConnectOptions, PublicationOptions, RetainHandling, SubscriptionOptions, TopicReference,
        },
    },
    config::SessionExpiryInterval,
    types::{MqttString, TopicFilter, TopicName, VarByteInt},
};
use serde::Serialize;

static OT_LEDS_COMMANDS: Channel<CriticalSectionRawMutex, OtLedState, 3> = Channel::new();
static CALIBRATED_SIGNAL: Signal<CriticalSectionRawMutex, u8> = Signal::new();

#[embassy_executor::task]
pub async fn mqtt_task(
    stack: Stack<'static>,
    allc_buf: &'static mut AllocBuffer,
    rx_buffer: &'static mut [u8; 4096],
    tx_buffer: &'static mut [u8; 4096],
) {
    let mut client: Client<'_, '_, TcpSocket<'static>, AllocBuffer, 10, 10, 10, 10, 10, 10, 10> =
        Client::new(allc_buf);
    let mut transport = TcpSocket::new(stack, rx_buffer, tx_buffer); // Any Read/Write implementation (TCP, TLS, ...)S
    let ip = embassy_net::IpAddress::Ipv4(Ipv4Addr::new(192, 168, 1, 1));
    let addr = IpEndpoint::new(ip, 1883);
    let s_c = transport.connect(addr).await;
    match s_c {
        Ok(_) => {
            info!("Socket connected!")
        }
        Err(e) => {
            error!("{:?}", e);
        }
    }
    let connect_options = ConnectOptions::new()
        .clean_start()
        .session_expiry_interval(SessionExpiryInterval::NeverEnd);

    let conn = client
        .connect(
            transport,
            &connect_options,
            Some(MqttString::from_str("rust-mqtt-demo").unwrap()),
        )
        .await;

    match conn {
        Ok(connected) => {
            info!("Connected to MQTT broker {:?}", connected);
        }
        Err(e) => {
            error!("MQTT connect failed: {:?}", e);
        }
    }

    let mut sub_options = SubscriptionOptions::new()
        .retain_handling(RetainHandling::SendIfNotSubscribedBefore)
        .retain_as_published()
        .exactly_once();

    if client.server_config().subscription_identifiers_supported {
        sub_options.subscription_identifier = Some(VarByteInt::from(42u16));
    }

    let to_el_string = MqttString::from_str("to_el").unwrap();
    let ot_el_string = MqttString::from_str("ot_el").unwrap();
    let to_el_filter = TopicFilter::new(to_el_string.as_borrowed()).unwrap();
    let ot_el_name = TopicName::new(ot_el_string.as_borrowed()).unwrap();

    match client
        .subscribe(to_el_filter.as_borrowed(), &sub_options)
        .await
    {
        Ok(_) => info!("Sent Subscribe"),
        Err(_) => {
            error!("Failed to subscribe:");
            return;
        }
    }

    let pub_options = PublicationOptions::new(TopicReference::Mapping(
        ot_el_name.as_borrowed(),
        NonZero::new(1).unwrap(),
    ))
    .exactly_once();

    loop {
        match select3(
            OT_LEDS_COMMANDS.receive(),
            client.poll(),
            CALIBRATED_SIGNAL.wait(),
        )
        .await
        {
            select::Either3::First(cmd) => {
                let json_string = serde_json_core::to_string::<OtLedState, 64>(&cmd).unwrap();
                info!("Json has been made");
                match client
                    .publish(&pub_options, Bytes::from(json_string.as_bytes()))
                    .await
                {
                    Ok(_) => {}
                    Err(e) => {
                        error!("Failed to publish {}", e);
                    }
                }
            }
            select::Either3::Second(event) => match event {
                Ok(Event::Suback(Suback {
                    packet_identifier: _,
                    reason_string: _,
                    user_properties: _,
                    reason_code,
                })) => {
                    info!("Subscribed with reason code: {:?}", reason_code);
                }
                Ok(Event::Publish(e)) => {
                    let cmd_message = e.message;
                    info!("msg {:?}", cmd_message);
                    to_led_as_cmd(cmd_message).await;
                }
                Ok(Event::PublishAcknowledged(_)) => {
                    warn!("Published")
                }
                Err(e) => {
                    error!("Failed to receive from mqtt, {}", e);
                }
                Ok(_) => {
                    // error!("Expected other event: {:?}", e);
                    // return;
                }
            },
            select::Either3::Third(_) => {
                warn!("Done trying");
                break;
            }
        }
    }
}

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
