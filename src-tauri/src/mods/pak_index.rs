use crate::models::{ModConflict, ModItem};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use walkdir::WalkDir;

fn read_u8<R: Read>(r: &mut R) -> Option<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b).ok()?;
    Some(b[0])
}

fn read_i32<R: Read>(r: &mut R) -> Option<i32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).ok()?;
    Some(i32::from_le_bytes(b))
}

fn read_i64<R: Read>(r: &mut R) -> Option<i64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).ok()?;
    Some(i64::from_le_bytes(b))
}

fn read_fstring<R: Read>(r: &mut R) -> Option<String> {
    let len = read_i32(r)?;
    if len == 0 {
        return Some(String::new());
    }
    if len > 0 {
        let byte_len = usize::try_from(len).ok()?;
        if byte_len > 65_536 {
            return None;
        }
        let mut buf = vec![0u8; byte_len];
        r.read_exact(&mut buf).ok()?;
        while buf.last() == Some(&0) {
            buf.pop();
        }
        Some(String::from_utf8_lossy(&buf).into_owned())
    } else {
        let char_count = usize::try_from(len.checked_neg()?).ok()?;
        if char_count > 32_768 {
            return None;
        }
        let mut raw = vec![0u8; char_count * 2];
        r.read_exact(&mut raw).ok()?;
        let mut u16s: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        while u16s.last() == Some(&0) {
            u16s.pop();
        }
        String::from_utf16(&u16s).ok()
    }
}

fn normalize_pak_asset_path(parts: &[&str]) -> Option<String> {
    let mut joined = String::new();
    for part in parts {
        let clean = part.replace('\\', "/");
        let mut trimmed = clean.trim();
        while let Some(rest) = trimmed.strip_prefix("../") {
            trimmed = rest;
        }
        let trimmed = trimmed.trim_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        if !joined.is_empty() {
            joined.push('/');
        }
        joined.push_str(&trimmed.to_lowercase());
    }
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

fn parse_pak_asset_paths(pak_path: &Path, file_len: u64) -> Option<Vec<String>> {
    if file_len < 44 {
        return None;
    }
    let file = fs::File::open(pak_path).ok()?;
    let mut r = BufReader::new(file);
    let tail_len = file_len.min(256) as usize;
    let mut tail = vec![0u8; tail_len];
    r.seek(SeekFrom::Start(file_len - tail_len as u64)).ok()?;
    r.read_exact(&mut tail).ok()?;

    let magic = 0x5A6F12E1u32.to_le_bytes();
    let mut header: Option<(i32, u64)> = None;
    for footer_off in [44usize, 45, 172, 173, 204, 205, 221] {
        if tail_len < footer_off {
            continue;
        }
        let pos = tail_len - footer_off;
        if tail[pos..pos + 4] != magic {
            continue;
        }
        let version = i32::from_le_bytes(tail[pos + 4..pos + 8].try_into().ok()?);
        let index_offset = i64::from_le_bytes(tail[pos + 8..pos + 16].try_into().ok()?);
        let index_size = i64::from_le_bytes(tail[pos + 16..pos + 24].try_into().ok()?);
        if !(1..=11).contains(&version) || index_offset < 0 || index_size <= 0 {
            continue;
        }
        let magic_offset = file_len - footer_off as u64;
        let index_end = (index_offset as u64).checked_add(index_size as u64)?;
        if index_end > magic_offset {
            continue;
        }
        if version >= 4 && magic_offset >= index_end + 17 && pos >= 1 && tail[pos - 1] != 0 {
            return None;
        }
        header = Some((version, index_offset as u64));
        break;
    }

    let (version, index_offset) = header?;
    r.seek(SeekFrom::Start(index_offset)).ok()?;
    let mount_point = read_fstring(&mut r)?;
    let num_entries = read_i32(&mut r)?;
    if !(0..=500_000).contains(&num_entries) {
        return None;
    }

    let mut paths = Vec::with_capacity((num_entries as usize).min(4096));
    if version >= 10 {
        r.seek(SeekFrom::Current(8)).ok()?; // path_hash_seed
        if read_u8(&mut r)? != 0 {
            r.seek(SeekFrom::Current(36)).ok()?; // path_hash_index offset + size + hash
        }
        if read_u8(&mut r)? == 0 {
            return None;
        }
        let full_dir_offset = read_i64(&mut r)?;
        if full_dir_offset < 0 || (full_dir_offset as u64) >= file_len {
            return None;
        }
        r.seek(SeekFrom::Start(full_dir_offset as u64)).ok()?;
        let dir_count = read_i32(&mut r)?;
        if !(0..=500_000).contains(&dir_count) {
            return None;
        }
        for _ in 0..dir_count {
            let dir_name = read_fstring(&mut r)?;
            let file_count = read_i32(&mut r)?;
            if !(0..=500_000).contains(&file_count) {
                return None;
            }
            for _ in 0..file_count {
                let file_name = read_fstring(&mut r)?;
                let _encoded_offset = read_i32(&mut r)?;
                if let Some(norm) = normalize_pak_asset_path(&[&mount_point, &dir_name, &file_name])
                {
                    paths.push(norm);
                }
            }
        }
    } else {
        for _ in 0..num_entries {
            let filename = read_fstring(&mut r)?;
            r.seek(SeekFrom::Current(24)).ok()?; // offset + size + uncompressed_size
            let compression_method = read_i32(&mut r)?;
            let skip_after = if version == 1 { 28 } else { 20 }; // optional timestamp(8) + hash(20)
            r.seek(SeekFrom::Current(skip_after)).ok()?;
            if version >= 3 {
                if compression_method != 0 {
                    let block_count = read_i32(&mut r)?;
                    if !(0..=1_000_000).contains(&block_count) {
                        return None;
                    }
                    r.seek(SeekFrom::Current(i64::from(block_count) * 16)).ok()?;
                }
                r.seek(SeekFrom::Current(5)).ok()?; // encrypted(1) + compression_block_size(4)
            }
            if let Some(norm) = normalize_pak_asset_path(&[&mount_point, &filename]) {
                paths.push(norm);
            }
        }
    }
    Some(paths)
}

type PakAssetCache = Mutex<HashMap<(PathBuf, u64, u64), Option<Vec<String>>>>;

/// Read normalized internal asset paths from an unencrypted UE4/UE5 `.pak` index, caching by `(path, len, mtime)`.
pub fn read_pak_asset_paths(pak_path: &Path) -> Option<Vec<String>> {
    static CACHE: OnceLock<PakAssetCache> = OnceLock::new();
    let meta = fs::metadata(pak_path).ok()?;
    let len = meta.len();
    if len < 44 {
        return None;
    }
    let mtime_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = (pak_path.to_path_buf(), len, mtime_secs);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(cached) = guard.get(&key) {
            return cached.clone();
        }
    }
    let parsed = parse_pak_asset_paths(pak_path, len);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 1024 {
            guard.clear();
        }
        guard.insert(key, parsed.clone());
    }
    parsed
}

/// Detect potential asset/pak/plugin conflicts between enabled mods for a game.
pub fn detect_conflicts(mods: &[ModItem]) -> Vec<ModConflict> {
    let enabled_mods: Vec<&ModItem> = mods.iter().filter(|m| m.enabled).collect();
    let mut file_owners: HashMap<String, Vec<(&str, &str)>> = HashMap::new();

    for m in &enabled_mods {
        let mut keys_for_mod: HashSet<String> = HashSet::new();
        let root = Path::new(&m.folder_path);
        for pak in &m.paks {
            if !pak.enabled {
                continue;
            }
            let pak_path = root.join(&pak.relative_path);
            if let Some(assets) = read_pak_asset_paths(&pak_path).filter(|a| !a.is_empty()) {
                for asset in assets {
                    keys_for_mod.insert(format!("asset:{}", asset));
                }
            } else if let Some(fname) = Path::new(&pak.relative_path)
                .file_name()
                .and_then(|n| n.to_str())
            {
                let norm = normalize_pak_stem(fname);
                keys_for_mod.insert(format!("pak:{}", norm));
            }
        }

        if m.has_asset_replacements || m.has_sz_modlib {
            let root = Path::new(&m.folder_path);
            if root.is_dir() {
                for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let ext = entry
                        .path()
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_lowercase())
                        .unwrap_or_default();
                    if matches!(ext.as_str(), "usm" | "mp4" | "bmp" | "awb" | "uplugin") {
                        let fname = entry.file_name().to_string_lossy().to_lowercase();
                        keys_for_mod.insert(format!("{}:{}", ext, fname));
                    }
                }
            }
        }

        for key in keys_for_mod {
            file_owners
                .entry(key)
                .or_default()
                .push((m.id.as_str(), m.name.as_str()));
        }
    }

    let mut pair_map: HashMap<(String, String), (String, String, Vec<String>)> = HashMap::new();
    for (file_key, owners) in file_owners {
        if owners.len() < 2 {
            continue;
        }
        for i in 0..owners.len() {
            for j in (i + 1)..owners.len() {
                let (id_a, name_a) = owners[i];
                let (id_b, name_b) = owners[j];
                let key = if id_a < id_b {
                    (id_a.to_string(), id_b.to_string())
                } else {
                    (id_b.to_string(), id_a.to_string())
                };
                let entry = pair_map.entry(key).or_insert_with(|| {
                    if id_a < id_b {
                        (name_a.to_string(), name_b.to_string(), Vec::new())
                    } else {
                        (name_b.to_string(), name_a.to_string(), Vec::new())
                    }
                });
                entry.2.push(file_key.clone());
            }
        }
    }

    let mut conflicts: Vec<ModConflict> = pair_map
        .into_iter()
        .map(|((id_a, id_b), (name_a, name_b, mut files))| {
            files.sort();
            let high = files.iter().any(|f| {
                f.starts_with("asset:")
                    || f.starts_with("uplugin:")
                    || f.starts_with("awb:")
                    || f.starts_with("usm:")
            });
            if files.len() > 50 {
                let extra = files.len() - 50;
                files.truncate(50);
                files.push(format!("... and {} more", extra));
            }
            ModConflict {
                mod_a_id: id_a,
                mod_a_name: name_a,
                mod_b_id: id_b,
                mod_b_name: name_b,
                conflicting_files: files,
                severity: if high { "high".into() } else { "warning".into() },
            }
        })
        .collect();
    conflicts.sort_by(|a, b| a.mod_a_name.cmp(&b.mod_a_name));
    conflicts
}

fn normalize_pak_stem(filename: &str) -> String {
    let lower = filename.to_lowercase();
    let stem = lower.strip_suffix(".pak").unwrap_or(&lower);
    let stem = stem.strip_suffix("_9_p").unwrap_or(stem);
    let stem = stem.strip_suffix("_p").unwrap_or(stem);
    stem.to_string()
}
