use stm32f4xx_hal::pac::{PWR, RCC, RTC};

const MAGIC: u32 = 0x5647_424c;

/// One-shot application -> bootloader request. Reserves RTC backup registers 0/1.
/// These registers survive SYSRESETREQ; see STM32F446 RM0390, RTC backup registers.
pub struct BootRequest {
    _pwr: PWR,
    rtc: RTC,
}
impl BootRequest {
    pub fn new(pwr: PWR, rtc: RTC, rcc: &mut RCC) -> Self {
        rcc.apb1enr().modify(|_, w| w.pwren().set_bit());
        // Complete the peripheral clock enable before accessing PWR.
        let _ = rcc.apb1enr().read();
        pwr.cr().modify(|_, w| w.dbp().set_bit());
        while pwr.cr().read().dbp().bit_is_clear() {}
        Self { _pwr: pwr, rtc }
    }
    pub fn request(&mut self) {
        self.rtc.bkpr(0).write(|w| unsafe { w.bits(MAGIC) });
        self.rtc.bkpr(1).write(|w| unsafe { w.bits(!MAGIC) });
        cortex_m::asm::dsb();
    }
    pub fn take(&mut self) -> bool {
        let requested =
            self.rtc.bkpr(0).read().bits() == MAGIC && self.rtc.bkpr(1).read().bits() == !MAGIC;
        self.clear();
        requested
    }
    pub fn clear(&mut self) {
        self.rtc.bkpr(0).write(|w| unsafe { w.bits(0) });
        self.rtc.bkpr(1).write(|w| unsafe { w.bits(0) });
        cortex_m::asm::dsb();
    }
}
