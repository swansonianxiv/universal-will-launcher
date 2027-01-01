use super::{is_logic_mods_dir_name, is_ue4ss_dir_name};
use crate::host_env::{clean_external_command, find_bundled_or_path};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Find a companion file (e.g. `.sig`, `.utoc`, `.ucas`) with the same stem,
/// checking exact lowercase first and then case-insensitively on Linux filesystems.
pub(crate) fn find_companion_file(base_file: &Path, target_ext: &str) -> Option<PathBuf> {
    let direct = base_file.with_extension(target_ext);
    if direct.is_file() {
        return Some(direct);
    }
    let parent = base_file.parent()?;
    let stem = base_file.file_stem()?.to_string_lossy();
    let entries = fs::read_dir(parent).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext_ok = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case(target_ext))
            .unwrap_or(false);
        if !ext_ok {
            continue;
        }
        let stem_ok = p
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case(&stem))
            .unwrap_or(false);
        if stem_ok {
            return Some(p);
        }
    }
    None
}

fn is_archive_path(path: &Path) -> bool {
    let fname_lower = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    fname_lower.ends_with(".zip")
        || fname_lower.ends_with(".7z")
        || fname_lower.ends_with(".rar")
        || fname_lower.ends_with(".tar.gz")
        || fname_lower.ends_with(".tgz")
        || fname_lower.ends_with(".tar.xz")
        || fname_lower.ends_with(".tar.zst")
        || fname_lower.ends_with(".tar.bz2")
        || fname_lower.ends_with(".tar")
}

fn has_recognizable_mod_files(dir: &Path) -> bool {
    for entry in WalkDir::new(dir).min_depth(1).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_dir() {
            let dname = entry.file_name().to_string_lossy();
            if is_ue4ss_dir_name(&dname) || is_logic_mods_dir_name(&dname) {
                return true;
            }
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();
        if matches!(
            ext.as_str(),
            "pak" | "uplugin" | "usm" | "mp4" | "bmp" | "awb" | "dll" | "asi"
        ) {
            return true;
        }
        if ext == "json" && !entry.file_name().to_string_lossy().eq_ignore_ascii_case("mod.json") {
            if let Ok(text) = fs::read_to_string(entry.path()) {
                if text.contains("ZeroSparkVersion") || text.contains("presetName") {
                    return true;
                }
            }
        }
    }
    false
}

/// Extract a supported archive (.zip, .7z, .rar, .tar.*) safely into `dest_dir` without mod-content validation.
pub fn extract_archive_raw(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let fname_lower = archive_path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if fname_lower.ends_with(".tar.gz")
        || fname_lower.ends_with(".tgz")
        || fname_lower.ends_with(".tar.xz")
        || fname_lower.ends_with(".tar.zst")
        || fname_lower.ends_with(".tar.bz2")
        || fname_lower.ends_with(".tar")
    {
        return extract_with_tar(archive_path, dest_dir);
    }
    let ext = archive_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "zip" => extract_safely_via_staging(dest_dir, |stage| extract_zip(archive_path, stage)),
        "7z" => extract_with_7z(archive_path, dest_dir),
        "rar" => extract_rar(archive_path, dest_dir),
        _ => Err(format!(
            "Unsupported archive format '.{}'. Supported formats: .zip, .7z, .rar, .tar.*",
            ext
        )),
    }
}

fn extract_archive_with_unwrap(
    archive_path: &Path,
    dest_dir: &Path,
    depth: u8,
) -> Result<(), String> {
    extract_archive_raw(archive_path, dest_dir)?;
    if has_recognizable_mod_files(dest_dir) {
        return Ok(());
    }
    if depth == 0 {
        let inner_archives: Vec<PathBuf> = WalkDir::new(dest_dir)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file() && is_archive_path(e.path()))
            .map(|e| e.into_path())
            .collect();
        if inner_archives.len() == 1 {
            let inner = &inner_archives[0];
            let inner_name = inner
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "inner.zip".into());
            let tmp_inner = dest_dir
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(format!(
                    ".uwl-inner-{}-{}",
                    &uuid::Uuid::new_v4().to_string()[..8],
                    inner_name
                ));
            fs::rename(inner, &tmp_inner)
                .or_else(|_| fs::copy(inner, &tmp_inner).map(|_| ()))
                .map_err(|e| format!("Failed staging nested archive: {}", e))?;
            let res = extract_archive_with_unwrap(&tmp_inner, dest_dir, depth + 1);
            let _ = fs::remove_file(&tmp_inner);
            return res;
        }
    }
    Err("Archive contains no recognizable UE mod files (.pak, UE4SS, LogicMods, SZModLib, media, or DLL/ASI).".to_string())
}

/// Extract an archive (.zip, .7z, .rar) or import a raw .pak file / directory into `dest_dir`.
pub fn extract_or_import_source(source: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating mod destination directory: {}", e))?;

    if source.is_dir() {
        copy_dir_recursive(source, dest_dir)?;
        return Ok(());
    }

    if is_archive_path(source) {
        return extract_archive_with_unwrap(source, dest_dir, 0);
    }

    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "pak" | "utoc" | "ucas" | "sig" => {
            for companion_ext in ["pak", "utoc", "ucas", "sig"] {
                if let Some(companion) = find_companion_file(source, companion_ext) {
                    if let Some(fname) = companion.file_name() {
                        fs::copy(&companion, dest_dir.join(fname)).map_err(|e| {
                            format!("Failed copying {}: {}", fname.to_string_lossy(), e)
                        })?;
                    }
                }
            }
            Ok(())
        }
        _ => Err(format!(
            "Unsupported mod format '.{}'. Supported formats: .zip, .7z, .rar, .tar.*, .pak, or a mod folder.",
            ext
        )),
    }
}

fn extract_zip(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file =
        fs::File::open(archive_path).map_err(|e| format!("Failed opening zip archive: {}", e))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {}", e))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading zip entry: {}", e))?;
        if entry.is_symlink() {
            return Err("Archive rejected: ZIP contains a symbolic link".into());
        }
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest_dir.join(enclosed);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed creating dir during extraction: {}", e))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating parent dir: {}", e))?;
            }
            let mut outfile = fs::File::create(&out_path)
                .map_err(|e| format!("Failed creating extracted file: {}", e))?;
            io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("Failed writing extracted file: {}", e))?;
        }
    }
    Ok(())
}

/// Validate an extracted staging tree so malicious archives cannot escape via symlinks or `..`.
pub(crate) fn verify_staged_tree(staging_dir: &Path) -> Result<(), String> {
    let canon_root = fs::canonicalize(staging_dir)
        .map_err(|e| format!("Failed resolving staging dir: {}", e))?;
    for entry in WalkDir::new(staging_dir).follow_links(false) {
        let entry = entry.map_err(|e| format!("Failed inspecting extracted files: {}", e))?;
        if entry.path_is_symlink() {
            return Err(format!(
                "Archive rejected: contains unsafe symbolic link '{}'",
                entry.file_name().to_string_lossy()
            ));
        }
        if !entry.file_type().is_dir() && !entry.file_type().is_file() {
            return Err("Archive rejected: contains a special file".into());
        }
        #[cfg(unix)]
        if entry.file_type().is_file() {
            use std::os::unix::fs::MetadataExt;
            if entry.metadata().map_err(|e| e.to_string())?.nlink() > 1 {
                return Err("Archive rejected: contains a hard link".into());
            }
        }
        let canon = fs::canonicalize(entry.path())
            .map_err(|e| format!("Failed verifying extracted path: {}", e))?;
        if !canon.starts_with(&canon_root) {
            return Err("Archive rejected: entry escapes destination directory".to_string());
        }
    }
    Ok(())
}

/// Run an external archive extractor inside a clean sibling staging folder, verify no
/// symlinks or path-traversal entries escaped, then move verified contents into `dest_dir`.
fn extract_safely_via_staging<F>(dest_dir: &Path, extract_fn: F) -> Result<(), String>
where
    F: FnOnce(&Path) -> Result<(), String>,
{
    let parent = dest_dir.parent().unwrap_or_else(|| Path::new("."));
    let stage = parent.join(format!(".uwl-stage-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&stage)
        .map_err(|e| format!("Failed creating staging directory: {}", e))?;

    let result = (|| {
        extract_fn(&stage)?;
        verify_staged_tree(&stage)?;
        fs::create_dir_all(dest_dir)
            .map_err(|e| format!("Failed creating destination directory: {}", e))?;
        for entry in
            fs::read_dir(&stage).map_err(|e| format!("Failed reading staging dir: {}", e))?
        {
            let entry = entry.map_err(|e| e.to_string())?;
            let dst = dest_dir.join(entry.file_name());
            if fs::rename(entry.path(), &dst).is_err() {
                if entry.path().is_dir() {
                    copy_dir_recursive(&entry.path(), &dst)?;
                } else {
                    fs::copy(entry.path(), &dst)
                        .map_err(|e| format!("Failed moving extracted file: {}", e))?;
                }
            }
        }
        Ok(())
    })();

    let _ = fs::remove_dir_all(&stage);
    result
}

fn extract_with_tar(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let bin = find_bundled_or_path("bsdtar")
        .or_else(|| find_bundled_or_path("tar"))
        .ok_or_else(|| "Neither `bsdtar` nor `tar` was found on PATH.".to_string())?;
    extract_safely_via_staging(dest_dir, |stage| {
        let output = clean_external_command(&bin)
            .arg("--no-same-owner")
            .arg("--no-same-permissions")
            .arg("-xf")
            .arg(archive_path)
            .arg("-C")
            .arg(stage)
            .output()
            .map_err(|e| format!("Failed running {}: {}", bin.display(), e))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("{} extraction failed: {}", bin.display(), stderr));
        }
        Ok(())
    })
}

pub(crate) fn find_7z_binary() -> Option<PathBuf> {
    for bin in ["7z", "7zz", "7za"] {
        if let Some(path) = find_bundled_or_path(bin) {
            return Some(path);
        }
    }
    None
}

fn extract_with_7z(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    if let Some(bin) = find_7z_binary() {
        return extract_safely_via_staging(dest_dir, |stage| {
            let output = clean_external_command(&bin)
                .arg("x")
                .arg("-y")
                .arg("-snl")
                .arg(format!("-o{}", stage.to_string_lossy()))
                .arg(archive_path)
                .output()
                .map_err(|e| format!("Failed running {}: {}", bin.display(), e))?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(format!("{} extraction failed: {}", bin.display(), stderr));
            }
            Ok(())
        });
    }
    if find_bundled_or_path("bsdtar").is_some() {
        return extract_with_tar(archive_path, dest_dir);
    }
    Err("7-Zip (7z / 7zz / 7za) or bsdtar was not found on PATH. Install `7zip` or `libarchive` to extract .7z archives.".to_string())
}

fn extract_rar(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let mut last_err: Option<String> = None;

    if let Some(unrar_bin) = find_bundled_or_path("unrar") {
        let res = extract_safely_via_staging(dest_dir, |stage| {
            // `unrar x` requires a trailing slash on the destination directory path.
            let stage_with_slash = format!("{}/", stage.to_string_lossy().trim_end_matches('/'));
            let output = clean_external_command(&unrar_bin)
                .arg("x")
                .arg("-o+")
                .arg("-y")
                .arg(archive_path)
                .arg(&stage_with_slash)
                .output()
                .map_err(|e| format!("Failed running unrar: {}", e))?;
            if output.status.success() {
                Ok(())
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                let detail = if !stderr.is_empty() { stderr } else { stdout };
                Err(format!("unrar extraction failed: {}", detail))
            }
        });
        match res {
            Ok(()) => return Ok(()),
            Err(e) if e.starts_with("Archive rejected:") => return Err(e),
            Err(e) => last_err = Some(e),
        }
    }
    if find_7z_binary().is_some() {
        match extract_with_7z(archive_path, dest_dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.starts_with("Archive rejected:") => return Err(e),
            Err(e) => last_err = Some(e),
        }
    }
    if find_bundled_or_path("bsdtar").is_some() {
        match extract_with_tar(archive_path, dest_dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.starts_with("Archive rejected:") => return Err(e),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        "Neither `unrar`, `7z`, nor `bsdtar` was found on PATH. Install `unrar` to extract .rar archives."
            .to_string()
    }))
}

pub(crate) fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    for entry in WalkDir::new(src).into_iter().filter_map(|e| e.ok()) {
        let rel = entry
            .path()
            .strip_prefix(src)
            .map_err(|e| format!("Path strip error: {}", e))?;
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)
                .map_err(|e| format!("Failed creating dir {}: {}", target.display(), e))?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).ok();
            }
            fs::copy(entry.path(), &target)
                .map_err(|e| format!("Failed copying {}: {}", target.display(), e))?;
        }
    }
    Ok(())
}
