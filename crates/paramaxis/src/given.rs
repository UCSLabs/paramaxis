//! Projects that the system asks to open, such as one double-clicked in the
//! Finder. On a Mac they come as an event rather than on the command line.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, Stream, StreamExt};

/// Those asked for and not yet opened.
static WAITING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// How often to look for any.
const EVERY: Duration = Duration::from_millis(200);

/// Starts hearing about files to open. Called once, early on.
pub fn listen() {
    #[cfg(target_os = "macos")]
    mac::listen();
}

// Only the Mac is told of files this way; elsewhere they come on the command line.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn asked(path: PathBuf) {
    if let Ok(mut waiting) = WAITING.lock() {
        waiting.push(path);
    }
}

/// Each file as it is asked for.
pub fn files() -> impl Stream<Item = PathBuf> {
    iced::stream::channel(1, async |mut out: mpsc::Sender<PathBuf>| {
        let (beat, mut beats) = mpsc::unbounded();
        std::thread::spawn(move || {
            while beat.unbounded_send(()).is_ok() {
                std::thread::sleep(EVERY);
            }
        });
        while beats.next().await.is_some() {
            let taken = WAITING.lock().map(|mut w| std::mem::take(&mut *w));
            for path in taken.unwrap_or_default() {
                if out.send(path).await.is_err() {
                    return;
                }
            }
        }
    })
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CStr, c_char};

    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{class, msg_send, sel};

    /// What the app's delegate is told when files are to be opened, whether
    /// the app is starting or already open.
    extern "C-unwind" fn open_urls(
        _this: &AnyObject,
        _cmd: Sel,
        _app: &AnyObject,
        urls: &AnyObject,
    ) {
        let count: usize = unsafe { msg_send![urls, count] };
        for i in 0..count {
            let url: Option<Retained<AnyObject>> = unsafe { msg_send![urls, objectAtIndex: i] };
            if let Some(path) = url.as_deref().and_then(path_of) {
                super::asked(path);
            }
        }
    }

    /// Where a file is.
    fn path_of(url: &AnyObject) -> Option<std::path::PathBuf> {
        let path: Option<Retained<AnyObject>> = unsafe { msg_send![url, path] };
        // Kept until the text is copied, since it owns it.
        let path = path?;
        let text: *const c_char = unsafe { msg_send![&*path, UTF8String] };
        if text.is_null() {
            return None;
        }
        let text = unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned();
        Some(text.into())
    }

    /// Teaches the app's delegate, which the windowing library made, to hear
    /// about files to open.
    pub fn listen() {
        let app: Option<Retained<AnyObject>> =
            unsafe { msg_send![class!(NSApplication), sharedApplication] };
        let Some(app) = app else {
            return;
        };
        let delegate: Option<Retained<AnyObject>> = unsafe { msg_send![&*app, delegate] };
        let Some(delegate) = delegate else {
            return;
        };
        let class: *const AnyClass = delegate.class();
        let imp: Imp = unsafe {
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, &AnyObject), Imp>(
                open_urls,
            )
        };
        let types = c"v@:@@";
        unsafe {
            objc2::ffi::class_addMethod(
                class.cast_mut(),
                sel!(application:openURLs:),
                imp,
                types.as_ptr(),
            );
        }
    }
}
