//! STM32F446RE flash, SRAM, ROM and supported register windows.
//! Canonical addresses only. Access widths and permissions are per window.
use vgbl::hal::Region;
use vgbl_diag_abstractions::ResetType;
use vgbl_diag_abstractions::hal::{FlashBank, MemoryMap, MemoryRegion, MemoryWindow};

pub const FLASH_START: u64 = FLASH_REGIONS[0].address as u64;
pub const FLASH_END: u64 = FLASH_REGIONS[FLASH_REGIONS.len() - 1].end() as u64;
pub const SRAM_START: u64 = 0x2000_0000;
pub const SRAM_END: u64 = 0x2002_0000;
pub const FLASH_WRITE_ALIGN: usize = 4;
pub const FLASH_MAX_WRITE: usize = 1024;

/// Shared by the hardware flash driver and diagnostic constraints.
pub const FLASH_REGIONS: [Region; 3] = [
    Region {
        address: 0x0800_0000,
        sector_size: 16 * 1024,
        count: 4,
    },
    Region {
        address: 0x0801_0000,
        sector_size: 64 * 1024,
        count: 1,
    },
    Region {
        address: 0x0802_0000,
        sector_size: 128 * 1024,
        count: 3,
    },
];

const fn sectors() -> [MemoryRegion; 8] {
    let mut sectors = [MemoryRegion {
        address: 0,
        size: 0,
    }; 8];
    let mut group = 0;
    let mut index = 0;
    while group < FLASH_REGIONS.len() {
        let region = FLASH_REGIONS[group];
        let mut sector = 0;
        while sector < region.count {
            sectors[index] = MemoryRegion {
                address: (region.address + sector * region.sector_size) as u64,
                size: region.sector_size as u64,
            };
            index += 1;
            sector += 1;
        }
        group += 1;
    }
    sectors
}

pub const FLASH_SECTORS: [MemoryRegion; 8] = sectors();
const FLASH: [FlashBank<'static>; 1] = [FlashBank {
    region: MemoryRegion {
        address: FLASH_START,
        size: FLASH_END - FLASH_START,
    },
    sectors: &FLASH_SECTORS,
    write_alignment: FLASH_WRITE_ALIGN,
    max_write_size: FLASH_MAX_WRITE,
}];

const fn window(
    address: u64,
    size: u64,
    readable: bool,
    writable: bool,
    width: usize,
) -> MemoryWindow {
    MemoryWindow {
        region: MemoryRegion { address, size },
        readable,
        writable,
        width,
    }
}
// SRAM, boot ROM; GPIO A/B/C/H (IDR read-only, BSRR write-only);
// RCC defined registers excluding reserved holes; CPU/debug identification.
// MMIO is word-aligned and word-sized. No access spans separate windows.
const MEMORY: [MemoryWindow; 32] = [
    window(SRAM_START, SRAM_END - SRAM_START, true, true, 1),
    window(0x1fff_0000, 0x7800, true, false, 1),
    window(0x40020000, 16, true, true, 4),
    window(0x40020010, 4, true, false, 4),
    window(0x40020014, 4, true, true, 4),
    window(0x40020018, 4, false, true, 4),
    window(0x4002001c, 12, true, true, 4),
    window(0x40020400, 16, true, true, 4),
    window(0x40020410, 4, true, false, 4),
    window(0x40020414, 4, true, true, 4),
    window(0x40020418, 4, false, true, 4),
    window(0x4002041c, 12, true, true, 4),
    window(0x40020800, 16, true, true, 4),
    window(0x40020810, 4, true, false, 4),
    window(0x40020814, 4, true, true, 4),
    window(0x40020818, 4, false, true, 4),
    window(0x4002081c, 12, true, true, 4),
    window(0x40021c00, 16, true, true, 4),
    window(0x40021c10, 4, true, false, 4),
    window(0x40021c14, 4, true, true, 4),
    window(0x40021c18, 4, false, true, 4),
    window(0x40021c1c, 12, true, true, 4),
    window(0x40023800, 28, true, true, 4),
    window(0x40023820, 8, true, true, 4),
    window(0x40023830, 12, true, true, 4),
    window(0x40023840, 8, true, true, 4),
    window(0x40023850, 12, true, true, 4),
    window(0x40023860, 8, true, true, 4),
    window(0x40023870, 8, true, true, 4),
    window(0x40023880, 24, true, true, 4),
    window(0xe000ed00, 4, true, false, 4),
    window(0xe0042000, 4, true, false, 4),
];

pub fn chip_constraints() -> MemoryMap<'static> {
    MemoryMap::new(&FLASH, &MEMORY, &[ResetType::Hard]).expect("STM32F446RE map must be valid")
}
