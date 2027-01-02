//! What the engine asks Windows for.
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

/// Lets Windows take back the memory that is not in use just now.
pub fn give_back() { if let Err(e) = unsafe { K32EmptyWorkingSet(GetCurrentProcess()) }.ok() { tracing::warn!("memory was not given back: {e}") } }

pub fn calm() { unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); } }
