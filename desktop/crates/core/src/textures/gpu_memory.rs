//! The graphics cards and how much memory they have.

use windows::{
    Win32::{
        Graphics::Dxgi::{
            CreateDXGIFactory1, DXGI_ADAPTER_FLAG_REMOTE, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
            DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter1, IDXGIAdapter3, IDXGIDevice, IDXGIFactory1,
        },
        System::Registry::{HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_QWORD, RRF_RT_REG_SZ, RegGetValueW},
    },
    core::{HSTRING, Interface},
};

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
    /// What Windows grants one process.
    pub budget: Option<u64>,
    /// `32.0.15.9212`, from the driver.
    pub driver_version: Option<String>,
}

pub const NVIDIA: u32 = 0x10de;
pub const AMD: u32 = 0x1002;
pub const INTEL: u32 = 0x8086;

fn wide_text(units: &[u16]) -> String {
    let end = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end]).trim().to_owned()
}

fn describe(adapter: &IDXGIAdapter1) -> windows::core::Result<Option<Adapter>> {
    // SAFETY: plain calls on a live object; the output structures are ours.
    unsafe {
        let description = adapter.GetDesc1()?;
        if description.Flags & (DXGI_ADAPTER_FLAG_REMOTE.0 | DXGI_ADAPTER_FLAG_SOFTWARE.0) as u32 != 0 {
            return Ok(None);
        }
        let mut memory = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        // Only the budget: the usage would be this process's own.
        let budget = adapter
            .cast::<IDXGIAdapter3>()
            .and_then(|adapter| adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut memory))
            .map(|()| memory.Budget);
        let driver = adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok();
        Ok(Some(Adapter {
            name: wide_text(&description.Description),
            vendor_id: description.VendorId,
            device_id: description.DeviceId,
            luid: (description.AdapterLuid.HighPart as u32 as u64) << 32 | u64::from(description.AdapterLuid.LowPart),
            bytes: description.DedicatedVideoMemory as u64,
            budget: budget.ok().filter(|budget| *budget > 0),
            driver_version: driver.map(|version| {
                let part = |shift: u32| version >> shift & 0xffff;
                format!("{}.{}.{}.{}", part(48), part(32), part(16), part(0))
            }),
        }))
    }
}

/// The hardware cards in the order DXGI lists them, also those without a display. Empty when
/// DXGI fails.
pub fn adapters() -> Vec<Adapter> {
    // SAFETY: creates an object without parameters.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return Vec::new() };
    let mut found: Vec<Adapter> = Vec::new();
    for index in 0.. {
        // SAFETY: fails with DXGI_ERROR_NOT_FOUND behind the last card.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else { break };
        match describe(&adapter) {
            // A card can be listed twice.
            Ok(Some(adapter)) if adapter.luid == 0 || found.iter().all(|other| other.luid != adapter.luid) => found.push(adapter),
            Ok(_) => {}
            Err(_) => return Vec::new(),
        }
    }
    found
}

/// Picks the card an estimate is compared with. The first one is the one the manager draws on,
/// unless another of the same model makes that a guess.
fn select(cards: &[Adapter]) -> Option<GpuMemory> {
    let first = cards.first()?;
    let same_model = |card: &&Adapter| (card.vendor_id, card.device_id) == (first.vendor_id, first.device_id);
    let is_unique = cards.len() == 1 || first.vendor_id != 0 && first.device_id != 0 && cards.iter().filter(same_model).count() == 1;
    if is_unique {
        if first.name.is_empty() {
            return None;
        }
        let (name, bytes) = (first.name.clone(), Some(first.bytes).filter(|bytes| *bytes > 0));
        return match first.budget {
            Some(budget) => Some(GpuMemory::Budget { name, budget, bytes }),
            None => bytes.map(|bytes| GpuMemory::Capacity { name, bytes }),
        };
    }
    let budgets: Vec<u64> = cards.iter().filter_map(|card| card.budget).collect();
    Some(GpuMemory::Range {
        name: if cards.iter().all(|card| card.name == first.name) { first.name.clone() } else { String::new() },
        count: cards.len(),
        sampled: budgets.len(),
        min_budget: *budgets.iter().min()?,
        max_budget: *budgets.iter().max()?,
    })
}

fn registry_value(key: &HSTRING, name: &str, kind: REG_ROUTINE_FLAGS, buffer: &mut [u8]) -> bool {
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer is as long as `length` says, and the names are terminated.
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key, &HSTRING::from(name), kind, None, Some(buffer.as_mut_ptr().cast()), Some(&mut length)).is_ok()
    }
}

/// The largest card by the size its driver wrote to the registry, exact also above 4 GB.
fn from_registry() -> Option<GpuMemory> {
    let class = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    (0..32)
        .filter_map(|index| {
            let key = HSTRING::from(format!(r"{class}\{index:04}"));
            let mut size = [0; 8];
            registry_value(&key, "HardwareInformation.qwMemorySize", RRF_RT_REG_QWORD, &mut size).then_some(())?;
            let mut name = [0; 512];
            let units: Vec<u16> = if registry_value(&key, "DriverDesc", RRF_RT_REG_SZ, &mut name) {
                name.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect()
            } else {
                Vec::new()
            };
            Some((wide_text(&units), u64::from_le_bytes(size)))
        })
        .max_by_key(|card| card.1)
        .filter(|card| card.1 > 0)
        .map(|(name, bytes)| GpuMemory::Registry { name, bytes })
}

pub fn read() -> Option<GpuMemory> {
    select(&adapters()).or_else(from_registry)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, device_id: u32, budget: Option<u64>) -> Adapter {
        Adapter { name: name.into(), vendor_id: NVIDIA, device_id, bytes: 16 << 30, budget, ..Default::default() }
    }

    #[test]
    fn the_card_the_manager_draws_on_counts_unless_there_are_two_of_it() {
        let first = card("RTX 5080", 1, Some(15 << 30));
        assert_eq!(
            select(&[first.clone(), card("RTX 5060", 2, Some(7 << 30))]),
            Some(GpuMemory::Budget { name: "RTX 5080".into(), budget: 15 << 30, bytes: Some(16 << 30) })
        );
        let twins = [first.clone(), card("RTX 5080", 1, None), card("RTX 5080", 1, Some(14 << 30))];
        assert_eq!(
            select(&twins),
            Some(GpuMemory::Range { name: "RTX 5080".into(), count: 3, sampled: 2, min_budget: 14 << 30, max_budget: 15 << 30 })
        );
        assert_eq!(select(&[card("RTX 5080", 1, None)]), Some(GpuMemory::Capacity { name: "RTX 5080".into(), bytes: 16 << 30 }));
        assert_eq!(select(&[]), None);
    }

    #[test]
    fn this_computer_can_be_asked() {
        for card in adapters() {
            assert!(card.vendor_id != 0 && card.driver_version.is_some());
        }
        from_registry();
    }
}
