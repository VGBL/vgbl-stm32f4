use super::memory::{SRAM_END, SRAM_START};
use cortex_m::peripheral::SCB;
use vgbl::boot::{BootCandidate, LaunchTarget};
use vgbl::hal::{Flash, Launch, Watchdog, valid_cortex_m_vectors};

use super::Stm32f4;
use crate::board::{APPLICATION_START, FLASH_END};

const VECTOR_ALIGNMENT: u32 = 512;

impl<W: Watchdog> Launch for Stm32f4<W> {
    fn application(&self) -> Option<BootCandidate<'_>> {
        if self.flash.is_busy() {
            return None;
        }
        // The shared HAL borrow excludes programming for the lifetime of this slice.
        let bytes = unsafe {
            core::slice::from_raw_parts(
                APPLICATION_START as *const u8,
                (FLASH_END - APPLICATION_START) as usize,
            )
        };
        Some(BootCandidate {
            address: APPLICATION_START,
            bytes,
        })
    }

    fn can_launch(&self, target: LaunchTarget) -> bool {
        self.application().is_some_and(|image| {
            valid_cortex_m_vectors(
                &image,
                target,
                SRAM_START as u32..SRAM_END as u32,
                VECTOR_ALIGNMENT,
            )
        })
    }

    unsafe fn launch(&mut self, target: LaunchTarget) -> ! {
        // Firmware uses polling only. UART is shut down by the caller, and no SysTick or NVIC IRQ is enabled.
        unsafe { (*SCB::PTR).vtor.write(target.vector_table) };
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        unsafe { cortex_m::asm::bootload(target.vector_table as *const u32) }
    }
}
