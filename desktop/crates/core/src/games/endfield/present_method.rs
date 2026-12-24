//! How the NVIDIA driver presents Vulkan. The setting decides whether a D3D12 device exists for the
//! Vulkan path of EFMI to run Mods on. It is only read here, never written.

use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Vendor {
    #[default]
    Unknown,
    Nvidia,
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentMethod {
    pub vendor: Vendor,
    pub gpu: Option<String>,
    /// 0 prefers native, 1 prefers layering on a DXGI swap chain, 2 and nothing leave it to the driver.
    pub value: Option<u32>,
}

pub fn read() -> PresentMethod {
    todo!()
}

/// The vendor of the graphics card. It does not change while the manager runs, so only an unknown
/// answer is asked again.
pub fn vendor() -> Vendor {
    todo!()
}
