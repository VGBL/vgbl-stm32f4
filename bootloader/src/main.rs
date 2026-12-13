#![no_std]
#![no_main]

use cortex_m_rt::entry;
use panic_halt as _;
use stm32f4xx_hal::pac;
use vgbl::Bootloader;
use vgbl::hal::NoWatchdog;

use commkit_link_uart::{StreamPacketLink, UartConfig};
use commkit_tp_cobs::CobsMessage;
use vgbl::diagnostics::{BootEngine, DiagnosticBuffers, REQUEST_CAPACITY, RESPONSE_CAPACITY};
use vgbl_stm32f4_bootloader::board;
use vgbl_stm32f4_bootloader::channel::UartChannel;
use vgbl_stm32f4_bootloader::hal::{
    BootRequest, Stm32f4, Stm32f4Clock, Stm32f4Flash, configure_84mhz, usart2_pa2_pa3_stream,
};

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
    let stream = usart2_pa2_pa3_stream(
        dp.USART2,
        dp.GPIOA,
        rcc.clocks.pclk1().raw(),
        UartConfig::new_8n1(115_200),
    )
    .unwrap();
    let serial = StreamPacketLink::<_, 16>::new(stream);
    let tx = cortex_m::singleton!(: CobsMessage<RESPONSE_CAPACITY> = CobsMessage::empty()).unwrap();
    let rx = cortex_m::singleton!(: CobsMessage<REQUEST_CAPACITY> = CobsMessage::empty()).unwrap();
    let mut channel = UartChannel::new(serial, tx, rx, Default::default()).unwrap();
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
