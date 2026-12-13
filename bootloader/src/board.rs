use core::ops::Range;
use core::time::Duration;

use crate::hal::memory::{FLASH_END as CHIP_END, FLASH_REGIONS};
use vgbl::policy::{BootPolicy, DiagnosticsStartup};

// STM32F446RE sector 0 is reserved for VGBL. The rest of internal flash is one application slot.
const FIRST: vgbl::hal::Region = FLASH_REGIONS[0];
pub const BOOT_RANGE: Range<usize> = FIRST.address..FIRST.address + FIRST.sector_size;
pub const APPLICATION_START: u32 = BOOT_RANGE.end as u32;
pub const FLASH_END: u32 = CHIP_END as u32;

pub const POLICY: BootPolicy<'static> = BootPolicy {
    diagnostics: DiagnosticsStartup::Window {
        minimum: Duration::from_millis(500),
    },
    target: "stm32f446re",
};

/// Keep the original sector checksum across erases, partial writes and retries.
#[derive(Default)]
pub struct BootFlash {
    original_crc: Option<u32>,
    checking: bool,
}

impl BootFlash {
    pub fn at_risk(&self) -> bool {
        self.original_crc.is_some()
    }

    pub fn begin(&mut self, range: Range<usize>, checksum: impl FnOnce() -> u32) {
        self.checking = range.start.max(BOOT_RANGE.start) < range.end.min(BOOT_RANGE.end);
        if self.checking {
            self.original_crc.get_or_insert_with(checksum);
        }
    }

    pub fn finish(&mut self, checksum: impl FnOnce() -> u32) {
        if self.checking && self.original_crc == Some(checksum()) {
            self.original_crc = None;
        }
        self.checking = false;
    }
}
