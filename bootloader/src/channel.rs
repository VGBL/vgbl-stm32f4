use commkit::{Instant, MessageBuffer, MessageChannel, Received};
use commkit_hal_stm32f4xx::Shutdown;
use commkit_link_can::TrackedCan;
use commkit_link_uart::{TrackedUart, UartPacket};
use commkit_tp_cobs::{CobsChannel, CobsConfig, CobsError};
use commkit_tp_iso_15765_2::{IsoTpChannel, IsoTpConfig, IsoTpError};
use vgbl::diagnostics::DiagnosticChannel;

pub struct BoardChannel<C>(C);
pub type UartChannel<L, TX, RX, const P: usize = 16> = BoardChannel<CobsChannel<L, TX, RX, P>>;
pub type CanChannel<L, TX, RX> = BoardChannel<IsoTpChannel<L, TX, RX>>;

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

impl<L: TrackedCan, TX: MessageBuffer, RX: MessageBuffer> CanChannel<L, TX, RX> {
    pub fn new(link: L, tx: TX, rx: RX) -> Result<Self, IsoTpError> {
        let config = IsoTpConfig {
            tx_id: crate::board::CAN_RESPONSE_ID,
            ..Default::default()
        };
        IsoTpChannel::new(link, tx, rx, crate::board::CAN_REQUEST_ID, config).map(Self)
    }
}

impl<C: MessageChannel> MessageChannel for BoardChannel<C> {
    type RxMetadata = C::RxMetadata;
    type TxMetadata = C::TxMetadata;
    type Error = C::Error;

    fn link_control(&mut self) -> Option<&mut dyn commkit::LinkControl> {
        self.0.link_control()
    }

    fn poll_receive(
        &mut self,
        buffer: &mut [u8],
    ) -> Result<Option<Received<Self::RxMetadata>>, Self::Error> {
        self.0.poll_receive(buffer)
    }

    fn send(&mut self, metadata: &Self::TxMetadata, bytes: &[u8]) -> Result<(), Self::Error> {
        self.0.send(metadata, bytes)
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

impl<L: TrackedCan, TX: MessageBuffer, RX: MessageBuffer> DiagnosticChannel
    for CanChannel<L, TX, RX>
{
    fn poll(&mut self, now: Instant) {
        self.0.poll(now);
    }

    fn is_idle(&self) -> bool {
        self.0.is_idle()
    }

    fn shutdown(&mut self) {
        if let Some(link) = self.0.idle_link() {
            let _ = link.close();
        }
    }
}
