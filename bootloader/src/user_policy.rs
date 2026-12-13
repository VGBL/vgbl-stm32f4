//! STM32F4 board selection for the diagnostic engine.

use crate::diagnostic_platform;
use vgbl_diag_abstractions::enforcement::{Enforced, Policy, Request, TransferContext};
use vgbl_diag_abstractions::hal::MemoryMap;
use vgbl_diag_abstractions::{DiagnosticEngine, Error};

/// Allow every operation accepted by the chip, including programming sector 0.
/// The engine still enforces transaction ownership and operation sequencing.
#[derive(Clone, Copy, Debug, Default)]
pub struct UserPolicy;

impl<E: DiagnosticEngine> Policy<E> for UserPolicy {
    fn check(
        &self,
        _global: &E::GlobalContext,
        _session: &E::SessionContext,
        _request: Request<'_, E::DataId>,
        _now_ms: u64,
    ) -> Result<(), Error> {
        Ok(())
    }
}

/// Apply the board's user policy after the STM32F446RE platform checks.
pub fn configure<E: TransferContext>(engine: E) -> Enforced<E, UserPolicy, MemoryMap<'static>> {
    diagnostic_platform::configure(engine, UserPolicy)
}
