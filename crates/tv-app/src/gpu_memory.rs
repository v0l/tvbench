#![allow(unsafe_code)]

use std::ffi::{c_int, c_uint, c_void};
use std::sync::OnceLock;

use crate::decode_attempts::DeviceReport;

#[repr(C)]
#[derive(Default)]
struct MemoryInfo {
    total: u64,
    free: u64,
    used: u64,
}

struct Nvml {
    count: unsafe extern "C" fn(*mut c_uint) -> c_int,
    by_index: unsafe extern "C" fn(c_uint, *mut *mut c_void) -> c_int,
    memory: unsafe extern "C" fn(*mut c_void, *mut MemoryInfo) -> c_int,
    _lib: libloading::Library,
}

fn load() -> Option<Nvml> {
    unsafe {
        let lib = libloading::Library::new("libnvidia-ml.so.1").ok()?;
        let init: libloading::Symbol<unsafe extern "C" fn() -> c_int> =
            lib.get(b"nvmlInit_v2\0").ok()?;
        if init() != 0 {
            return None;
        }
        let count = *lib
            .get::<unsafe extern "C" fn(*mut c_uint) -> c_int>(b"nvmlDeviceGetCount_v2\0")
            .ok()?;
        let by_index = *lib
            .get::<unsafe extern "C" fn(c_uint, *mut *mut c_void) -> c_int>(
                b"nvmlDeviceGetHandleByIndex_v2\0",
            )
            .ok()?;
        let memory = *lib
            .get::<unsafe extern "C" fn(*mut c_void, *mut MemoryInfo) -> c_int>(
                b"nvmlDeviceGetMemoryInfo\0",
            )
            .ok()?;
        Some(Nvml {
            count,
            by_index,
            memory,
            _lib: lib,
        })
    }
}

fn nvml() -> Option<&'static Nvml> {
    static NVML: OnceLock<Option<Nvml>> = OnceLock::new();
    NVML.get_or_init(load).as_ref()
}

pub fn cuda_devices() -> Vec<DeviceReport> {
    let Some(n) = nvml() else {
        return Vec::new();
    };
    let mut count: c_uint = 0;
    if unsafe { (n.count)(&mut count) } != 0 {
        return Vec::new();
    }
    (0..count)
        .filter_map(|i| {
            let mut handle: *mut c_void = std::ptr::null_mut();
            let mut info = MemoryInfo::default();
            unsafe {
                if (n.by_index)(i, &mut handle) != 0 || (n.memory)(handle, &mut info) != 0 {
                    return None;
                }
            }
            Some(DeviceReport {
                key: format!("cuda:{i}"),
                free_bytes: Some(info.free),
                total_bytes: Some(info.total),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_report_has_free_below_total() {
        for d in cuda_devices() {
            assert!(d.free_bytes.unwrap() <= d.total_bytes.unwrap(), "{d:?}");
            assert!(d.key.starts_with("cuda:"));
        }
    }
}
