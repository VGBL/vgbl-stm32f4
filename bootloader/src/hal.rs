pub mod memory;

#[cfg(target_arch = "arm")]
mod boot_request;
#[cfg(target_arch = "arm")]
mod device;
#[cfg(target_arch = "arm")]
mod flash;
#[cfg(target_arch = "arm")]
mod launch;
#[cfg(target_arch = "arm")]
mod watchdog;

#[cfg(target_arch = "arm")]
pub use {
    boot_request::BootRequest,
    commkit_hal_stm32f4xx::clock::{Stm32f4Clock, configure_84mhz},
    commkit_hal_stm32f4xx::serial::{usart2_pa2_pa3_irq_stream, usart2_rx_interrupt},
    device::Stm32f4,
    flash::Stm32f4Flash,
    watchdog::Stm32f4Watchdog,
};
