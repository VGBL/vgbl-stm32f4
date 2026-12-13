# vgbl-stm32f4

This workspace runs [VGBL](https://github.com/VGBL/vgbl) on the STM32F446RE. `xtask` builds the flash image, and `copyup` loads the bootloader into RAM at startup by default. The bootloader serves UDS over UART with COBS or CAN with ISO-TP.
