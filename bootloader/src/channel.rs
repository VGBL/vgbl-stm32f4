use commkit::{Instant, MessageBuffer, MessageChannel, Received, TransportChannelError};
use commkit_hal_stm32f4xx::Shutdown;
use commkit_link_uart::{TrackedUart, UartPacket};
use commkit_tp_cobs::{CobsChannel, CobsConfig, CobsError};
use vgbl::diagnostics::DiagnosticChannel;

pub struct UartChannel<L, TX: MessageBuffer, RX: MessageBuffer, const P: usize = 16>(
    CobsChannel<L, TX, RX, P>,
);

impl<L, TX: MessageBuffer, RX: MessageBuffer, const P: usize> UartChannel<L, TX, RX, P>
where
    L: TrackedUart<Packet = UartPacket<P>>,
{
    pub fn new(link: L, tx: TX, rx: RX, config: CobsConfig) -> Result<Self, CobsError> {
        CobsChannel::new(link, tx, rx, config).map(Self)
    }

    pub fn tx_idle(&self) -> bool {
        self.0.tx_idle()
    }
}

impl<L, TX: MessageBuffer, RX: MessageBuffer, const P: usize> MessageChannel
    for UartChannel<L, TX, RX, P>
where
    L: TrackedUart<Packet = UartPacket<P>>,
{
    type RxMetadata = ();
    type TxMetadata = ();
    type Error = TransportChannelError<CobsError>;

    fn poll_receive(&mut self, buffer: &mut [u8]) -> Result<Option<Received<()>>, Self::Error> {
        self.0.poll_receive(buffer)
    }

    fn send(&mut self, _: &(), bytes: &[u8]) -> Result<(), Self::Error> {
        self.0.send(&(), bytes)
    }

    fn poll_transmit(&mut self, now: Instant) -> Result<Option<Instant>, Self::Error> {
        self.0.poll_transmit(now)
    }
}

impl<L, TX: MessageBuffer, RX: MessageBuffer, const P: usize> DiagnosticChannel
    for UartChannel<L, TX, RX, P>
where
    L: TrackedUart<Packet = UartPacket<P>> + Shutdown,
{
    fn poll(&mut self, now: Instant) {
        self.0.poll(now);
    }

    fn is_idle(&self) -> bool {
        self.0.is_idle()
    }

    fn shutdown(&mut self) {
        if let Some(link) = self.0.idle_link() {
            link.shutdown();
        }
    }
}
