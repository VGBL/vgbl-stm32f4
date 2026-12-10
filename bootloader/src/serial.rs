use embedded_hal_nb::serial::{ErrorKind, ErrorType, Read, Write};
use stm32f4xx_hal::pac::{GPIOA, RCC, USART2};
use vgbl_stm32f4_bootloader::channel::SerialPort;

const BAUD: u32 = 115_200;
const SR: usize = 0x00;
const DR: usize = 0x04;
const BRR: usize = 0x08;
const CR1: usize = 0x0C;
const USART_ERROR: u32 = 0x0F;
const RX_READY: u32 = 1 << 5;
const TX_COMPLETE: u32 = 1 << 6;
const TX_READY: u32 = 1 << 7;

/// USART2 on PA2/PA3, 115200 8N1. Only raw byte I/O lives here.
pub struct BoardSerial {
    _usart: USART2,
    _pins: GPIOA,
}
impl BoardSerial {
    pub fn new(usart: USART2, pins: GPIOA, apb1_hz: u32) -> Self {
        // SAFETY: USART2 and GPIOA are owned by this board. RCC clock-enable bits
        // are updated after clock setup; no interrupt handlers access them.
        unsafe {
            let rcc = RCC::ptr().addr();
            update(rcc + 0x30, 0, 1);
            update(rcc + 0x40, 0, 1 << 17);
            read(rcc + 0x40);
            let gpio = GPIOA::ptr().addr();
            update(gpio + 0x20, 0xFF << 8, 0x77 << 8);
            update(gpio, 0xF << 4, 0xA << 4);
            let base = USART2::ptr().addr();
            write(base + BRR, (apb1_hz + BAUD / 2) / BAUD);
            write(base + CR1, (1 << 13) | (1 << 3) | (1 << 2));
        }
        Self {
            _usart: usart,
            _pins: pins,
        }
    }
}
impl ErrorType for BoardSerial {
    type Error = ErrorKind;
}
impl Read<u8> for BoardSerial {
    fn read(&mut self) -> nb::Result<u8, ErrorKind> {
        let base = USART2::ptr().addr();
        // SAFETY: exclusive peripheral ownership. SR followed by DR clears errors.
        let status = unsafe { read(base + SR) };
        if status & USART_ERROR != 0 {
            unsafe {
                read(base + DR);
            }
            let error = if status & (1 << 3) != 0 {
                ErrorKind::Overrun
            } else if status & 1 != 0 {
                ErrorKind::Parity
            } else if status & (1 << 1) != 0 {
                ErrorKind::FrameFormat
            } else {
                ErrorKind::Noise
            };
            return Err(nb::Error::Other(error));
        }
        if status & RX_READY == 0 {
            return Err(nb::Error::WouldBlock);
        }
        Ok(unsafe { read(base + DR) } as u8)
    }
}
impl Write<u8> for BoardSerial {
    fn write(&mut self, byte: u8) -> nb::Result<(), ErrorKind> {
        let base = USART2::ptr().addr();
        // SAFETY: exclusive peripheral ownership; TXE means DR accepts a byte.
        if unsafe { read(base + SR) } & TX_READY == 0 {
            return Err(nb::Error::WouldBlock);
        }
        unsafe {
            write(base + DR, u32::from(byte));
        }
        Ok(())
    }
    fn flush(&mut self) -> nb::Result<(), ErrorKind> {
        // SAFETY: read-only status access; TC includes the shift register.
        if unsafe { read(USART2::ptr().addr() + SR) } & TX_COMPLETE != 0 {
            Ok(())
        } else {
            Err(nb::Error::WouldBlock)
        }
    }
}
impl SerialPort for BoardSerial {
    fn shutdown(&mut self) {
        // SAFETY: the response has drained and this object owns the UART and pins.
        unsafe {
            write(USART2::ptr().addr() + CR1, 0);
            update(RCC::ptr().addr() + 0x40, 1 << 17, 0);
            update(GPIOA::ptr().addr(), 0xF << 4, 0);
            update(GPIOA::ptr().addr() + 0x20, 0xFF << 8, 0);
        }
    }
}
unsafe fn read(address: usize) -> u32 {
    unsafe { (address as *const u32).read_volatile() }
}
unsafe fn write(address: usize, value: u32) {
    unsafe { (address as *mut u32).write_volatile(value) }
}
unsafe fn update(address: usize, clear: u32, set: u32) {
    unsafe {
        write(address, (read(address) & !clear) | set);
    }
}
