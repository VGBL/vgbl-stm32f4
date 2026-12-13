/* Sectors 0-1 hold the 1 KiB copyup stub, 12-byte header and RAM-linked bootloader. */
MEMORY
{
  FLASH : ORIGIN = 0x20000000, LENGTH = 31K - 12
  RAM   : ORIGIN = 0x20007C00, LENGTH = 97K
}
