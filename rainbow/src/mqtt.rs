use core::cell::RefCell;
use core::fmt::write;
use core::net::Ipv4Addr;
use core::num::{NonZero, NonZeroU16, NonZeroU32};

// use alloc::vec::Vec;
use core::result::Result::*;
use critical_section::Mutex;
use defmt::{error, info, warn};
use embassy_executor::task;
use embassy_net::{Stack, tcp::TcpSocket};
use embassy_sync::blocking_mutex::raw::{CriticalSectionRawMutex, NoopRawMutex};
use embassy_sync::channel::{Channel, Receiver, Sender};
use embassy_time::{Duration, Timer};
use rust_mqtt::buffer::AllocBuffer;
use rust_mqtt::client::event::{Puback, Publish};
use rust_mqtt::client::options::TopicReference;
use rust_mqtt::config::ClientConfig;
use rust_mqtt::types::{MqttStringPair, TopicFilter};

// use crate::led::{self, Light, Ready};

use rust_mqtt::Bytes;
use rust_mqtt::{
    // buffer::BumpBuffer,
    client::{
        Client, MqttError,
        event::{Event, Suback},
        options::{
            ConnectOptions, DisconnectOptions, PublicationOptions, RetainHandling,
            SubscriptionOptions, WillOptions,
        },
    },
    config::{KeepAlive, SessionExpiryInterval},
    types::{MqttBinary, MqttString, QoS, TopicName},
};
use serde::Deserialize;
use smoltcp::socket;
use static_cell::StaticCell;

use {esp_backtrace as _, esp_println as _};

const REMOTE_ENDPOINT: (Ipv4Addr, u16) = (Ipv4Addr::new(192, 168, 1, 1), 1883);

// static buffer: AllocBuffer = AllocBuffer;
#[embassy_executor::task]
pub async fn mqtt_task(stack: Stack<'static>, buf: &'static mut AllocBuffer) {
    let mut rx_buffer = [0; 4096];
    let mut tx_buffer = [0; 4096];
    let mut socket = TcpSocket::new(stack, &mut rx_buffer, &mut tx_buffer);
    connet_tcp_async(&mut socket).await;

    // let mut buffer = AllocBuffer;
    let mut client: Client<'static, 'static, TcpSocket, AllocBuffer, 1, 1, 1, 1, 1, 1, 1> =
        Client::new(buf);
    let connect_options = ConnectOptions::new()
        .clean_start()
        .session_expiry_interval(SessionExpiryInterval::NeverEnd);
    // .user_name(MqttString::from_str("user").unwrap())
    // .password(MqttBinary::from_slice(b"pass").unwrap());
    //
    let conn = client
        .connect(
            socket,
            &connect_options,
            Some(MqttString::from_str("rust-mqtt-demo").unwrap()),
        )
        .await;

    match conn {
        Ok(c) => {
            info!("U'r connected");

            // info!("{}", c.user_properties);
        }
        Err(e) => {
            info!("U'r failed");
        }
    }

    let topic_string = MqttString::from_str("el").unwrap();
    let topic_filter = TopicFilter::new(topic_string.as_borrowed()).unwrap();
    let topic_name = TopicName::new(topic_string.as_borrowed()).unwrap();

    let pack_id = client
        .publish(
            &PublicationOptions::new(TopicReference::Name(topic_name.as_borrowed())).exactly_once(),
            "ping".into(),
        )
        .await
        .unwrap()
        .unwrap();
    // let pid = pack_id.get();
    // info!("Pid {}", pid);
    info!("Good to go");

    client
        .subscribe(
            topic_filter.as_borrowed(),
            &SubscriptionOptions::new().exactly_once(),
        )
        .await
        .unwrap();
    // Timer::after_secs(1).await;
    info!("loop");

    loop {
        match client.poll().await {
            Ok(Event::PublishComplete(Puback {
                ack_mode: _,
                packet_identifier,
                reason_code: _,
                reason_string: _,
                user_properties: _,
            })) => {
                info!("Pub checked");
            }
            Ok(Event::Publish(e)) => {
                let e_msg = core::str::from_utf8(e.message.as_bytes());
                info!("Epu {}", e_msg);
                match serde_json_core::from_slice::<CommandMsg>(e.message.as_bytes()) {
                    Ok((msg, _used_bytes)) => match msg.cmd {
                        Cmd::On => {
                            info!("Vkl");
                        }
                        Cmd::Off => {
                            info!("VbIkl");
                        }
                    },
                    Err(err) => {
                        warn!("JSON parse error");
                    }
                }
            }
            Ok(e) => {
                info!("  00  Received Event");
                // match e {
                //     Event::Pingresp => info!("Event Pi"),
                //     Event::Publish(publish) => info!("Event Pu HANDLED"),
                //     Event::Suback(suback) => info!("Event Su"),
                //     Event::Unsuback(suback) => info!("Event Unsu"),
                //     Event::PublishRejected(pubrej) => info!("Event Pure"),
                //     Event::PublishAborted(pubrej) => info!("Event Puab"),
                //     Event::PublishAcknowledged(puback) => info!("Event Puac"),
                //     Event::PublishReceived(puback) => info!("Event Purec"),
                //     Event::PublishReleased(puback) => info!("Event Purel"),
                //     Event::PublishComplete(puback) => info!("Event Puco HANDLED"),
                //     Event::Ignored => info!("Event"),
                //     Event::Duplicate(publish) => info!("Event"),
                //     Event::Auth(auth) => info!("Event"),
                // }
            }
            Err(e) => {
                error!("Failed to poll");
                return;
            }
        }
    }

    // match client.discognnect(&DisconnectOptions::new()).await {
    //     Ok(_n) => {
    //         // For a correct TCP disconnection, one should make sure the underlying TCP socket
    //         // sends a FIN segment. However I could not get the tokio::TcpStream to behave that
    //         // way, so we just do nothing here. It's fine for MQTT operability realistically,
    //         // but for clean usage, the TCP should be closed properly.
    //
    //         info!("Disconnected from server")
    //     }
    //     Err(e) => {
    //         error!("Failed to disconnect from server: {e:?}");
    //     }
    // }
}
// async fn wait_ip(stack: Stack<'static>, led_status_channel: &Channel<NoopRawMutex, Ready, 3>) {
//     loop {
//         if stack.is_config_up() {
//             break;
//         }
//         info!("waiting for the stack to get ready");
//         let got_ip = Ready::ip();
//
//         led_status_channel.send(got_ip).await;
//         Timer::after(Duration::from_secs(10)).await;
//     }
// }

async fn connet_tcp_async<'a>(
    socket: &mut TcpSocket<'a>,
    // led_status_channel: &Channel<NoopRawMutex, Ready, 3>,
) {
    info!("connecting...");
    loop {
        let r = socket.connect(REMOTE_ENDPOINT).await;
        if let Err(e) = r {
            error!("connect error: {:?}", e);
            Timer::after(Duration::from_secs(5)).await;
        } else {
            info!("TCP connected!");
            // let got_tcp = Ready::tcp();

            // led_status_channel.send(got_tcp).await;
            return;
        }
    }
}

// async fn mqtt_connect_async<'a>(
//     socket: TcpSocket<'a>,
//     client: &mut MyMqttClient<'a>,
//     o: &ConnectOptions<'a>,
// ) {
//     let c_info = client
//         .connect(
//             socket,
//             o,
//             Some(MqttString::try_from("rust-mqtt-demo-client").unwrap()),
//         )
//         .await;
//
//     match c_info {
//         Ok(_) => info!("Mqtt connected"),
//         Err(_) => {
//             error!("Mqtt not connected");
//         }
//     };
// }
//
// async fn subscribe_n_cofirm_async<'a>(
//     topic: TopicName<'a>,
//     client: &mut MyMqttClient<'a>,
//     l_sen: &'static Sender<'static, NoopRawMutex, Light, 3>,
// ) {
//     let sub_options = SubscriptionOptions {
//         retain_handling: RetainHandling::AlwaysSend,
//         retain_as_published: false,
//         no_local: false,
//         qos: QoS::AtMostOnce,
//     };
//
//     let sub_id = match client.subscribe(topic.into(), sub_options).await {
//         Ok(id) => {
//             info!("Sent Subscribe");
//             id
//         }
//         Err(e) => {
//             error!("Failed to subscribe: {:?}", e);
//             return;
//         }
//     };
//
//     loop {
//         info!("poll");
//         match client.poll().await {
//             Ok(Event::Suback(Suback {
//                 packet_identifier,
//                 reason_code,
//             })) => {
//                 info!(
//                     "Subscribed with reason code {:?} with id: {:?}",
//                     reason_code, packet_identifier
//                 );
//                 // break;
//             }
//             Ok(Event::Publish(Publish {
//                 identified_qos,
//                 dup,
//                 retain,
//                 topic,
//                 message,
//             })) => {
//                 warn!("Event after subscribing: {:?}", identified_qos);
//                 let msg = minicbor::decode::<Light>(&message);
//                 info!("{:?}", message);
//                 if let Ok(l) = msg {
//                     l_sen.send(l).await;
//                     error!(">>");
//                     Timer::after(Duration::from_millis(20)).await;
//                 }
//             }
//             Ok(e) => {
//                 warn!("Expected Suback but received event {:?}", e);
//             }
//             Err(e) => {
//                 error!("Failed to receive Suback {:?}", e);
//                 break;
//             }
//         }
//     }
// }
//
// async fn publish_n_confirm_async<'a>(
//     l_rec: &Receiver<'a, NoopRawMutex, Light, 3>,
//     topic: TopicName<'a>,
//     client: &mut MyMqttClient<'a>,
// ) {
//     let pub_options = PublicationOptions {
//         retain: false,
//         topic,
//         qos: QoS::ExactlyOnce,
//     };
//
//     let mut buffer = [0u8; 32];
//     let mut current_light_num = 0;
//
//     loop {
//         let message = l_rec.receive().await;
//         info!("received {:?}", message);
//
//         minicbor::encode(&message, buffer.as_mut()).unwrap();
//         info!("Encoded! {}", Bytes::from(buffer.as_mut()));
//
//         match client
//             // .publish(&pub_options, Bytes::from(vzed.deref()))
//             .publish(&pub_options, Bytes::from(buffer.as_mut()))
//             .await
//         {
//             Ok(i) => {
//                 info!("Published message with packet identifier {}", i);
//                 i
//             }
//             Err(e) => {
//                 error!("Failed to send Publish {:?}", e);
//                 return;
//             }
//         };
//
//         loop {
//             match client.poll().await {
//                 Ok(Event::PublishComplete(_)) => {
//                     info!("Publish complete");
//                     break;
//                 }
//                 Ok(e) => warn!("Received event {:?}", e),
//                 Err(e) => {
//                     error!("Failed to poll!: {:?}", e);
//                     Timer::after(Duration::from_secs(1)).await;
//                     return;
//                 }
//             }
//         }
//         current_light_num += 1;
//         Timer::after(Duration::from_micros(100)).await;
//         if current_light_num > 2 {
//             break;
//         }
//     }
// }
//
// async fn poll_async<'a>(
//     client: &mut MyMqttClient<'a>,
//     l_sen: &'static Sender<'static, NoopRawMutex, Light, 3>,
// ) -> Result<(), MqttError<'a>> {
//     match client.poll().await {
//         Ok(e) => {
//             info!("Received Event {:?}", e);
//             if let Event::Publish(publish) = e {
//                 let res = minicbor::decode::<Light>(&publish.message);
//                 match res {
//                     Ok(light) => l_sen.send(light).await,
//                     Err(_) => todo!(),
//                 }
//                 todo!()
//             }
//         }
//         Err(e) => {
//             error!("Failed to poll!!: {:?}", e);
//             if !e.is_recoverable() {
//                 error!("Err is not recoverable");
//                 Timer::after(Duration::from_secs(1)).await;
//                 return Err(e);
//             }
//         }
//     }
//
//     Timer::after(Duration::from_millis(100)).await;
//     Ok(())
// }
//
// async fn disconnect_gracefully_async<'a>(client: &mut MyMqttClient<'a>) {
//     match client
//         // .disconnect(&DisconnectOptions {
//         //     publish_will: false,
//         //     session_expiry_interval: None,
//         // })
//         .disconnect(&DisconnectOptions {
//             reason_code: rust_mqtt::types::ReasonCode::Success,
//             session_expiry_interval: Some(SessionExpiryInterval::EndOnDisconnect),
//             reason_string: Some(MqttString::from_str("I'm leaving").unwrap()),
//         })
//         .await
//     {
//         Ok(_) => info!("Disconnected from server"),
//         Err(e) => {
//             error!("Failed to disconnect from server: {:?}", e);
//         }
//     }
#[derive(Deserialize, Debug, defmt::Format, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Cmd {
    On,
    Off,
}

#[derive(Deserialize, Debug, defmt::Format)]
struct CommandMsg {
    cmd: Cmd,
}
