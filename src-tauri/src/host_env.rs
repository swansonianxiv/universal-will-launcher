use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Environment variables injected by AppImage/linuxdeploy AppRun that break
/// external host binaries (`steam`, `proton`, `xdg-open`, `7z`, `unrar`) if inherited.
const APPIMAGE_POLLUTED_ENVS: &[&str] = &[
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "APPDIR",
    "APPIMAGE",
    "OWD",
    "GTK_PATH",
    "GIO_MODULE_DIR",
    "GDK_PIXBUF_MODULE_FILE",
    "GSETTINGS_SCHEMA_DIR",
    "QT_PLUGIN_PATH",
    "QML2_IMPORT_PATH",
    "PERLLIB",
    "PYTHONHOME",
    "PYTHONPATH",
];

/// Build a `Command` for launching an external host process with AppImage runtime
/// library overrides scrubbed so Steam, Proton, and system tools use host libraries.
pub fn clean_external_command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    for key in APPIMAGE_POLLUTED_ENVS {
        cmd.env_remove(key);
    }
    if let Ok(orig_ld) = std::env::var("APPIMAGE_ORIG_LD_LIBRARY_PATH") {
        if !orig_ld.is_empty() {
            cmd.env("LD_LIBRARY_PATH", orig_ld);
        }
    }
    cmd
}

/// Locate an auxiliary binary (e.g. `7z`, `unrar`, `bsdtar`) bundled inside an AppImage
/// (`$APPDIR/usr/bin/<binary>`), alongside the current executable, or on `PATH`.
// shortcut: shells out to bundled/host 7z/unrar because sevenz-rust2 is not cached offline; add sevenz-rust2 when online for pure-Rust .7z
pub fn find_bundled_or_path(binary: &str) -> Option<PathBuf> {
    if let Ok(appdir) = std::env::var("APPDIR") {
        if !appdir.trim().is_empty() {
            let candidate = Path::new(&appdir).join("usr/bin").join(binary);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(binary);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    find_in_path(binary)
}

/// Fast zero-spawn PATH lookup for an executable binary on Linux.
pub fn find_in_path(binary: &str) -> Option<PathBuf> {
    let is_exec = |p: &Path| -> bool {
        if !p.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            p.metadata()
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            true
        }
    };

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(binary);
            if is_exec(&candidate) {
                return Some(candidate);
            }
        }
    }
    for fallback in ["/usr/bin", "/usr/local/bin"] {
        let candidate = Path::new(fallback).join(binary);
        if is_exec(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_in_path_locates_standard_unix_shell() {
        assert!(find_in_path("sh").is_some());
        assert!(find_in_path("definitely-not-a-real-binary-xyz-999").is_none());
    }

    #[test]
    fn clean_external_command_scrubs_appimage_env_vars() {
        let cmd = clean_external_command("sh");
        let removed: Vec<&str> = cmd
            .get_envs()
            .filter_map(|(k, v)| if v.is_none() { k.to_str() } else { None })
            .collect();
        assert!(removed.contains(&"LD_LIBRARY_PATH"));
        assert!(removed.contains(&"APPDIR"));
        assert!(removed.contains(&"APPIMAGE"));
        assert!(removed.contains(&"QT_PLUGIN_PATH"));
    }
}
