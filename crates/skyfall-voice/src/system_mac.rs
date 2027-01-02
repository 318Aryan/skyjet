//! What the engine asks macOS for.

/// Gives freed memory back to the system.
pub fn give_back() { unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0); } }
unsafe extern "C" { fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize; }

/// Memory that can be had without swapping: free, unused and file pages.
pub fn free_memory() -> u64 {
    let value = |name: &std::ffi::CStr| {
        let (mut v, mut n) = (0u32, size_of::<u32>());
        let ok = unsafe { libc::sysctlbyname(name.as_ptr(), (&raw mut v).cast(), &mut n, std::ptr::null_mut(), 0) } == 0;
        if ok { u64::from(v) } else { 0 }
    };
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;
    (value(c"vm.page_free_count") + value(c"vm.page_pageable_external_count") + value(c"vm.page_purgeable_count")) * page
}

/// Work that may take longer, so that the live path stays quick.
pub fn calm() { unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0); } }

#[test]
fn some_memory_is_free() { assert!(free_memory() > 16 << 20, "{}", free_memory()); }
