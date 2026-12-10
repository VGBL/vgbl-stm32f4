use core::time::Duration;

use vgbl::boot::BootCandidate;
use vgbl::policy::{BootPolicy, DiagnosticsStartup};

// STM32F446RE sector 0 is reserved for VGBL. The rest of internal flash is one application slot.
pub const APPLICATION_START: u32 = 0x0800_4000;
pub const FLASH_END: u32 = 0x0808_0000;

pub const POLICY: BootPolicy<'static> = BootPolicy {
    diagnostics: DiagnosticsStartup::Window {
        minimum: Duration::from_millis(500),
    },
    target: "stm32f446re",
};

pub fn application() -> BootCandidate<'static> {
    // SAFETY: the slot is in on-chip flash and this firmware never writes it.
    let bytes = unsafe {
        core::slice::from_raw_parts(
            APPLICATION_START as *const u8,
            (FLASH_END - APPLICATION_START) as usize,
        )
    };
    BootCandidate {
        address: APPLICATION_START,
        bytes,
    }
}
