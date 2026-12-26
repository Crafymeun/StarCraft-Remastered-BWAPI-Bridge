//! The input of a session that takes it from a queue rather than in a callback: what it captures, and the ring the game
//! thread queues it in. A queue stands among the input callbacks, in the order the sessions first registered, so a
//! callback before it that keeps an event keeps it from the queue too.

use std::ffi::c_void;
use std::sync::{Arc, Mutex};

use bwrapi_protocol::input::InputEvent;
use bwrapi_protocol::mapping::View;
use bwrapi_protocol::overlay::{Capture, EventRing, Held, Taken};

use crate::lock;

enum Ring {
    Own(Box<EventRing>),
    Mapped(View),
}

pub struct InputQueue {
    capture: Mutex<Arc<Capture>>,
    /// The presses the capture took; the game thread's only.
    held: Mutex<Held>,
    ring: Ring,
}

// A mapped ring is shared memory reached through its atomics; the game thread is its only writer.
unsafe impl Sync for InputQueue {}

impl InputQueue {
    pub(crate) fn own() -> Self {
        Self::with(Ring::Own(unsafe { Box::new_zeroed().assume_init() }))
    }

    /// A ring of `size_of::<EventRing>()` bytes another process mapped.
    pub(crate) fn mapped(view: View) -> Self {
        Self::with(Ring::Mapped(view))
    }

    fn with(ring: Ring) -> Self {
        Self { capture: Mutex::new(Arc::default()), held: Mutex::default(), ring }
    }

    pub fn ring(&self) -> &EventRing {
        match &self.ring {
            Ring::Own(ring) => ring,
            Ring::Mapped(view) => unsafe { &*view.view.Value.cast::<EventRing>() },
        }
    }

    pub(crate) fn capture(&self, capture: Capture) {
        *lock(&self.capture) = Arc::new(capture);
    }

    pub(crate) fn take(&self, event: &InputEvent) -> bool {
        let capture = Arc::clone(&lock(&self.capture));
        let taken = capture.take(event, &mut lock(&self.held));
        if taken != Taken::Pass {
            self.ring().push(event, &crate::input::text().unwrap_or_default());
        }
        taken == Taken::Keep
    }
}

extern "C" fn route(event: *const InputEvent, user: *mut c_void) -> i32 {
    let queue = unsafe { &*(user as *const InputQueue) };
    i32::from(queue.take(unsafe { &*event }))
}

static QUEUES: Mutex<Vec<(usize, Arc<InputQueue>)>> = Mutex::new(Vec::new());

/// A session's callback and queue stand apart in the registrations; its owner is an address, so the next byte is no
/// other's.
fn key(owner: usize) -> usize {
    owner + 1
}

/// Puts the owner's queue among the input registrations, or takes it out; a queue taken out is dropped once a call of it
/// in progress returned.
pub(crate) fn set(owner: usize, queue: Option<Arc<InputQueue>>) {
    match queue {
        Some(queue) => {
            crate::input::set(key(owner), Some(route), Arc::as_ptr(&queue).cast_mut().cast());
            let mut queues = lock(&QUEUES);
            queues.retain(|(known, _)| *known != owner);
            queues.push((owner, queue));
        }
        None => {
            crate::input::set(key(owner), None, std::ptr::null_mut());
            lock(&QUEUES).retain(|(known, _)| *known != owner);
        }
    }
}

pub(crate) fn of(owner: usize) -> Option<Arc<InputQueue>> {
    lock(&QUEUES).iter().find(|(known, _)| *known == owner).map(|(_, queue)| Arc::clone(queue))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_protocol::input::input_kind;
    use bwrapi_protocol::overlay::{capture, EventReader};

    #[test]
    fn a_queue_keeps_what_it_captures_and_watches_the_rest() {
        let queue = InputQueue::own();
        queue.capture(Capture { flags: capture::KEYBOARD | capture::WATCH, resolution: 0, rects: vec![[0, 0, 10, 10]] });
        let mut reader = EventReader::new(queue.ring());
        let key = InputEvent { kind: input_kind::KEY_DOWN, key: 65, ..InputEvent::default() };
        let far = InputEvent { kind: input_kind::MOUSE_WHEEL, x: 50, y: 50, ..InputEvent::default() };
        let near = InputEvent { x: 5, y: 5, ..far };
        assert_eq!(route(&key, (&queue as *const InputQueue).cast_mut().cast()), 1);
        assert_eq!(route(&far, (&queue as *const InputQueue).cast_mut().cast()), 0);
        assert_eq!(route(&near, (&queue as *const InputQueue).cast_mut().cast()), 1);
        let (mut out, mut text) = ([InputEvent::default(); 4], String::new());
        assert_eq!(reader.read(queue.ring(), &mut out, &mut text), (3, 0));
        assert_eq!((out[0].kind, out[1].x, out[2].x), (input_kind::KEY_DOWN, 50, 5));
        queue.capture(Capture::default());
        assert_eq!(route(&key, (&queue as *const InputQueue).cast_mut().cast()), 0);
        assert_eq!(reader.read(queue.ring(), &mut out, &mut text), (0, 0));
    }
}
