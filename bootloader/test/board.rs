use crate::board::{BOOT_RANGE, BootFlash, FLASH_END};

#[test]
fn only_boot_sector_changes_require_verification() {
    let mut boot = BootFlash::default();
    assert_eq!(BOOT_RANGE, 0x0800_0000..0x0800_8000);
    assert_eq!(crate::board::APPLICATION_START, 0x0802_0000);
    for range in [
        BOOT_RANGE.end..FLASH_END as usize,
        BOOT_RANGE.start..BOOT_RANGE.start,
    ] {
        boot.begin(range, || unreachable!());
        assert!(!boot.at_risk());
        boot.finish(|| unreachable!());
    }

    boot.begin(BOOT_RANGE.end - 4..BOOT_RANGE.end + 4, || 42);
    assert!(boot.at_risk());
    boot.finish(|| 42);
    assert!(!boot.at_risk());
}

#[test]
fn boot_must_be_restored_before_reset_even_after_retry() {
    let mut boot = BootFlash::default();
    boot.begin(BOOT_RANGE, || 42);
    boot.finish(|| 0);
    assert!(boot.at_risk());

    boot.begin(BOOT_RANGE.start..BOOT_RANGE.start + 4, || unreachable!());
    boot.finish(|| 1);
    boot.begin(BOOT_RANGE.end..FLASH_END as usize, || unreachable!());
    boot.finish(|| unreachable!());
    assert!(boot.at_risk());

    boot.begin(BOOT_RANGE, || unreachable!());
    boot.finish(|| 0);
    boot.begin(BOOT_RANGE, || unreachable!());
    boot.finish(|| 42);
    assert!(!boot.at_risk());
}
