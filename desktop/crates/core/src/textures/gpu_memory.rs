//! How much memory the graphics cards have.

use crate::prelude::*;

/// The memory a texture estimate is compared with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuMemory {
    /// What Windows grants one process on the card in use.
    Budget { name: String, budget: u64, bytes: Option<u64> },
    /// Several cards, and no telling which one a game will use.
    Range { name: String, count: usize, sampled: usize, min_budget: u64, max_budget: u64 },
    /// The size of the card; its budget could not be read.
    Capacity { name: String, bytes: u64 },
    /// The largest size in the registry, without telling cards apart.
    Registry { name: String, bytes: u64 },
}

impl GpuMemory {
    pub fn name(&self) -> &str {
        match self {
            Self::Budget { name, .. } | Self::Range { name, .. } | Self::Capacity { name, .. } | Self::Registry { name, .. } => name,
        }
    }
    /// The bytes to measure an estimate against.
    pub fn limit(&self) -> u64 {
        match self {
            Self::Budget { budget, .. } => *budget,
            Self::Range { min_budget, .. } => *min_budget,
            Self::Capacity { bytes, .. } | Self::Registry { bytes, .. } => *bytes,
        }
    }
}

/// A hardware graphics card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adapter {
    pub name: String,
    pub vendor_id: u32,
    pub device_id: u32,
    /// Tells two identical cards apart until the next restart.
    pub luid: u64,
    /// Dedicated memory.
    pub bytes: u64,
    pub budget: Option<u64>,
    /// `32.0.15.9212`, from the driver.
    pub driver_version: Option<String>,
}

pub const NVIDIA: u32 = 0x10de;
pub const AMD: u32 = 0x1002;
pub const INTEL: u32 = 0x8086;

/// The hardware cards in the order DXGI lists them. Empty when DXGI fails.
pub fn adapters() -> Vec<Adapter> {
    todo!()
}

pub fn read() -> Option<GpuMemory> {
    todo!()
}
