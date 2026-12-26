//! A mailslot: the system queues each message whole, of any length, in the order the messages come, from any number of
//! writers in any process, and its one reader takes them one at a time.

use std::ptr::null;

use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, OPEN_EXISTING};
use windows_sys::Win32::System::Mailslots::{CreateMailslotW, GetMailslotInfo};

const NO_MESSAGE: u32 = u32::MAX;

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub struct Inbox {
    handle: Handle,
}

impl Inbox {
    /// A read finds the queue empty at once instead of waiting.
    pub fn create(name: &[u16]) -> Option<Self> {
        let handle = unsafe { CreateMailslotW(name.as_ptr(), 0, 0, null()) };
        (handle != INVALID_HANDLE_VALUE).then(|| Self { handle: Handle(handle) })
    }

    /// The length of the oldest message.
    fn next(&self) -> Option<usize> {
        let mut next = NO_MESSAGE;
        let read = unsafe { GetMailslotInfo(self.handle.0, std::ptr::null_mut(), &mut next, std::ptr::null_mut(), std::ptr::null_mut()) };
        (read != 0 && next != NO_MESSAGE).then_some(next as usize)
    }

    pub fn waiting(&self) -> bool {
        self.next().is_some()
    }

    /// The oldest message; `None` once none is left.
    pub fn take(&self) -> Option<Vec<u8>> {
        let mut message = vec![0u8; self.next()?];
        let mut read = 0u32;
        let taken = unsafe { ReadFile(self.handle.0, message.as_mut_ptr().cast(), message.len() as u32, &mut read, std::ptr::null_mut()) };
        if taken == 0 {
            return None;
        }
        message.truncate(read as usize);
        Some(message)
    }
}

pub struct Outbox(Handle);

impl Outbox {
    pub fn open(name: &[u16]) -> Option<Self> {
        let handle = unsafe { CreateFileW(name.as_ptr(), GENERIC_WRITE, FILE_SHARE_READ, null(), OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0) };
        (handle != INVALID_HANDLE_VALUE).then(|| Self(Handle(handle)))
    }

    /// False when the message was not queued: the reader is gone, or the system has no memory for it.
    pub fn send(&self, message: &[u8]) -> bool {
        let mut written = 0u32;
        let sent = unsafe { WriteFile(self.0 .0, message.as_ptr().cast(), message.len() as u32, &mut written, std::ptr::null_mut()) };
        sent != 0 && written as usize == message.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_from_two_writers_arrive_whole_and_in_order() {
        let name = crate::names::requests_mailslot_name(std::process::id().wrapping_add(0x4000_0000));
        let inbox = Inbox::create(&name).unwrap();
        assert!(!inbox.waiting());
        assert_eq!(inbox.take(), None);
        let (first, second) = (Outbox::open(&name).unwrap(), Outbox::open(&name).unwrap());
        let long = vec![7u8; 100_000];
        assert!(first.send(b"one"));
        assert!(second.send(&long));
        assert!(inbox.waiting());
        assert_eq!(inbox.take().as_deref(), Some(&b"one"[..]));
        assert_eq!(inbox.take(), Some(long));
        assert_eq!(inbox.take(), None);
        drop(inbox);
        assert!(Outbox::open(&name).is_none());
    }
}
