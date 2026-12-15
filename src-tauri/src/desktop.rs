use crate::host_env::{clean_external_command, find_in_path};
use crate::models::ProtocolStatus;
use std::fs;
use std::path::{Path, PathBuf};

pub const DESKTOP_APP_ID: &str = "app.unverum.linux";
pub const DESKTOP_FILE_NAME: &str = "app.unverum.linux.desktop";

const ICON_32_PNG: &[u8] = include_bytes!("../icons/32x32.png");
const ICON_128_PNG: &[u8] = include_bytes!("../icons/128x128.png");
const ICON_256_PNG: &[u8] = include_bytes!("../icons/128x128@2x.png");
const ICON_512_PNG: &[u8] = include_bytes!("../icons/icon.png");
const ICON_SVG: &[u8] = include_bytes!("../icons/icon.svg");

fn resolve_app_exec_path() -> String {
    if let Ok(appimage) = std::env::var("APPIMAGE") {
        if !appimage.trim().is_empty() {
            return appimage;
        }
    }
    std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "unverum-linux".to_string())
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool, String> {
    if let Ok(existing) = fs::read(path) {
        if existing == bytes {
            return Ok(false);
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating {}: {}", parent.display(), e))?;
    }
    fs::write(path, bytes).map_err(|e| format!("Failed writing {}: {}", path.display(), e))?;
    Ok(true)
}

fn build_desktop_entry(exec_bin: &str, icon_path: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Name=Universal Will Launcher\n\
         Comment=Native Linux Unreal Engine Mod Manager\n\
         Exec=\"{}\" %u\n\
         Icon={}\n\
         Terminal=false\n\
         Type=Application\n\
         Categories=Game;Utility;\n\
         MimeType=x-scheme-handler/unverum;\n\
         StartupNotify=true\n\
         StartupWMClass={}\n\
         X-KDE-StartupNotify=true\n",
        exec_bin,
        icon_path.to_string_lossy(),
        DESKTOP_APP_ID
    )
}

/// Install hicolor PNG/SVG icons and a matching `app.unverum.linux.desktop` file into
/// `~/.local/share/` so KDE Plasma (Wayland & X11), GNOME, and AppImage launches display
/// the taskbar icon immediately and support `unverum://` 1-click links.
pub fn ensure_desktop_integration(register_protocol: bool) -> Result<PathBuf, String> {
    let data_dir = dirs::data_local_dir()
        .ok_or_else(|| "Could not determine ~/.local/share directory".to_string())?;
    let apps_dir = data_dir.join("applications");
    let hicolor_dir = data_dir.join("icons").join("hicolor");
    fs::create_dir_all(&apps_dir)
        .map_err(|e| format!("Failed creating applications dir: {}", e))?;

    let icon_targets: [(&str, &str, &[u8]); 5] = [
        ("32x32/apps", "png", ICON_32_PNG),
        ("128x128/apps", "png", ICON_128_PNG),
        ("256x256/apps", "png", ICON_256_PNG),
        ("512x512/apps", "png", ICON_512_PNG),
        ("scalable/apps", "svg", ICON_SVG),
    ];

    let mut icons_changed = false;
    for (subdir, ext, bytes) in icon_targets {
        let icon_file = hicolor_dir
            .join(subdir)
            .join(format!("{}.{}", DESKTOP_APP_ID, ext));
        if write_if_changed(&icon_file, bytes)? {
            icons_changed = true;
        }
    }

    let primary_icon_path = hicolor_dir
        .join("256x256/apps")
        .join(format!("{}.png", DESKTOP_APP_ID));
    let desktop_path = apps_dir.join(DESKTOP_FILE_NAME);
    let exec_bin = resolve_app_exec_path();
    let desktop_content = build_desktop_entry(&exec_bin, &primary_icon_path);
    let desktop_changed = write_if_changed(&desktop_path, desktop_content.as_bytes())?;

    // Remove legacy desktop entry if present so KDE Plasma does not match a stale iconless entry.
    let legacy_desktop = apps_dir.join("unverum-linux.desktop");
    if legacy_desktop.is_file() {
        let _ = fs::remove_file(&legacy_desktop);
    }

    if icons_changed {
        if let Some(bin) = find_in_path("gtk-update-icon-cache") {
            let _ = clean_external_command(bin)
                .args(["-f", "-t"])
                .arg(&hicolor_dir)
                .output();
        }
    }

    if register_protocol {
        if let Some(bin) = find_in_path("xdg-mime") {
            let _ = clean_external_command(bin)
                .args(["default", DESKTOP_FILE_NAME, "x-scheme-handler/unverum"])
                .output();
        }
    }

    if desktop_changed || icons_changed || register_protocol {
        if let Some(bin) = find_in_path("update-desktop-database") {
            let _ = clean_external_command(bin).arg(&apps_dir).output();
        }
        // Prompt KDE Plasma 6 / 5 KSyCoCa service cache to reload the new .desktop + icon immediately.
        for ksycoca in ["kbuildsycoca6", "kbuildsycoca5"] {
            if let Some(bin) = find_in_path(ksycoca) {
                let _ = clean_external_command(bin).output();
                break;
            }
        }
    }

    Ok(desktop_path)
}

/// Register the `unverum://` (and `unverum:`) XDG protocol handler in `~/.local/share/applications/`
pub fn register_unverum_protocol() -> Result<ProtocolStatus, String> {
    ensure_desktop_integration(true)?;
    Ok(check_protocol_status())
}

pub fn check_protocol_status() -> ProtocolStatus {
    let desktop_path = dirs::data_local_dir()
        .unwrap_or_default()
        .join("applications")
        .join(DESKTOP_FILE_NAME);
    let exec_bin = resolve_app_exec_path();

    let handler_output = clean_external_command("xdg-mime")
        .args(["query", "default", "x-scheme-handler/unverum"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    let registered = desktop_path.is_file() && handler_output.contains(DESKTOP_FILE_NAME);

    ProtocolStatus {
        registered,
        desktop_file_path: desktop_path.to_string_lossy().to_string(),
        exec_command: format!("\"{}\" %u", exec_bin),
        handler_output,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_matches_gtk_app_id_and_icon_path() {
        let icon = PathBuf::from("/home/u/.local/share/icons/hicolor/256x256/apps/app.unverum.linux.png");
        let entry = build_desktop_entry("/opt/UniversalWill.AppImage", &icon);
        assert!(entry.contains("Exec=\"/opt/UniversalWill.AppImage\" %u"));
        assert!(entry.contains("Icon=/home/u/.local/share/icons/hicolor/256x256/apps/app.unverum.linux.png"));
        assert!(entry.contains(&format!("StartupWMClass={}", DESKTOP_APP_ID)));
        assert!(entry.contains("MimeType=x-scheme-handler/unverum;"));
    }
}
