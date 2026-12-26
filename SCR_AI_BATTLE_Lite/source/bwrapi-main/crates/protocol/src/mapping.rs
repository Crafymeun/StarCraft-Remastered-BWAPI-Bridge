use std::ptr::null;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, GENERIC_ALL, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::{
    AddAccessAllowedAce, GetLengthSid, GetTokenInformation, InitializeAcl, InitializeSecurityDescriptor, SetSecurityDescriptorDacl, TokenUser,
    ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_ALL_ACCESS, MEMORY_BASIC_INFORMATION,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows_sys::Win32::System::Threading::{CreateEventW, GetCurrentProcess, OpenProcessToken};

pub struct View {
    handle: HANDLE,
    pub view: MEMORY_MAPPED_VIEW_ADDRESS,
    /// The bytes mapped, which an opened view may have fewer of than it asked for.
    pub len: usize,
}

// A view is an address range of this process; any thread may unmap it.
unsafe impl Send for View {}

impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.view);
            if self.handle != 0 {
                CloseHandle(self.handle);
            }
        }
    }
}

fn mapped(handle: HANDLE, len: usize) -> Option<View> {
    let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, len) };
    if view.Value.is_null() {
        unsafe { CloseHandle(handle) };
        return None;
    }
    Some(View { handle, view, len })
}

pub fn create_view(name: &[u16], len: usize) -> Option<View> {
    let handle = unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, null(), PAGE_READWRITE, (len as u64 >> 32) as u32, len as u32, name.as_ptr()) };
    if handle == 0 {
        return None;
    }
    mapped(handle, len)
}

/// Makes a new mapping `name` of `len` bytes that the other processes of this user open whatever their elevation; `None`
/// when one of that name is there already.
pub fn create_new_view(name: &[u16], len: usize) -> Option<View> {
    let attributes = for_this_user();
    let handle =
        unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, attributes, PAGE_READWRITE, (len as u64 >> 32) as u32, len as u32, name.as_ptr()) };
    if handle == 0 {
        return None;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(handle) };
        return None;
    }
    mapped(handle, len)
}

/// Makes a new auto-reset event `name` as [`create_new_view`] makes a mapping; 0 when it cannot.
pub fn create_new_event(name: &[u16]) -> HANDLE {
    let event = unsafe { CreateEventW(for_this_user(), 0, 0, name.as_ptr()) };
    if event != 0 && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(event) };
        return 0;
    }
    event
}

struct ForThisUser {
    attributes: SECURITY_ATTRIBUTES,
    _descriptor: Box<SECURITY_DESCRIPTOR>,
    _acl: Vec<u64>,
    _user: Vec<u64>,
}

// Read-only once made.
unsafe impl Send for ForThisUser {}
unsafe impl Sync for ForThisUser {}

/// The objects grant this user all: an elevated process's default DACL grants its user's processes that run without
/// elevation nothing. Null (the default DACL) when the token cannot be read.
fn for_this_user() -> *const SECURITY_ATTRIBUTES {
    static MADE: OnceLock<Option<ForThisUser>> = OnceLock::new();
    MADE.get_or_init(|| unsafe {
        let mut token = 0;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut needed = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        let mut user = vec![0u64; (needed as usize).div_ceil(8)];
        let read = GetTokenInformation(token, TokenUser, user.as_mut_ptr().cast(), needed, &mut needed) != 0;
        CloseHandle(token);
        if !read {
            return None;
        }
        let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let acl_len = std::mem::size_of::<ACL>() + std::mem::size_of::<ACCESS_ALLOWED_ACE>() + GetLengthSid(sid) as usize;
        let mut acl = vec![0u64; acl_len.div_ceil(8)];
        let acl_ptr = acl.as_mut_ptr().cast::<ACL>();
        let mut descriptor: Box<SECURITY_DESCRIPTOR> = Box::new(std::mem::zeroed());
        let descriptor_ptr = std::ptr::addr_of_mut!(*descriptor).cast();
        let made = InitializeAcl(acl_ptr, acl_len as u32, ACL_REVISION) != 0
            && AddAccessAllowedAce(acl_ptr, ACL_REVISION, GENERIC_ALL, sid) != 0
            && InitializeSecurityDescriptor(descriptor_ptr, 1) != 0
            && SetSecurityDescriptorDacl(descriptor_ptr, 1, acl_ptr, 0) != 0;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor_ptr,
            bInheritHandle: 0,
        };
        made.then_some(ForThisUser { attributes, _descriptor: descriptor, _acl: acl, _user: user })
    })
    .as_ref()
    .map_or(null(), |made| &made.attributes)
}

/// Maps `len` bytes (0: all) of an existing named mapping; the mapping's own handle is closed at once. A mapping shorter
/// than `len` is mapped whole: it is another build's, and every block starts with the version that tells so. The view's
/// `len` is what it maps.
pub fn open_view(name: &[u16], access: u32, len: usize) -> Option<View> {
    let handle = unsafe { OpenFileMappingW(access, 0, name.as_ptr()) };
    if handle == 0 {
        return None;
    }
    let mut view = unsafe { MapViewOfFile(handle, access, 0, 0, len) };
    if view.Value.is_null() {
        view = unsafe { MapViewOfFile(handle, access, 0, 0, 0) };
    }
    unsafe { CloseHandle(handle) };
    if view.Value.is_null() {
        return None;
    }
    let mut region: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let queried = unsafe { VirtualQuery(view.Value, &mut region, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) } != 0;
    Some(View { handle: 0, view, len: if queried { region.RegionSize } else { 0 } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::FILE_MAP_READ;

    fn name(what: &str) -> Vec<u16> {
        format!("Local\\bwrapi_test_{what}_{}\0", std::process::id()).encode_utf16().collect()
    }

    #[test]
    fn a_mapping_shorter_than_asked_still_opens_and_tells_its_length() {
        let mapping = name("short");
        let _made = create_view(&mapping, 4096).unwrap();
        let view = open_view(&mapping, FILE_MAP_READ, 1 << 20).unwrap();
        assert_eq!(view.len, 4096);
        assert!(open_view(&mapping, FILE_MAP_READ, 4096).unwrap().len >= 4096);
    }

    #[test]
    fn a_new_object_is_not_made_over_one_of_its_name() {
        let mapping = name("new");
        let made = create_new_view(&mapping, 100).unwrap();
        assert!(create_new_view(&mapping, 100).is_none());
        assert!(open_view(&mapping, FILE_MAP_READ, 100).is_some_and(|view| view.len >= 100));
        drop(made);
        let event = create_new_event(&name("new_event"));
        assert_ne!(event, 0);
        assert_eq!(create_new_event(&name("new_event")), 0);
        unsafe { CloseHandle(event) };
    }
}
