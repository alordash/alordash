#![cfg(target_arch = "x86_64")]
#![allow(
    clippy::missing_safety_doc,
    reason = "false positive for safe `#[target_feature]` functions"
)]

pub mod f32x8;
pub mod i32x8;
