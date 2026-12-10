use cortex_m::peripheral::SCB;
use vgbl::boot::LaunchTarget;
use vgbl::hal::{Launch, Watchdog};

use super::Stm32f4;
use crate::board::{APPLICATION_START, FLASH_END};

const VECTOR_ALIGNMENT: u32 = 512;
const SRAM_START: u32 = 0x2000_0000;
const SRAM_END: u32 = 0x2002_0000;

impl<W: Watchdog> Launch for Stm32f4<W> {
    fn can_launch(&self, target: LaunchTarget) -> bool {
        let start = target.vector_table;
        if start < APPLICATION_START
            || target.end > FLASH_END
            || start % VECTOR_ALIGNMENT != 0
            || start
                .checked_add(8)
                .is_none_or(|vectors_end| vectors_end > target.end)
            || target.entry & 1 == 0
            || !(start..target.end).contains(&(target.entry & !1))
        {
            return false;
        }

        // SAFETY: the first two aligned words are in the application flash slot.
        let (stack, reset) = unsafe {
            let vectors = start as *const u32;
            (vectors.read_volatile(), vectors.add(1).read_volatile())
        };
        stack > SRAM_START && stack <= SRAM_END && stack % 8 == 0 && reset == target.entry
    }

    unsafe fn launch(&mut self, target: LaunchTarget) -> ! {
        // Firmware uses polling only. UART is shut down by the caller, and no SysTick or NVIC IRQ is enabled.
        unsafe { (*SCB::PTR).vtor.write(target.vector_table) };
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        unsafe { cortex_m::asm::bootload(target.vector_table as *const u32) }
    }
}
