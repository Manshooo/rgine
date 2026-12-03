//! NativeActivity entry glue. Use `android_entrypoint!` from the game.

use std::cell::RefCell;

use crate::PlatformError;

pub use winit::platform::android::activity::AndroidApp;

static FILES_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

pub(crate) fn files_dir() -> std::io::Result<std::path::PathBuf> {
    FILES_DIR
        .get()
        .cloned()
        .ok_or_else(|| std::io::Error::other("Android internal files directory unavailable"))
}

thread_local! {
    static APP: RefCell<Option<AndroidApp>> = const { RefCell::new(None) };
}

/// Installs the native activity for the event loop started by the entrypoint.
pub fn with_app(app: AndroidApp, run: impl FnOnce()) {
    if let Some(path) = app.internal_data_path() {
        let _ = FILES_DIR.set(path);
    }
    APP.set(Some(app));
    run();
    APP.set(None);
}

pub(crate) fn take_app() -> Result<AndroidApp, PlatformError> {
    APP.take().ok_or_else(|| {
        PlatformError::EventLoop("Android requires a NativeActivity entrypoint".into())
    })
}

/// Read a file from the APK while the entrypoint is preparing the game, before the event loop.
pub fn read_apk_asset(path: &str) -> std::io::Result<Vec<u8>> {
    use std::{ffi::CString, io, io::Read};

    let name = CString::new(path)?;
    APP.with_borrow(|app| {
        let manager = app
            .as_ref()
            .ok_or_else(|| io::Error::other("APK assets require the NativeActivity startup"))?
            .asset_manager();
        let mut asset = manager.open(&name).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("APK assets/{path} is missing"),
            )
        })?;
        let mut bytes = Vec::with_capacity(asset.length());
        asset
            .read_to_end(&mut bytes)
            .map_err(|error| io::Error::new(error.kind(), format!("APK assets/{path}: {error}")))?;
        Ok(bytes)
    })
}

/// Exports the Android NativeActivity entrypoint from a game's shared library.
///
/// The supplied function takes no arguments and starts the platform loop on
/// the current thread. Desktop targets still use their ordinary `main`.
#[macro_export]
macro_rules! android_entrypoint {
    ($run:path) => {
        #[cfg(target_os = "android")]
        #[unsafe(no_mangle)]
        fn android_main(app: $crate::android_entry::AndroidApp) {
            $crate::android_entry::with_app(app, $run);
        }
    };
}
