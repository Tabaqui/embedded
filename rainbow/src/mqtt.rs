use core::{net::Ipv4Addr, num::NonZero};

use defmt::{Debug2Format, error, info};
use embassy_futures::select::{Either, select};
use embassy_net::{
    IpEndpoint, Stack,
    tcp::{ConnectError, TcpSocket},
};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex,
    channel::{Receiver, Sender},
};
use rust_mqtt::{
    Bytes,
    buffer::AllocBuffer,
    client::{
        Client, MqttError,
        event::Event,
        options::{
            ConnectOptions, PublicationOptions, RetainHandling, SubscriptionOptions, TopicReference,
        },
    },
    config::SessionExpiryInterval,
    types::{MqttString, TopicFilter, TopicName, VarByteInt},
};

use crate::led::{OtLedStatus, ToLedCmd};

#[derive(Debug)]
struct MqttClient<'a> {
    client: Client<'a, 'a, TcpSocket<'a>, AllocBuffer, 3, 3, 3, 3, 3, 3, 3>,
}

impl<'a> MqttClient<'a> {
    fn new(buffer: &'a mut AllocBuffer) -> Self {
        let c = Client::new(buffer);
        Self { client: c }
    }

    async fn connect(
        &mut self,
        stack: Stack<'static>,
        rx_buffer: &'static mut [u8; 4096],
        tx_buffer: &'static mut [u8; 4096],
    ) -> Result<(), Error> {
        let mut transport = TcpSocket::new(stack, rx_buffer, tx_buffer); // Any Read/Write implementation (TCP, TLS, ...)S
        let ip = embassy_net::IpAddress::Ipv4(Ipv4Addr::new(192, 168, 1, 1));
        let addr = IpEndpoint::new(ip, 1883);
        transport.connect(addr).await?;
        let connect_options = ConnectOptions::new()
            .clean_start()
            .session_expiry_interval(SessionExpiryInterval::NeverEnd);

        self.client
            .connect(
                transport,
                &connect_options,
                Some(MqttString::from_str("rust-mqtt-demo").unwrap()),
            )
            .await
            .map(|_| ())?;

        Ok(())
    }

    async fn subscrbe_to_el(&mut self) -> Result<(), Error> {
        let mut sub_options = SubscriptionOptions::new()
            .retain_handling(RetainHandling::SendIfNotSubscribedBefore)
            .retain_as_published()
            .exactly_once();

        if self
            .client
            .server_config()
            .subscription_identifiers_supported
        {
            sub_options.subscription_identifier = Some(VarByteInt::from(42u16));
        }

        let to_el_string = MqttString::from_str("to_el").unwrap();
        let to_el_filter = TopicFilter::new(to_el_string.as_borrowed()).unwrap();
        self.client
            .subscribe(to_el_filter.as_borrowed(), &sub_options)
            .await
            .map_err(|e| {
                defmt::error!("Subscribe error. {:?}", Debug2Format(&e));
                Error::Operation
            })?;

        Ok(())
    }

    async fn publish_ot_el(&mut self, json_bytes: Bytes<'_>) -> Result<(), Error> {
        let ot_el_string = MqttString::from_str("ot_el").unwrap();
        let ot_el_name = TopicName::new(ot_el_string.as_borrowed()).unwrap();
        let pub_options = PublicationOptions::new(TopicReference::Mapping(
            ot_el_name.as_borrowed(),
            NonZero::new(1).unwrap(),
        ))
        .exactly_once();
        self.client
            .publish(&pub_options, json_bytes)
            // .publish(&pub_options, Bytes::from(json_string.as_bytes()))
            .await
            .map_err(|e| {
                defmt::error!("Publish error. {:?}", Debug2Format(&e));
                Error::Operation
            })?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    TransportConnect(ConnectError),
    MqttConnect,
    Operation,
}

impl From<ConnectError> for Error {
    fn from(err: ConnectError) -> Self {
        Error::TransportConnect(err)
    }
}

impl<'a> From<MqttError<'a, 3>> for Error {
    fn from(err: MqttError<'a, 3>) -> Self {
        Error::MqttConnect
    }
}

impl<'a> From<MqttError<'a, 0>> for Error {
    fn from(err: MqttError<'a, 0>) -> Self {
        Error::Operation
    }
}

#[embassy_executor::task]
pub async fn mqtt_task(
    stack: Stack<'static>,
    rx_buffer: &'static mut [u8; 4096],
    tx_buffer: &'static mut [u8; 4096],
    alloc_buff: &'static mut AllocBuffer,
    to_led: Sender<'static, CriticalSectionRawMutex, ToLedCmd, 3>,
    ot_led: Receiver<'static, CriticalSectionRawMutex, OtLedStatus, 3>,
) {
    let mut client = MqttClient::new(alloc_buff);

    client.connect(stack, rx_buffer, tx_buffer).await.unwrap();

    client.subscrbe_to_el().await.unwrap();
    info!("Subscribed");
    loop {
        match select(client.client.poll(), ot_led.receive()).await {
            Either::First(mqtt) => match mqtt {
                Ok(Event::Publish(e)) => {
                    match serde_json::from_slice::<ToLedCmd>(e.message.as_bytes()) {
                        Ok(cmd) => to_led.send(cmd).await,
                        Err(e) => error!("Parse to led error {:?}", Debug2Format(&e)),
                    }
                }
                Ok(event) => info!("Other event. {:?}", Debug2Format(&event)),
                Err(_) => error!("Mqtt poll error"),
            },
            Either::Second(status) => match serde_json::to_string::<OtLedStatus>(&status) {
                Ok(json_status) => {
                    client
                        .publish_ot_el(Bytes::from(json_status.as_bytes()))
                        .await
                        .expect("Publish ot el.");
                }
                Err(e) => {
                    error!("Json status. {:?}", Debug2Format(&e))
                }
            },
        }
    }
}
