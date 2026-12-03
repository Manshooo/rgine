use std::{io, path::PathBuf};

/// Resolve per-game roots without touching the filesystem.
pub fn user_directories(game_id: &str) -> io::Result<(PathBuf, PathBuf)> {
    if game_id.is_empty()
        || game_id.ends_with('.')
        || game_id.starts_with('.')
        || !game_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a stable alphanumeric game ID (internal dots, hyphens and underscores allowed)",
        ));
    }
    // Prefix IDs so Windows device names (e.g. CON) remain ordinary directories.
    let id = format!("game-{game_id}");
    #[cfg(not(target_os = "android"))]
    let home = |key| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(|| io::Error::other(format!("missing absolute {key} directory")))
    };
    #[cfg(windows)]
    let (config, data) = {
        let base = home("LOCALAPPDATA")?.join(&id);
        (base.join("config"), base)
    };
    #[cfg(target_os = "macos")]
    let (config, data) = {
        let base = home("HOME")?.join("Library/Application Support").join(&id);
        (base.join("config"), base)
    };
    #[cfg(target_os = "android")]
    let (config, data) = {
        let base = crate::android_entry::files_dir()?.join(&id);
        (base.join("config"), base)
    };
    #[cfg(not(any(windows, target_os = "macos", target_os = "android")))]
    let (config, data) = {
        let base =
            |key, fallback| home(key).or_else(|_| home("HOME").map(|p| p.join::<&str>(fallback)));
        (
            base("XDG_CONFIG_HOME", ".config")?.join(&id),
            base("XDG_DATA_HOME", ".local/share")?.join(&id),
        )
    };
    Ok((config, data.join("saves")))
}
