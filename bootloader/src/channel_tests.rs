use super::*;
use commkit::{Bytes, Duration};
use embedded_hal_nb::serial::{ErrorKind, ErrorType};
use std::{cell::RefCell, collections::VecDeque, rc::Rc, vec::Vec};
use vgbl::boot::{BootCandidate, LaunchTarget};
use vgbl::diagnostics::{DiagnosticSession, REQUEST_CAPACITY, RESPONSE_CAPACITY};
use vgbl::hal::{Clock, ExecutionContext, Hal, Launch, NoWatchdog};
use vgbl::policy::{BootPolicy, DiagnosticsStartup};
use vgbl::segment::{ChecksumAlgorithm, ChecksumEntry, Entry, HeaderWriter};
use vgbl::validation::ValidationTriggers;
use vgbl::{BootReason, BootState, Bootloader, Hooks};

#[derive(Default)]
struct Wire {
    rx: VecDeque<Result<u8, ErrorKind>>,
    tx: Vec<u8>,
    allowance: usize,
    flushed: bool,
    shutdown: bool,
    fail_write: bool,
}
#[derive(Clone)]
struct Serial(Rc<RefCell<Wire>>);
impl ErrorType for Serial {
    type Error = ErrorKind;
}
impl Read<u8> for Serial {
    fn read(&mut self) -> nb::Result<u8, ErrorKind> {
        self.0
            .borrow_mut()
            .rx
            .pop_front()
            .ok_or(nb::Error::WouldBlock)?
            .map_err(nb::Error::Other)
    }
}
impl Write<u8> for Serial {
    fn write(&mut self, byte: u8) -> nb::Result<(), ErrorKind> {
        let mut wire = self.0.borrow_mut();
        if wire.fail_write {
            return Err(nb::Error::Other(ErrorKind::Other));
        }
        if wire.allowance == 0 {
            return Err(nb::Error::WouldBlock);
        }
        wire.allowance -= 1;
        wire.tx.push(byte);
        Ok(())
    }
    fn flush(&mut self) -> nb::Result<(), ErrorKind> {
        if self.0.borrow().flushed {
            Ok(())
        } else {
            Err(nb::Error::WouldBlock)
        }
    }
}
impl SerialPort for Serial {
    fn shutdown(&mut self) {
        self.0.borrow_mut().shutdown = true;
    }
}
fn at(t: u64) -> Instant {
    Instant::from_ticks(t)
}
fn inject(wire: &Rc<RefCell<Wire>>, data: &[u8]) {
    wire.borrow_mut().rx.extend(data.iter().copied().map(Ok));
}
type Channel = UartChannel<Serial, Bytes<RESPONSE_CAPACITY>, Bytes<REQUEST_CAPACITY>, 16>;
fn channel() -> (Channel, Rc<RefCell<Wire>>) {
    let wire = Rc::new(RefCell::new(Wire {
        allowance: 1024,
        ..Default::default()
    }));
    let channel = Channel::new(
        Serial(wire.clone()),
        Bytes::empty(),
        Bytes::empty(),
        Default::default(),
    )
    .unwrap();
    (channel, wire)
}

#[test]
fn full_1024_byte_messages_round_trip() {
    let (mut channel, wire) = channel();
    let mut payload = [0; 1024];
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte = (index % 256) as u8;
    }
    let mut encoded = [0; 1032];
    let len = commkit_tp_cobs::encode(&payload, &mut encoded).unwrap();
    inject(&wire, &encoded[..len]);
    inject(&wire, &[0]);
    for tick in 0..1100 {
        channel.poll(at(tick));
    }
    let mut received = [0; 1024];
    assert_eq!(
        channel.poll_receive(&mut received).unwrap().unwrap().len,
        1024
    );
    assert_eq!(received, payload);
    wire.borrow_mut().allowance = 1100;
    wire.borrow_mut().flushed = true;
    channel.send(&(), &payload).unwrap();
    for tick in 1100..2200 {
        channel.poll(at(tick));
    }
    assert_eq!(&wire.borrow().tx[..len], &encoded[..len]);
    assert_eq!(&wire.borrow().tx[len..], &[0]);
    assert!(channel.poll_transmit(at(2200)).unwrap().is_some());
}
struct TestHal {
    now: u64,
    watchdog: NoWatchdog,
}
impl Clock for TestHal {
    fn now(&mut self) -> Instant {
        at(self.now)
    }
}
impl Hal for TestHal {
    type Clock = Self;
    type Flash = Self;
    type Watchdog = NoWatchdog;
    fn get_execution_context() -> ExecutionContext {
        ExecutionContext::Flash
    }
    fn get_clock(&mut self) -> &mut Self {
        self
    }
    fn get_flash(&mut self) -> &mut Self {
        self
    }
    fn get_watchdog(&mut self) -> &mut NoWatchdog {
        &mut self.watchdog
    }
}
impl vgbl::hal::Flash for TestHal {
    const MAX_WRITE: usize = 0;
    const WRITE_ALIGN: usize = 1;
    fn get_regions(&self) -> &[vgbl::hal::Region] {
        &[]
    }
    fn start_erase_sector(&mut self, _: usize) -> Result<(), vgbl::hal::EraseError> {
        unreachable!()
    }
    fn start_write(&mut self, _: usize, _: &[u8]) -> Result<(), vgbl::hal::WriteError> {
        unreachable!()
    }
    fn poll(&mut self) -> nb::Result<(), vgbl::hal::FlashError> {
        unreachable!()
    }
}
impl Launch for TestHal {
    fn can_launch(&self, _: LaunchTarget) -> bool {
        true
    }
    unsafe fn launch(&mut self, _: LaunchTarget) -> ! {
        panic!("application handoff")
    }
}
struct TestHooks;
impl Hooks<TestHal> for TestHooks {}
const POLICY: BootPolicy<'static> = BootPolicy {
    diagnostics: DiagnosticsStartup::Window {
        minimum: core::time::Duration::from_millis(500),
    },
    target: "test",
};
fn new_boot() -> Bootloader<TestHal> {
    Bootloader::new(TestHal {
        now: 0,
        watchdog: NoWatchdog,
    })
}

#[test]
fn programming_session_runs_through_real_cobs_and_vgbl_uds() {
    let (mut channel, wire) = channel();
    let mut boot = new_boot();
    // Feed a COBS code block across separate physical receive polls.
    inject(&wire, &[3, 0x10]);
    boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
        .unwrap();
    assert_eq!(boot.diagnostic_session(), DiagnosticSession::Default);
    inject(&wire, &[2, 0]);
    boot.hal().now = 500_000;
    boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
        .unwrap();
    assert_eq!(
        boot.state(),
        BootState::Diagnostics(BootReason::ProgrammingRequested)
    );
    for _ in 0..3 {
        boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
            .unwrap();
    }
    assert_eq!(wire.borrow().tx, [3, 0x50, 2, 4, 0x32, 1, 0xf4, 0]);
    assert!(!channel.is_idle());
    assert_eq!(channel.poll_transmit(at(500_000)), Ok(None));
    wire.borrow_mut().flushed = true;
    channel.poll(at(500_001));
    assert_eq!(channel.poll_transmit(at(500_001)), Ok(Some(at(500_001))));
    assert!(channel.is_idle());
}

#[test]
fn reset_latches_and_waits_for_uart_completion_without_dispatching_more_requests() {
    let (mut channel, wire) = channel();
    let mut boot = new_boot();
    inject(&wire, &[3, 0x11, 1, 0]);
    for _ in 0..4 {
        boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
            .unwrap();
    }
    assert!(boot.reset_requested());
    assert_eq!(
        boot.state(),
        BootState::Diagnostics(BootReason::ResetRequested)
    );
    assert_eq!(wire.borrow().tx, [3, 0x51, 1, 0]);
    assert!(!channel.tx_idle());
    inject(&wire, &[3, 0x10, 2, 0]);
    wire.borrow_mut().flushed = true;
    boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
        .unwrap();
    assert!(channel.tx_idle());
    assert_eq!(boot.diagnostic_session(), DiagnosticSession::Default);
}

#[test]
fn suppressed_reset_needs_no_response_and_invalid_reset_is_rejected() {
    for (wire_request, expected, reset) in [
        (&[3, 0x11, 0x81, 0][..], &[][..], true),
        (&[3, 0x11, 3, 0][..], &[4, 0x7f, 0x11, 0x12, 0][..], false),
    ] {
        let (mut channel, wire) = channel();
        wire.borrow_mut().flushed = true;
        let mut boot = new_boot();
        inject(&wire, wire_request);
        for _ in 0..4 {
            boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
                .unwrap();
        }
        assert_eq!(boot.reset_requested(), reset);
        assert_eq!(wire.borrow().tx, expected);
        assert!(channel.tx_idle());
    }
}

#[test]
fn coalesced_requests_wait_for_previous_response_and_suppression_keeps_next_request() {
    let (mut channel, wire) = channel();
    let mut boot = new_boot();
    // TesterPresent, followed by a suppressed programming-session request.
    inject(&wire, &[2, 0x3e, 1, 0, 3, 0x10, 0x82, 0]);
    for _ in 0..4 {
        boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
            .unwrap();
    }
    assert_eq!(wire.borrow().tx, [2, 0x7e, 1, 0]);
    assert_eq!(boot.diagnostic_session(), DiagnosticSession::Default);
    wire.borrow_mut().flushed = true;
    boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
        .unwrap();
    assert_eq!(boot.diagnostic_session(), DiagnosticSession::Programming);
    assert_eq!(wire.borrow().tx, [2, 0x7e, 1, 0]); // Suppressed positive reply.
    assert!(channel.is_idle());
}

#[test]
fn tx_timeout_drops_unsent_suffix_and_drains_prefix_before_resynchronizing() {
    let (mut channel, wire) = channel();
    wire.borrow_mut().allowance = 1;
    channel.send(&(), &[0x7e, 0]).unwrap();
    channel.poll(at(0));
    channel.poll(at(1));
    assert_eq!(wire.borrow().tx, [2]);
    channel.poll(at(1_000_000));
    assert!(!channel.is_idle());
    assert_eq!(
        channel.send(&(), &[0x7e, 0]),
        Err(TransportChannelError::Transport(CobsError::Busy))
    );
    channel.shutdown();
    assert!(!wire.borrow().shutdown);
    wire.borrow_mut().flushed = true;
    channel.poll(at(1_000_001));
    assert!(channel.is_idle());
    assert_eq!(
        channel.poll_transmit(at(1_000_001)),
        Err(TransportChannelError::Transport(CobsError::TxTimeout))
    );
    wire.borrow_mut().allowance = 100;
    channel.send(&(), &[0x7e, 0]).unwrap();
    channel.poll(at(1_000_002));
    channel.poll(at(1_000_003));
    assert_eq!(wire.borrow().tx, [2, 0, 2, 0x7e, 1, 0]);
    assert!(channel.is_idle());
}

#[test]
fn rx_error_and_oversize_recover_without_replaying_chunks() {
    let (mut channel, wire) = channel();
    inject(&wire, &[4, 9]);
    channel.poll(at(0));
    wire.borrow_mut().rx.push_back(Err(ErrorKind::Overrun));
    channel.poll(at(1));
    assert_eq!(
        channel.poll_receive(&mut [0; REQUEST_CAPACITY]),
        Err(TransportChannelError::Transport(CobsError::LinkFailure))
    );
    inject(&wire, &[9, 9, 0, 3, 0x10, 2, 0]);
    channel.poll(at(2));
    let mut request = [0; REQUEST_CAPACITY];
    assert_eq!(channel.poll_receive(&mut request).unwrap().unwrap().len, 2);
    assert_eq!(&request[..2], &[0x10, 2]);

    let mut encoded = [0; REQUEST_CAPACITY + REQUEST_CAPACITY / 254 + 8];
    let len = commkit_tp_cobs::encode(&[7; REQUEST_CAPACITY + 1], &mut encoded).unwrap();
    inject(&wire, &encoded[..len]);
    inject(&wire, &[0, 2, 0x3e, 1, 0]);
    for tick in 3..(encoded.len() as u64 + 20) {
        channel.poll(at(tick));
    }
    assert_eq!(
        channel.poll_receive(&mut request),
        Err(TransportChannelError::Transport(CobsError::MessageTooLarge))
    );
    assert_eq!(channel.poll_receive(&mut request).unwrap().unwrap().len, 2);
    assert_eq!(&request[..2], &[0x3e, 0]);
}

fn image() -> [u8; 521] {
    let mut image = [0; 521];
    let mut writer = HeaderWriter::new(&mut image, 9);
    writer.push(&Entry::Target("test")).unwrap();
    writer.push(&Entry::Jump(0x221)).unwrap();
    writer
        .push(&Entry::Checksum(ChecksumEntry {
            algorithm: ChecksumAlgorithm::Crc32,
            triggers: ValidationTriggers::COLD_BOOT,
            offset: 0,
            len: 9,
            value: 0xcbf4_3926,
        }))
        .unwrap();
    writer.finish(0, 512, |_| [0; 32]).unwrap();
    image[512..].copy_from_slice(b"123456789");
    image
}
#[test]
fn application_handoff_waits_for_physical_response_completion_and_shuts_down_uart() {
    let (mut channel, wire) = channel();
    let mut boot = new_boot();
    let image = image();
    inject(&wire, &[2, 0x3e, 1, 0]);
    boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
        .unwrap();
    boot.hal().now = 500_000;
    for _ in 0..4 {
        boot.poll(
            &mut TestHooks,
            &mut channel,
            &POLICY,
            Some(BootCandidate {
                address: 0,
                bytes: &image,
            }),
            false,
        )
        .unwrap();
    }
    assert_eq!(boot.state(), BootState::ReadyToLaunch);
    assert!(!wire.borrow().shutdown);
    wire.borrow_mut().flushed = true;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
            .unwrap();
    }));
    assert!(result.is_err()); // TestHal::launch is the non-returning handoff.
    assert!(wire.borrow().shutdown);
}

#[test]
fn link_failure_is_reported_and_borrowed_buffers_remain_supported() {
    let wire = Rc::new(RefCell::new(Wire {
        fail_write: true,
        ..Default::default()
    }));
    let mut tx = Bytes::<6>::empty();
    let mut rx = Bytes::<256>::empty();
    let mut channel = UartChannel::<_, _, _, 16>::new(
        Serial(wire.clone()),
        &mut tx,
        &mut rx,
        CobsConfig {
            tx_timeout: Duration::from_ticks(100),
            rx_timeout: None,
        },
    )
    .unwrap();
    channel.send(&(), &[0x7e, 0]).unwrap();
    channel.poll(at(0));
    channel.poll(at(1));
    assert_eq!(
        channel.poll_receive(&mut [0; 256]),
        Err(TransportChannelError::Transport(CobsError::LinkFailure))
    );
    assert!(!channel.is_idle());
    wire.borrow_mut().flushed = true;
    channel.poll(at(2));
    assert!(channel.is_idle());
}

#[test]
fn on_demand_boot_does_not_start_diagnostics_without_a_board_request() {
    let (mut channel, wire) = channel();
    let mut boot = new_boot();
    let image = image();
    let policy = BootPolicy {
        diagnostics: DiagnosticsStartup::OnDemand,
        ..POLICY
    };
    inject(&wire, &[3, 0x10, 2, 0]);
    boot.poll(
        &mut TestHooks,
        &mut channel,
        &policy,
        Some(BootCandidate {
            address: 0,
            bytes: &image,
        }),
        false,
    )
    .unwrap();
    assert_eq!(boot.state(), BootState::ReadyToLaunch);
    assert_eq!(boot.diagnostic_session(), DiagnosticSession::Default);
    assert_eq!(wire.borrow().rx.len(), 4);

    // The board can explicitly request diagnostics with the same policy.
    let mut resident = new_boot();
    resident
        .poll(&mut TestHooks, &mut channel, &policy, None, true)
        .unwrap();
    assert_eq!(
        resident.diagnostic_session(),
        DiagnosticSession::Programming
    );
}

#[test]
fn queued_request_after_suppressed_reply_prevents_application_handoff() {
    let (mut channel, wire) = channel();
    let mut boot = new_boot();
    let image = image();
    boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
        .unwrap();
    boot.hal().now = 500_000;
    boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
        .unwrap();
    boot.poll(
        &mut TestHooks,
        &mut channel,
        &POLICY,
        Some(BootCandidate {
            address: 0,
            bytes: &image,
        }),
        false,
    )
    .unwrap();
    assert_eq!(boot.state(), BootState::ReadyToLaunch);
    inject(&wire, &[3, 0x3e, 0x80, 0, 3, 0x10, 0x82, 0]);
    boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
        .unwrap();
    assert_eq!(boot.state(), BootState::ReadyToLaunch);
    assert!(!channel.is_idle());
    assert!(!wire.borrow().shutdown);
    boot.poll(&mut TestHooks, &mut channel, &POLICY, None, false)
        .unwrap();
    assert_eq!(
        boot.state(),
        BootState::Diagnostics(BootReason::ProgrammingRequested)
    );
    assert!(wire.borrow().tx.is_empty());
}
