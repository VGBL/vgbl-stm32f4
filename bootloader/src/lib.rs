#![no_std]
pub mod board;
pub mod channel;
pub mod diagnostic_platform;
pub mod hal;
pub mod user_policy;

#[cfg(test)]
extern crate std;
#[cfg(test)]
#[path = "../test/mod.rs"]
mod tests;
