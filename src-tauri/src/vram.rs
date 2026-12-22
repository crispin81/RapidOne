//! Free graphics memory, checked before GPU (Smarter) Remove loads (21 Dec 2026). On 20 Dec a
//! removal on a 16 GB card failed with "vkAllocateMemory failed with VK_ERROR_OUT_OF_DEVICE_MEMORY"
//! (other programs and RapidOne's own screen had ~12 GB in use), and after a WebGPU failure ONNX
//! Runtime's graphics device stays broken until RapidOne restarts (`removal::max_fill`). So the room
//! is checked first, and the person is asked instead of the fill failing.
//!
//! Linux only for now: Vulkan's memory budget (VK_EXT_memory_budget, any vendor). `heapBudget` is
//! what this process may use of the card's memory with everything else running counted, `heapUsage`
//! what it uses now, so budget - usage is what's free for a new allocation. A separate Vulkan
//! instance is made for the question and dropped at once. No Vulkan (or no budget extension): None,
//! and the removal goes ahead unchecked, as before.
//! Not checked on Windows or a Mac yet: their need wasn't measured with the full-size reference
//! (DirectML needs far more than WebGPU, and Windows moves the rest into system memory, slow
//! rather than failing; a Mac shares the computer's memory).

/// The graphics card's memory: free for a new allocation, and its size (bytes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub free: u64,
    pub total: u64,
}

/// The card ONNX Runtime's WebGPU (Dawn) or DirectML will use: a discrete card if there is one,
/// else an integrated one, else the first. Its biggest device-local heap (NVIDIA also lists a small
/// 256 MB window heap as device-local).
#[cfg(target_os = "linux")]
pub fn room() -> Option<Room> {
    use ash::vk;
    // SAFETY: the Vulkan loader is opened and every handle made here is destroyed before return;
    // the structs passed live for each call.
    unsafe {
        let entry = ash::Entry::load().ok()?;
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let instance = entry.create_instance(&vk::InstanceCreateInfo::default().application_info(&app), None).ok()?;
        let out = (|| {
            let devices = instance.enumerate_physical_devices().ok()?;
            let rank = |t: vk::PhysicalDeviceType| match t {
                vk::PhysicalDeviceType::DISCRETE_GPU => 0,
                vk::PhysicalDeviceType::INTEGRATED_GPU => 1,
                _ => 2,
            };
            let has_budget = |d: vk::PhysicalDevice| {
                instance
                    .enumerate_device_extension_properties(d)
                    .map(|exts| exts.iter().any(|e| e.extension_name_as_c_str().ok() == Some(ash::ext::memory_budget::NAME)))
                    .unwrap_or(false)
            };
            let dev = devices
                .iter()
                .copied()
                .filter(|&d| instance.get_physical_device_properties(d).api_version >= vk::API_VERSION_1_1)
                .min_by_key(|&d| rank(instance.get_physical_device_properties(d).device_type))?;
            if !has_budget(dev) {
                return None;
            }
            let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
            let mut props = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
            instance.get_physical_device_memory_properties2(dev, &mut props);
            let mp = props.memory_properties;
            let heaps = &mp.memory_heaps[..mp.memory_heap_count as usize];
            let i = (0..heaps.len()).filter(|&i| heaps[i].flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL)).max_by_key(|&i| heaps[i].size)?;
            Some(Room { free: budget.heap_budget[i].saturating_sub(budget.heap_usage[i]), total: heaps[i].size })
        })();
        instance.destroy_instance(None);
        out
    }
}

#[cfg(not(target_os = "linux"))]
pub fn room() -> Option<Room> {
    None
}

/// What GPU (Smarter) needs for a fill of `cells` 16 px latent cells (width/16 x height/16), full-size
/// reference, on top of what's in use before it loads (bytes). Measured on Linux (WebGPU over
/// Vulkan, RTX 5070 Ti, RapidOne closed) on 20-21 Dec: see `need_from_cells`'s test for the numbers.
/// `loaded_cells`: the biggest fill done since it last loaded (its weights and working memory are
/// already counted as in use, and ONNX Runtime's "bucket" cache keeps them), None if it isn't loaded.
pub fn need(cells: usize, loaded_cells: Option<usize>) -> u64 {
    match loaded_cells {
        None => need_from_cells(cells),
        Some(done) => need_from_cells(cells).saturating_sub(need_from_cells(done)),
    }
}

/// Peak added by a first fill, in bytes: BASE plus PER_CELL a latent cell, at most CAP. Measured on
/// 21 Dec (examples/gpumax_check, nvidia-smi every 0.2 s, desktop and RapidOne's dev app at 4.4 GB
/// before it): 1408x256 (1408 cells) 6.8 GB, 1152x720 (3240) 8.3, 848x1024 (3392) 9.2, 1408x640
/// (3520) 9.2, 1408x880 (4840) 9.2; and 20 Dec, 1024x1248 (4992) 9.2. It levels off rather than
/// growing with the area (ONNX Runtime's "bucket" cache rounds its buffers up), so CAP is the
/// measured top plus a little.
fn need_from_cells(cells: usize) -> u64 {
    (BASE + PER_CELL * cells as u64).min(CAP)
}
const MB: u64 = 1 << 20;
/// Weights (3.9 GB transformer, VAE) and the fixed part of the working memory.
const BASE: u64 = 5130 * MB;
/// The working memory that grows with the picture, up to CAP.
const PER_CELL: u64 = 1220 * 1024;
/// The most a fill was measured to add (9165 MB at 1408x880), rounded up.
const CAP: u64 = 9300 * MB;

/// Kept free on top of the estimate: the screen, other programs and the estimate's own error move by
/// a few hundred MB between the check and the fill.
pub const MARGIN: u64 = 512 * MB;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn need_covers_measured_peaks() {
        // (cells, MB added on top of what was in use before loading), measured 20-21 Dec.
        for (cells, mb) in [(1408u64, 6792u64), (3240, 8338), (3392, 9156), (3520, 9154), (4840, 9165), (4992, 9200)] {
            let n = need(cells as usize, None) >> 20;
            assert!(n >= mb, "{cells} cells: {n} MB estimated, {mb} measured");
            assert!(n < mb + 1024, "{cells} cells: {n} MB estimated, {mb} measured (too cautious)");
        }
    }

    #[test]
    fn loaded_needs_only_the_growth() {
        assert_eq!(need(1000, Some(2000)), 0);
        assert_eq!(need(2000, Some(1000)), 1000 * PER_CELL);
        assert_eq!(need(6000, Some(5000)), 0); // both at CAP
    }
}
