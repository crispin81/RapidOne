//! cpucheck.dll: asks the processor, for setup.exe, whether it can run the standard RapidOne.
//!
//! The ONNX Runtime built into the standard RapidOne.exe needs the "x86-64-v3" features (AVX2, BMI2 and the
//! ones that came with them, about 2013 on) and stops Windows from opening the app without them. setup.exe
//! (legacy.nsh) installs RapidOne Legacy only when this says a clear "no".
//!
//! 32-bit, as NSIS's installers are; no dependencies. Built by scripts/build-cpucheck.sh.
#![allow(non_snake_case)]

#[cfg(target_arch = "x86")]
use std::arch::x86::__cpuid;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::__cpuid;

/// The check itself went wrong: the installer then installs the standard version.
pub const UNKNOWN: i32 = 0;
pub const STANDARD: i32 = 1;
pub const LEGACY: i32 = 2;

pub fn check() -> i32 {
    std::panic::catch_unwind(|| {
        // Includes whether Windows itself has AVX switched on, which the standard version needs too.
        let ok = std::is_x86_feature_detected!("avx2")
            && std::is_x86_feature_detected!("bmi1")
            && std::is_x86_feature_detected!("bmi2")
            && std::is_x86_feature_detected!("fma")
            && std::is_x86_feature_detected!("f16c")
            && std::is_x86_feature_detected!("lzcnt")
            && std::is_x86_feature_detected!("movbe");
        if ok { STANDARD } else { LEGACY }
    })
    .unwrap_or(UNKNOWN)
}

/// The processor's own name, such as "AMD A10-7700K Radeon R7, 10 Compute Cores 4C+6G".
#[allow(unused_unsafe)] // __cpuid is a safe function from Rust 1.94
pub fn name() -> String {
    let mut bytes = vec![];
    unsafe {
        if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
            for leaf in 0x8000_0002u32..=0x8000_0004 {
                let r = __cpuid(leaf);
                for part in [r.eax, r.ebx, r.ecx, r.edx] {
                    bytes.extend_from_slice(&part.to_le_bytes());
                }
            }
        }
    }
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `out` takes up to `len` UTF-16 units, the closing zero included.
///
/// # Safety
/// `out` must point to `len` writable units, or be null.
#[no_mangle]
pub unsafe extern "system" fn CpuCheck(out: *mut u16, len: i32) -> i32 {
    if !out.is_null() && len > 0 {
        let mut text: Vec<u16> = name().encode_utf16().take(len as usize - 1).collect();
        text.push(0);
        std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len());
    }
    check()
}
