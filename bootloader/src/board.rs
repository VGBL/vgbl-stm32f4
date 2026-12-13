use commkit::LinkProfile;
use commkit_link_can::{
    CanBusConfig, CanFilter, CanFilterBackend, CanFilterError, CanFilterManager, CanFilterStore,
    CanId,
};
use commkit_link_uart::UartConfig;
use core::ops::Range;
use core::time::Duration;

use crate::hal::memory::{FLASH_END as CHIP_END, FLASH_REGIONS};
use vgbl::policy::{BootPolicy, DiagnosticsStartup};

// Boot occupies sectors 0-1. The application starts at sector 5.
const FIRST: vgbl::hal::Region = FLASH_REGIONS[0];
pub const BOOT_RANGE: Range<usize> = FIRST.address..FIRST.address + 2 * FIRST.sector_size;
pub const APPLICATION_START: u32 = FLASH_REGIONS[2].address as u32;
pub const FLASH_END: u32 = CHIP_END as u32;

const fn uart(baud: u32) -> LinkProfile<UartConfig> {
    LinkProfile {
        id: baud,
        config: UartConfig::new_8n1(baud),
    }
}

pub const UART_PROFILES: &[LinkProfile<UartConfig>] = &[
    uart(115_200),
    uart(230_400),
    uart(460_800),
    uart(921_600),
    uart(1_000_000),
];

pub const CAN_TESTER_ADDRESS: u8 = 0xf9;
pub const CAN_ECU_ADDRESS: u8 = 0x10;

const fn physical_id(destination: u8, source: u8) -> CanId {
    const PRIORITY: u32 = 6;
    const PHYSICAL: u32 = 0xda;
    CanId::Extended(
        (PRIORITY << 26) | (PHYSICAL << 16) | ((destination as u32) << 8) | source as u32,
    )
}

pub const CAN_REQUEST_ID: CanId = physical_id(CAN_ECU_ADDRESS, CAN_TESTER_ADDRESS);
pub const CAN_RESPONSE_ID: CanId = physical_id(CAN_TESTER_ADDRESS, CAN_ECU_ADDRESS);

pub fn configure_can_filters(link: &mut impl CanFilterBackend) -> Result<(), CanFilterError> {
    let mut manager = CanFilterManager::<_, 1, 1>::new(link);
    let mut uds = CanFilterStore::new();
    uds.add(CanFilter::exact(CAN_REQUEST_ID))?;
    manager.register(uds)?;
    manager.update()?;
    Ok(())
}

const fn classic_can(baud_rate: u32) -> LinkProfile<CanBusConfig> {
    LinkProfile {
        id: baud_rate,
        config: CanBusConfig {
            baud_rate,
            fd_enabled: false,
            fd_baud_rate: None,
            listen_only: false,
        },
    }
}

pub const CAN_PROFILES: &[LinkProfile<CanBusConfig>] = &[
    classic_can(500_000),
    classic_can(125_000),
    classic_can(250_000),
    classic_can(1_000_000),
];

pub const POLICY: BootPolicy<'static> = BootPolicy {
    diagnostics: DiagnosticsStartup::Window {
        minimum: Duration::from_millis(500),
    },
    target: "stm32f446re",
};

/// Keep the original boot checksum across erases, partial writes and retries.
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
