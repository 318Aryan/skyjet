//! What the engine asks macOS for.

/// Gives freed memory back to the system.
pub fn give_back() { unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0); } }
unsafe extern "C" { fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize; }

/// Work that may take longer, so that the live path stays quick.
pub fn calm() { unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0); } }
