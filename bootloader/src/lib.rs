#![no_std]
#[cfg(target_arch = "arm")]
pub mod boot_request;
pub mod channel;
#[cfg(target_arch = "arm")]
pub mod clock;
#[cfg(target_arch = "arm")]
pub mod serial;
#[cfg(test)]
extern crate std;
