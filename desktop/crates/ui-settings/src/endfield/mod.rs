//! EFMR and EFF, and the display of Endfield.

mod better;
mod eff;
pub mod efmr;
mod hdr;

use crate::registry::PageDef;

pub fn pages() -> Vec<PageDef> {
    efmr::pages().into_iter().chain(eff::pages()).chain([better::page(), hdr::page()]).collect()
}
