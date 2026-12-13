pub use crate::hal::memory::chip_constraints;
use vgbl_diag_abstractions::enforcement::{Enforced, Policy, TransferContext};
use vgbl_diag_abstractions::hal::MemoryMap;

/// Both UDS and future protocol adapters should receive this composed engine.
pub fn configure<E: TransferContext, P: Policy<E>>(
    engine: E,
    policy: P,
) -> Enforced<E, P, MemoryMap<'static>> {
    Enforced::new(engine, policy, chip_constraints())
}
