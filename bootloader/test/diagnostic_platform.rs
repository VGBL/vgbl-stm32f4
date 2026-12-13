use crate::diagnostic_platform::{chip_constraints, configure};
use crate::hal::memory::*;
use vgbl_diag_abstractions::hal::MemoryRegion;

use vgbl_diag_abstractions::enforcement::{Platform, Request, TransferContext};
use vgbl_diag_abstractions::{Error, TransferRequest};

#[test]
fn configured_engine_enforces_chip_and_user_policy_through_uds() {
    use core::task::Poll;
    use vgbl_diag_abstractions::example_policy::{ExamplePolicy, SessionPermissions};
    use vgbl_diag_abstractions::uds::{Buffers, Timing, UdsSession};
    use vgbl_diag_abstractions::{
        Context, Delivery, DiagnosticEngine, OperationResult, SessionChange, TransferDirection,
        TransferLimits,
    };
    struct Engine;
    struct Session {
        unlocked: bool,
    }
    impl SessionPermissions for Session {
        fn may_program(&self, _: u64) -> bool {
            self.unlocked
        }
        fn may_write_memory(&self, _: u64) -> bool {
            false
        }
    }
    impl DiagnosticEngine for Engine {
        type GlobalContext = usize;
        type SessionContext = Session;
        type DataId = ();
        fn transfer_limits(
            &self,
            direction: TransferDirection,
            _: TransferRequest,
        ) -> Result<TransferLimits, Error> {
            let max_block_data = match direction {
                TransferDirection::Download => 4096,
                TransferDirection::Upload => 1024,
            };
            Ok(TransferLimits {
                max_block_data,
                alignment: 1,
            })
        }

        fn programming_begin(
            &mut self,
            c: Context<'_, Self>,
            _: TransferRequest,
        ) -> OperationResult<()> {
            *c.global += 1;
            Poll::Ready(Ok(()))
        }
        fn read_begin(&mut self, c: Context<'_, Self>, _: TransferRequest) -> OperationResult<()> {
            *c.global += 1;
            Poll::Ready(Ok(()))
        }
        fn session_changed(
            &mut self,
            _: Context<'_, Self>,
            _: SessionChange,
        ) -> OperationResult<()> {
            Poll::Ready(Ok(()))
        }
    }
    impl TransferContext for Engine {}
    let mut e = configure(
        Engine,
        ExamplePolicy::application_only(range(0x0802_0000, FLASH_END - 0x0802_0000)),
    );
    let mut g = 0;
    let mut s = Session { unlocked: true };
    let mut rx = [0; 1024];
    let mut tx = [0; 1024];
    let mut prx = [0; 1024];
    let mut ptx = [0; 1024];
    let mut uds = UdsSession::new(
        &[],
        Buffers {
            request: &mut rx,
            response: &mut tx,
            replay_request: &mut prx,
            replay_response: &mut ptx,
        },
        Timing::default(),
    )
    .unwrap();
    for request in [
        &b"\x34\x00\x14\x20\x00\x00\x00\x04"[..], // Download to SRAM.
        &b"\x35\x00\x14\x20\x00\x00\x00\x04"[..], // Upload from SRAM.
        &b"\x34\x00\x14\x08\x00\x00\x00\x04"[..], // Policy-protected boot.
        &b"\x23\x14\x40\x02\x38\x28\x04"[..],     // Reserved RCC gap.
        &b"\x3d\x14\x08\x02\x00\x00\x04\x01\x02\x03\x04"[..], // Raw flash write.
    ] {
        uds.request(&mut e, &mut g, &mut s, request, false, 0)
            .unwrap();
        assert_eq!(uds.response(), Some(&[0x7f, request[0], 0x31][..]));
        uds.response_complete(&mut e, &mut g, &mut s, Delivery::Sent, 0)
            .unwrap();
    }
    assert_eq!(g, 0);
    uds.request(
        &mut e,
        &mut g,
        &mut s,
        b"\x34\x00\x14\x08\x02\x00\x00\x04",
        false,
        0,
    )
    .unwrap();
    assert_eq!(uds.response(), Some(&[0x74, 0x20, 0x03, 0xfe][..]));
    assert_eq!(g, 1);

    // Start a fresh session using the board policy. The same boot-sector
    // request denied above now reaches the mock engine without a grant.
    uds.response_complete(&mut e, &mut g, &mut s, Delivery::Sent, 0)
        .unwrap();
    uds.disconnect();
    uds.poll(&mut e, &mut g, &mut s, 1).unwrap();
    let mut board = crate::user_policy::configure(Engine);
    s.unlocked = false;
    for request in [
        &b"\x34\x00\x14\x20\x00\x00\x00\x04"[..],
        &b"\x3d\x14\x08\x02\x00\x00\x04\x01\x02\x03\x04"[..],
    ] {
        uds.request(&mut board, &mut g, &mut s, request, false, 2)
            .unwrap();
        assert_eq!(uds.response(), Some(&[0x7f, request[0], 0x31][..]));
        uds.response_complete(&mut board, &mut g, &mut s, Delivery::Sent, 2)
            .unwrap();
    }
    assert_eq!(g, 1);
    uds.request(
        &mut board,
        &mut g,
        &mut s,
        b"\x34\x00\x14\x08\x00\x00\x00\x04",
        false,
        3,
    )
    .unwrap();
    assert_eq!(uds.response(), Some(&[0x74, 0x20, 0x03, 0xfe][..]));
    assert_eq!(g, 2);
}

fn range(address: u64, size: u64) -> MemoryRegion {
    MemoryRegion { address, size }
}
fn transfer(address: u64, size: u64) -> TransferRequest {
    TransferRequest {
        region: range(address, size),
        compression: 0,
        encryption: 0,
    }
}

#[test]
fn downloads_and_uploads_only_cover_actual_flash() {
    let map = chip_constraints();
    for r in [
        transfer(FLASH_START, 4),
        transfer(FLASH_END - 4, 4),
        transfer(FLASH_START, FLASH_END - FLASH_START),
    ] {
        assert_eq!(map.check(Request::<()>::ProgrammingBegin(r)), Ok(()));
        assert_eq!(map.check(Request::<()>::ReadBegin(r)), Ok(()));
    }
    for r in [
        transfer(FLASH_END - 4, 8),
        transfer(0, 4),
        transfer(SRAM_START, 4),
        transfer(0x4002_0000, 4),
        transfer(u64::MAX - 1, 4),
        transfer(FLASH_START, 0),
    ] {
        assert_eq!(
            map.check(Request::<()>::ProgrammingBegin(r)),
            Err(Error::OutOfRange)
        );
        assert_eq!(
            map.check(Request::<()>::ReadBegin(r)),
            Err(Error::OutOfRange)
        );
    }
    assert_eq!(
        map.check(Request::<()>::ProgrammingBegin(transfer(
            FLASH_START + 1,
            4
        ))),
        Err(Error::OutOfRange)
    );
    assert_eq!(
        map.check(Request::<()>::ReadBegin(transfer(FLASH_START + 1, 1))),
        Ok(())
    );
}

#[test]
fn memory_bounds_access_directions_and_register_holes_are_enforced() {
    let map = chip_constraints();
    for r in [
        range(FLASH_START, 4),
        range(SRAM_START, 4),
        range(SRAM_END - 1, 1),
        range(0x1fff_0000, 4),
        range(0x4002_0010, 4),
        range(0x4002_3800, 4),
        range(0xe000_ed00, 4),
    ] {
        assert_eq!(map.check(Request::<()>::MemoryRead(r)), Ok(()), "{r:?}");
    }
    for r in [
        range(SRAM_END - 1, 2),
        range(FLASH_END, 1),
        range(0x2200_0000, 4),
        range(0x4002_3828, 4),
        range(0x4002_0028, 4),
        range(0x4002_0011, 4),
        range(0x4002_0010, 1),
        range(0x4002_0018, 4),
        range(0x1fff_7800, 4),
    ] {
        assert_eq!(
            map.check(Request::<()>::MemoryRead(r)),
            Err(Error::OutOfRange),
            "{r:?}"
        );
    }
    assert_eq!(
        map.check(Request::<()>::MemoryWrite(range(SRAM_START, 4), &[1; 4])),
        Ok(())
    );
    assert_eq!(
        map.check(Request::<()>::MemoryWrite(range(0x4002_0018, 4), &[1; 4])),
        Ok(())
    );
    for address in [FLASH_START, 0x1fff_0000, 0xe000_ed00, 0x4002_0010] {
        assert_eq!(
            map.check(Request::<()>::MemoryWrite(range(address, 4), &[1; 4])),
            Err(Error::OutOfRange)
        );
    }
}

#[test]
fn erase_uses_real_sector_geometry_and_driver_limits() {
    let map = chip_constraints();
    assert_eq!(
        map.erase_footprint(range(FLASH_START + 1, 1)),
        Ok(range(FLASH_START, 16 * 1024))
    );
    assert_eq!(
        map.erase_footprint(range(0x0800_ffff, 2)),
        Ok(range(0x0800_c000, 0x14000))
    );
    assert_eq!(
        map.erase_footprint(range(0x0807_ffff, 1)),
        Ok(range(0x0806_0000, 0x20000))
    );
    assert_eq!(
        map.programming_limits(range(FLASH_START, 4))
            .unwrap()
            .alignment,
        FLASH_WRITE_ALIGN
    );
    assert_eq!(
        map.programming_limits(range(FLASH_START, 4))
            .unwrap()
            .max_block_data,
        FLASH_MAX_WRITE
    );
    assert_eq!(
        map.check(Request::<()>::ProgrammingWrite(
            range(FLASH_START, 1028),
            &[0; 1028]
        )),
        Err(Error::OutOfRange)
    );
}
