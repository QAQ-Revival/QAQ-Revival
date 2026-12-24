//! How the NVIDIA driver presents Vulkan. The setting decides whether a D3D12 device exists for the
//! Vulkan path of EFMI to run Mods on. It is only read here, never written.

use std::sync::OnceLock;

use crate::{
    games::enhance::nvapi::Session,
    prelude::*,
    textures::gpu_memory::{NVIDIA, adapters},
};

/// "Vulkan/OpenGL present method" in NVIDIA's control panel.
const PRESENT_METHOD: u32 = 0x20d690f8;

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

/// Endfield's own value, or the global one.
fn setting() -> Result<Option<u32>> {
    Session::with(|session| {
        let value = |profile| session.value(profile, PRESENT_METHOD).map(|found| found.value);
        Ok(session.application("Endfield.exe").and_then(value).or_else(|| session.global().and_then(value)))
    })
}

pub fn read() -> PresentMethod {
    let cards = adapters();
    let Some(card) = cards.iter().find(|card| card.vendor_id == NVIDIA) else {
        let vendor = if cards.is_empty() { Vendor::Unknown } else { Vendor::Other };
        let names: Vec<_> = cards.into_iter().map(|card| card.name).collect();
        return PresentMethod { vendor, gpu: Some(names.join(", ")), value: None };
    };
    match setting() {
        Ok(value) => PresentMethod { vendor: Vendor::Nvidia, gpu: Some(card.name.clone()), value },
        Err(error) => {
            warn!("the driver's present method is unknown: {error:#}");
            PresentMethod::default()
        }
    }
}

/// The vendor of the graphics card. It does not change while the manager runs, so only an unknown
/// answer is asked again.
pub fn vendor() -> Vendor {
    static VENDOR: OnceLock<Vendor> = OnceLock::new();
    if let Some(vendor) = VENDOR.get() {
        return *vendor;
    }
    let cards = adapters();
    if cards.is_empty() {
        return Vendor::Unknown;
    }
    let nvidia = cards.iter().any(|card| card.vendor_id == NVIDIA);
    *VENDOR.get_or_init(|| if nvidia { Vendor::Nvidia } else { Vendor::Other })
}
