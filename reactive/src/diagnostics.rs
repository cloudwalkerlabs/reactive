#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) fn install() {
    use tracing_subscriber::filter::{LevelFilter, Targets};
    use tracing_subscriber::layer::{Layer, SubscriberExt};
    use tracing_subscriber::util::SubscriberInitExt;

    // Filter here so disabled layout traces never allocate an OS activity or
    // format their fields on the UI thread.
    let filter = std::env::var("RUST_LOG")
        .ok()
        .and_then(|directives| directives.parse::<Targets>().ok())
        .unwrap_or_else(|| Targets::new().with_default(LevelFilter::INFO));
    let _ = tracing_subscriber::registry()
        .with(tracing_oslog::OsLogger::new("rs.reactive", "app").with_filter(filter))
        .try_init();

    #[cfg(target_os = "ios")]
    {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            tracing::error!(target: "reactive::panic", "{info}");
            previous(info);
        }));
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android")))]
pub(crate) fn install() {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .try_init();
}

#[cfg(target_os = "android")]
pub(crate) use android::install;

#[cfg(target_os = "android")]
mod android {
    use std::ffi::{CString, c_char, c_int};
    use std::io::{Result, Write};
    use tracing_subscriber::fmt::MakeWriter;

    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    pub(super) struct Logcat;

    impl<'a> MakeWriter<'a> for Logcat {
        type Writer = Entry;

        fn make_writer(&'a self) -> Entry {
            Entry {
                priority: 4,
                text: Vec::new(),
            }
        }

        fn make_writer_for(&'a self, metadata: &tracing::Metadata<'_>) -> Entry {
            let priority = match *metadata.level() {
                tracing::Level::ERROR => 6,
                tracing::Level::WARN => 5,
                tracing::Level::INFO => 4,
                tracing::Level::DEBUG => 3,
                tracing::Level::TRACE => 2,
            };
            Entry {
                priority,
                text: Vec::new(),
            }
        }
    }

    pub(super) struct Entry {
        priority: c_int,
        text: Vec<u8>,
    }

    impl Write for Entry {
        fn write(&mut self, bytes: &[u8]) -> Result<usize> {
            self.text.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> Result<()> {
            let mut text = std::mem::take(&mut self.text);
            while text.last() == Some(&b'\n') {
                text.pop();
            }
            if !text.is_empty() {
                text.retain(|byte| *byte != 0);
                let text = CString::new(text).expect("NUL bytes removed");
                unsafe { __android_log_write(self.priority, c"reactive".as_ptr(), text.as_ptr()) };
            }
            Ok(())
        }
    }

    impl Drop for Entry {
        fn drop(&mut self) {
            let _ = self.flush();
        }
    }

    pub(crate) fn install() {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_writer(Logcat)
            .try_init();
    }
}
