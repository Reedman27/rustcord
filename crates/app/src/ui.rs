// SPDX-License-Identifier: LGPL-3.0-or-later
//! Small helpers around CEF: running closures on the UI thread, and strings that survive
//! being written into CEF out-parameter structs.

use std::sync::{Arc, Mutex};

use cef::*;

type Job = Box<dyn FnOnce() + Send>;

wrap_task! {
    struct UiJob {
        job: Arc<Mutex<Option<Job>>>,
    }

    impl Task {
        fn execute(&self) {
            let job = self.job.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(f) = job {
                f();
            }
        }
    }
}

/// Run `f` on the CEF UI thread. Always posted, so it is safe to call from any thread,
/// including the UI thread while a lock is held (it runs after the caller returns).
pub fn run(f: impl FnOnce() + Send + 'static) {
    let job: Job = Box::new(f);
    post_task(
        ThreadId::UI,
        Some(&mut UiJob::new(Arc::new(Mutex::new(Some(job))))),
    );
}

/// Run `f` on the CEF UI thread after `delay_ms` milliseconds.
pub fn run_after(delay_ms: i64, f: impl FnOnce() + Send + 'static) {
    let job: Job = Box::new(f);
    post_delayed_task(
        ThreadId::UI,
        Some(&mut UiJob::new(Arc::new(Mutex::new(Some(job))))),
        delay_ms,
    );
}

/// A string to store in a CEF *out-parameter* struct field (for example
/// `LinuxWindowProperties::wm_class_name`).
///
/// cef-rs converts a `CefString` back into the C struct only if it is a *borrowed* C string;
/// an owned `CefString::from("...")` is silently written back as an empty string. This
/// allocates a C string with CEF's own allocator (it carries its destructor), which CEF
/// takes ownership of and frees.
pub fn out_string(s: &str) -> CefString {
    // SAFETY: zeroed is the documented empty state of cef_string_utf16_t; the conversion
    // function allocates and sets the destructor.
    let mut raw: sys::_cef_string_utf16_t = unsafe { std::mem::zeroed() };
    unsafe {
        sys::cef_string_utf8_to_utf16(s.as_ptr().cast(), s.len(), &mut raw);
    }
    CefString::from(raw)
}
