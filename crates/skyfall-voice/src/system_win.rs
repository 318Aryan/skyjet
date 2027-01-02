//! What the engine asks Windows for.
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

/// Lets Windows take back the memory that is not in use just now.
pub fn give_back() { if let Err(e) = unsafe { K32EmptyWorkingSet(GetCurrentProcess()) }.ok() { tracing::warn!("memory was not given back: {e}") } }

/// Memory that can be had without swapping; 0 if Windows does not tell.
pub fn free_memory() -> u64 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() { m.ullAvailPhys.min(m.ullAvailPageFile) } else { 0 }
}

pub fn calm() { unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); } }
