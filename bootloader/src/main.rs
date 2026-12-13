#![no_std]
#![no_main]

use cortex_m_rt::entry;
use panic_halt as _;
use stm32f4xx_hal::pac;
#[cfg(not(feature = "can"))]
use stm32f4xx_hal::pac::interrupt;
use vgbl::Bootloader;
use vgbl::hal::NoWatchdog;

use commkit::{Bytes, ProfiledLink};
use vgbl::diagnostics::{BootEngine, DiagnosticBuffers, REQUEST_CAPACITY, RESPONSE_CAPACITY};
use vgbl_stm32f4_bootloader::board;
use vgbl_stm32f4_bootloader::hal::{
    BootRequest, Stm32f4, Stm32f4Clock, Stm32f4Flash, configure_84mhz,
};

#[cfg(not(feature = "can"))]
#[interrupt]
fn USART2() {
    vgbl_stm32f4_bootloader::hal::usart2_rx_interrupt();
}

#[entry]
fn main() -> ! {
    //  Chip init
    let dp = pac::Peripherals::take().unwrap();
    let cp = cortex_m::Peripherals::take().unwrap();

    let mut rcc = dp.RCC;
    let mut boot_request = BootRequest::new(dp.PWR, dp.RTC, &mut rcc);
    let diagnostics_requested = boot_request.take();
    let rcc = configure_84mhz(rcc);

    let clock = Stm32f4Clock::new(cp.DCB, cp.DWT, rcc.clocks.sysclk().raw());
    let flash = Stm32f4Flash::new(dp.FLASH);
    let tx = cortex_m::singleton!(: Bytes<RESPONSE_CAPACITY> = Bytes::empty()).unwrap();
    let rx = cortex_m::singleton!(: Bytes<REQUEST_CAPACITY> = Bytes::empty()).unwrap();

    #[cfg(not(feature = "can"))]
    let mut channel = {
        use commkit_link_uart::StreamPacketLink;
        use vgbl_stm32f4_bootloader::{channel::UartChannel, hal::usart2_pa2_pa3_irq_stream};

        let stream = usart2_pa2_pa3_irq_stream(
            dp.USART2,
            dp.GPIOA,
            rcc.clocks.pclk1().raw(),
            board::UART_PROFILES[0].config,
            cortex_m::singleton!(: [u8; 256] = [0; 256]).unwrap(),
        )
        .unwrap();
        let serial = StreamPacketLink::<_, 16>::new(stream);
        let serial = ProfiledLink::new(serial, board::UART_PROFILES).unwrap();
        UartChannel::new(serial, tx, rx, Default::default()).unwrap()
    };

    #[cfg(feature = "can")]
    let mut channel = {
        use commkit_hal_stm32f4xx::CanLink;
        use stm32f4xx_hal::{can::CanExt, gpio::GpioExt};
        use vgbl_stm32f4_bootloader::channel::CanChannel;

        let mut rcc = rcc;
        let pins = dp.GPIOB.split(&mut rcc);
        let can = dp
            .CAN1
            .can((pins.pb9, pins.pb8.internal_pull_up(true)), &mut rcc);
        let mut link = CanLink::new_without_filters(can, rcc.clocks.pclk1().raw());
        board::configure_can_filters(&mut link).unwrap();
        link.start(&board::CAN_PROFILES[0].config).unwrap();
        let link = ProfiledLink::new(link, board::CAN_PROFILES).unwrap();
        CanChannel::new(link, tx, rx).unwrap()
    };

    // For the IWDG instead: Stm32f4Watchdog::new(dp.IWDG, timeout), where the timeout outlasts the longest flash
    // operation, since that stalls the CPU when running from flash (128K sector: up to 2 s)
    let watchdog = NoWatchdog;

    //  Bootloader
    let engine = vgbl_stm32f4_bootloader::user_policy::configure(BootEngine::default());
    let buffers = cortex_m::singleton!(: DiagnosticBuffers = DiagnosticBuffers::default()).unwrap();
    let mut bootloader = Bootloader::new(Stm32f4::new(clock, flash, watchdog), engine, buffers);
    loop {
        // Framing/link errors are recoverable: the channel resynchronizes and
        // the next iteration continues serving requests.
        let _ = bootloader.poll(&mut channel, &board::POLICY, diagnostics_requested);
        if bootloader.reset_requested() {
            boot_request.clear();
            cortex_m::peripheral::SCB::sys_reset();
        }
    }
}
