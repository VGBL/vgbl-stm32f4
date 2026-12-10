#![no_std]
#![no_main]

mod board;
mod hal;
mod hooks;
mod serial;

use cortex_m_rt::entry;
use panic_halt as _;
use stm32f4xx_hal::rcc::Config;
use stm32f4xx_hal::{pac, prelude::*};
use vgbl::Bootloader;
use vgbl::hal::NoWatchdog;

use commkit_tp_cobs::CobsMessage;
use hal::{Stm32f4, Stm32f4Clock, Stm32f4Flash};
use hooks::Stm32f4Hooks;
use serial::BoardSerial;
use vgbl::diagnostics::{REQUEST_CAPACITY, RESPONSE_CAPACITY};
use vgbl_stm32f4_bootloader::channel::UartChannel;

#[entry]
fn main() -> ! {
    //  Chip init
    let dp = pac::Peripherals::take().unwrap();
    let cp = cortex_m::Peripherals::take().unwrap();

    let rcc = dp.RCC.freeze(Config::hsi());

    let clock = Stm32f4Clock::new(cp.DCB, cp.DWT, rcc.clocks.sysclk().raw());
    let flash = Stm32f4Flash::new(dp.FLASH);
    let serial = BoardSerial::new(dp.USART2, dp.GPIOA, rcc.clocks.pclk1().raw());
    let tx = cortex_m::singleton!(: CobsMessage<RESPONSE_CAPACITY> = CobsMessage::empty()).unwrap();
    let rx = cortex_m::singleton!(: CobsMessage<REQUEST_CAPACITY> = CobsMessage::empty()).unwrap();
    let mut channel = UartChannel::<_, _, _, 16>::new(serial, tx, rx, Default::default()).unwrap();
    // For the IWDG instead: Stm32f4Watchdog::new(dp.IWDG, timeout), where the timeout outlasts the longest flash
    // operation, since that stalls the CPU when running from flash (128K sector: up to 2 s)
    let watchdog = NoWatchdog;

    //  Bootloader
    let mut bootloader = Bootloader::new(Stm32f4::new(clock, flash, watchdog));
    let mut hooks = Stm32f4Hooks;

    bootloader.init(&mut hooks);
    loop {
        // Framing/link errors are recoverable: the channel resynchronizes and
        // the next iteration continues serving requests.
        let _ = bootloader.poll(
            &mut hooks,
            &mut channel,
            &board::POLICY,
            Some(board::application()),
            false,
        );
    }
}
