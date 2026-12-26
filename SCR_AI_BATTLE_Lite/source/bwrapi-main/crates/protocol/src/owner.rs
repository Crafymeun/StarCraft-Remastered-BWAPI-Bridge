//! Places of a block shared with the game that one process at a time holds: a place keeps its owner, the process id with the
//! low half of the process's creation time above it, so a process that reuses the id of a gone one is another owner; 0 is free.
//! A process takes a free place with one compare-exchange, and the game frees the places of owners that are gone.

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed};

pub fn claim<'a>(places: impl IntoIterator<Item = &'a AtomicU64>, owner: u64) -> Option<usize> {
    places.into_iter().position(|place| place.compare_exchange(0, owner, AcqRel, Relaxed).is_ok())
}

/// True when this call freed the place.
pub fn reclaim(place: &AtomicU64, gone: impl Fn(u64) -> bool) -> bool {
    let owner = place.load(Acquire);
    owner != 0 && gone(owner) && place.compare_exchange(owner, 0, AcqRel, Relaxed).is_ok()
}

#[cfg(windows)]
mod process {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, FILETIME, HANDLE};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    fn created(process: HANDLE) -> Option<u32> {
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut creation, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
        (unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) } != 0).then_some(creation.dwLowDateTime)
    }

    pub fn this_process() -> u64 {
        static OWNER: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        *OWNER.get_or_init(|| {
            let created = created(unsafe { GetCurrentProcess() }).unwrap_or(0);
            u64::from(unsafe { GetCurrentProcessId() }) | u64::from(created) << 32
        })
    }

    /// A process that cannot be opened for a reason other than being gone (access) counts as there.
    pub fn gone(owner: u64) -> bool {
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, owner as u32) };
        if process == 0 {
            return bwrapi_memory::no_such_process(unsafe { GetLastError() });
        }
        let exited = bwrapi_memory::has_exited(process);
        let other = created(process).is_some_and(|created| created != (owner >> 32) as u32);
        unsafe { CloseHandle(process) };
        exited || other
    }
}

#[cfg(windows)]
pub use process::{gone, this_process};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_goes_to_one_owner_and_only_a_gone_owner_loses_it() {
        let places: Vec<AtomicU64> = (0..2).map(|_| AtomicU64::new(0)).collect();
        assert_eq!(claim(&places, 7), Some(0));
        assert_eq!(claim(&places, 8), Some(1));
        assert_eq!(claim(&places, 9), None);
        assert!(!reclaim(&places[0], |owner| owner == 8));
        assert!(reclaim(&places[1], |owner| owner == 8));
        assert!(!reclaim(&places[1], |_| true));
        assert_eq!(claim(&places, 9), Some(1));
    }

    #[cfg(windows)]
    #[test]
    fn this_process_is_there_and_its_id_with_another_creation_time_is_not() {
        let me = this_process();
        assert!(!gone(me));
        assert!(gone(me ^ 1 << 32));
    }
}
