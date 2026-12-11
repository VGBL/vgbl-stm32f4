use commkit::{
    DataLink, Instant, MessageBuffer, MessageChannel, Received, Transport, TxStatus, TxToken,
};
use commkit_diag::{TransportChannel, TransportChannelError};
use commkit_hal_stm32f4xx::UartLink;
use commkit_link_uart::UartError;
use commkit_tp_cobs::{BufferedCobsTransport, CobsConfig, CobsError};
use embedded_hal_nb::serial::{Read, Write};
use vgbl::diagnostics::DiagnosticChannel;

/// A board UART with an explicit handoff operation. Shutdown is called only
/// after the last byte has physically drained.
pub trait SerialPort: Read<u8> + Write<u8> {
    fn shutdown(&mut self);
}

/// Board-owned COBS transport and UART link. VGBL receives only complete UDS PDUs.
/// TX/RX may be exclusive references to static MessageBuffers.
pub struct UartChannel<S, TX: MessageBuffer, RX: MessageBuffer, const P: usize = 16> {
    link: UartLink<S, P>,
    transport: BufferedCobsTransport<TX, RX, P>,
    in_flight: Option<TxToken>,
    draining: bool,
}
impl<S: SerialPort, TX: MessageBuffer, RX: MessageBuffer, const P: usize>
    UartChannel<S, TX, RX, P>
{
    pub fn new(serial: S, tx: TX, rx: RX, config: CobsConfig) -> Result<Self, CobsError> {
        Ok(Self {
            link: UartLink::new(serial),
            transport: BufferedCobsTransport::with_buffers(config, tx, rx)?,
            in_flight: None,
            draining: false,
        })
    }
    /// True after queued output has drained, regardless of unread incoming requests.
    pub fn tx_idle(&self) -> bool {
        self.in_flight.is_none()
            && !self.draining
            && !matches!(self.transport.tx_status(), TxStatus::Pending)
    }
}
impl<S: SerialPort, TX: MessageBuffer, RX: MessageBuffer, const P: usize> MessageChannel
    for UartChannel<S, TX, RX, P>
{
    type RxMetadata = ();
    type TxMetadata = ();
    type Error = TransportChannelError<CobsError>;

    fn poll_receive(&mut self, request: &mut [u8]) -> Result<Option<Received<()>>, Self::Error> {
        if let Some(error) = self.transport.take_error() {
            return Err(TransportChannelError::Transport(error));
        }
        // Retain complete requests until the preceding response finishes.
        if !self.tx_idle() {
            return Ok(None);
        }
        TransportChannel::new(&mut self.transport).poll_receive(request)
    }
    fn send(&mut self, _: &(), response: &[u8]) -> Result<(), Self::Error> {
        if !self.tx_idle() {
            return Err(TransportChannelError::Transport(CobsError::Busy));
        }
        TransportChannel::new(&mut self.transport).send(&(), response)
    }
    fn poll_transmit(&mut self, now: Instant) -> Result<Option<Instant>, Self::Error> {
        TransportChannel::new(&mut self.transport).poll_transmit(now)
    }
}
impl<S: SerialPort, TX: MessageBuffer, RX: MessageBuffer, const P: usize> DiagnosticChannel
    for UartChannel<S, TX, RX, P>
{
    fn poll(&mut self, now: Instant) {
        self.transport.poll(now);
        if let Some(token) = self.in_flight {
            if !matches!(self.transport.tx_status(), TxStatus::Pending) {
                // Timed out. Drop unsent bytes and wait for the physical prefix
                // to drain before allowing a replacement frame or handoff.
                self.link.cancel_tx();
                self.in_flight = None;
                self.draining = true;
            } else {
                match self.link.poll_tx() {
                    Ok(false) => {}
                    Ok(true) => {
                        self.in_flight = None;
                        let _ = self.transport.packet_tx_done(token, now);
                    }
                    Err(_) => {
                        self.in_flight = None;
                        self.draining = true;
                        let _ = self
                            .transport
                            .packet_tx_failed(token, CobsError::LinkFailure);
                    }
                }
            }
        }
        if self.draining {
            // A persistent hardware fault must not falsely report an idle UART.
            if self.link.inner().flush().is_ok() {
                self.draining = false;
            }
        }
        if self.in_flight.is_none()
            && !self.draining
            && let Some(pending) = self.transport.packet_tx(now)
        {
            match self.link.send(&pending.packet) {
                Ok(()) => self.in_flight = Some(pending.token),
                Err(UartError::TxBusy) => {}
                Err(_) => {
                    let _ = self
                        .transport
                        .packet_tx_failed(pending.token, CobsError::LinkFailure);
                }
            }
        }
        // Do not consume bytes that the transport cannot retain. Hardware
        // overrun, if the peer outpaces the buffer, is reported on a later recv.
        if self.transport.can_accept_packet() {
            match self.link.recv() {
                Ok(Some(packet)) => {
                    // Parse errors are latched by the transport; never replay
                    // an accepted packet after a malformed/oversized frame.
                    let _ = self.transport.packet_rx(packet, now);
                }
                Ok(None) => {}
                Err(_) => self.transport.rx_link_error(),
            }
        }
    }
    fn is_idle(&self) -> bool {
        self.tx_idle() && self.transport.received().is_none()
    }
    fn shutdown(&mut self) {
        // Keep this safe even if called by another board integration prematurely.
        if !self.is_idle() {
            return;
        }
        self.link.inner().shutdown();
    }
}

#[cfg(test)]
#[path = "channel_tests.rs"]
mod tests;
