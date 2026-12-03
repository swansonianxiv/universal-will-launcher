use crate::models::{
    DeepLinkInstallPayload, DownloadTaskEvent, GameBananaCategory, GameBananaFeedResponse,
    GameBananaFile, GameBananaModSummary,
};
use crate::storage::downloads_dir;
use futures_util::StreamExt;
use regex::Regex;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};

fn build_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("UnverumLinux/0.1.0 (+https://github.com/TekkaGB/Unverum)")
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("Failed creating HTTP client: {}", e))
}

fn val_u64(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn val_str(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn val_opt_str(v: Option<&Value>) -> Option<String> {
    let s = val_str(v);
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

fn parse_files(val: Option<&Value>) -> Vec<GameBananaFile> {
    let Some(arr) = val.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let download_url = val_str(item.get("_sDownloadUrl"));
            let file_name = val_str(item.get("_sFile"));
            if download_url.is_empty() || file_name.is_empty() {
                return None;
            }
            Some(GameBananaFile {
                id: val_u64(item.get("_idRow")),
                file_name,
                file_size: val_u64(item.get("_nFilesize")),
                description: val_str(item.get("_sDescription")),
                download_url,
                download_count: val_u64(item.get("_nDownloadCount")),
                date_added: val_u64(item.get("_tsDateAdded")),
            })
        })
        .collect()
}

fn parse_preview_media(val: Option<&Value>) -> (Option<String>, Vec<String>) {
    let mut screenshots = Vec::new();
    let Some(arr) = val.and_then(|v| v.as_array()) else {
        return (None, screenshots);
    };
    for item in arr {
        let media_type = val_str(item.get("_sType"));
        if media_type != "image" {
            continue;
        }
        let base = val_str(item.get("_sBaseUrl"));
        let file = val_str(item.get("_sFile530"))
            .is_empty()
            .then(|| val_str(item.get("_sFile")))
            .unwrap_or_else(|| val_str(item.get("_sFile530")));
        let full_file = val_str(item.get("_sFile"));
        if !base.is_empty() && !full_file.is_empty() {
            screenshots.push(format!("{}/{}", base, full_file));
        } else if !base.is_empty() && !file.is_empty() {
            screenshots.push(format!("{}/{}", base, file));
        }
    }
    let preview = screenshots.first().cloned();
    (preview, screenshots)
}

fn parse_mod_record(v: &Value, fallback_model: &str) -> Option<GameBananaModSummary> {
    let name = val_str(v.get("_sName"));
    if name.is_empty() {
        return None;
    }
    let id = val_u64(v.get("_idRow"));
    let model_type = val_opt_str(v.get("_sModelName")).unwrap_or_else(|| fallback_model.to_string());
    let profile_url = val_str(v.get("_sProfileUrl"));
    let description = val_str(v.get("_sDescription"));
    let text_html = val_opt_str(v.get("_sText"));
    let author = v
        .get("_aSubmitter")
        .and_then(|s| val_opt_str(s.get("_sName")))
        .unwrap_or_else(|| "Unknown".to_string());
    let author_avatar = v
        .get("_aSubmitter")
        .and_then(|s| val_opt_str(s.get("_sAvatarUrl")));

    let cat_name = v
        .get("_aCategory")
        .and_then(|c| val_opt_str(c.get("_sName")))
        .unwrap_or_else(|| "Mods".to_string());
    let root_cat = v
        .get("_aRootCategory")
        .or_else(|| v.get("_aSuperCategory"))
        .and_then(|c| val_opt_str(c.get("_sName")));
    let category = match root_cat {
        Some(r) if r != cat_name => format!("{} / {}", r, cat_name),
        _ => cat_name,
    };
    let category_icon = v
        .get("_aCategory")
        .and_then(|c| val_opt_str(c.get("_sIconUrl")));

    let (preview_image, screenshots) = parse_preview_media(v.get("_aPreviewMedia"));
    let files = parse_files(v.get("_aFiles"));

    let game_id = v
        .get("_aGame")
        .and_then(|g| g.get("_idRow"))
        .map(|x| val_u64(Some(x)))
        .filter(|&x| x > 0);
    let game_name = v
        .get("_aGame")
        .and_then(|g| val_opt_str(g.get("_sName")));

    let is_nsfw = v
        .get("_bIsNsfw")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);

    Some(GameBananaModSummary {
        id,
        model_type,
        name,
        description,
        text_html,
        profile_url,
        author,
        author_avatar,
        category,
        category_icon,
        preview_image,
        screenshots,
        likes: val_u64(v.get("_nLikeCount")),
        views: val_u64(v.get("_nViewCount")),
        downloads: val_u64(v.get("_nDownloadCount")),
        date_added: val_u64(v.get("_tsDateAdded")),
        date_updated: val_u64(v.get("_tsDateUpdated")),
        is_nsfw,
        game_id,
        game_name,
        files,
    })
}

pub async fn fetch_feed(
    gamebanana_id: u64,
    model_type: &str,
    sort: &str,
    page: u32,
    per_page: u32,
    search: Option<&str>,
    category_id: Option<u64>,
    include_nsfw: bool,
) -> Result<GameBananaFeedResponse, String> {
    let client = build_client()?;
    let model = match model_type {
        "Wip" | "WiPs" => "Wip",
        "Sound" | "Sounds" => "Sound",
        _ => "Mod",
    };

    let props = "_idRow,_sName,_sModelName,_sProfileUrl,_aSubmitter,_tsDateUpdated,_tsDateAdded,_aPreviewMedia,_sText,_sDescription,_aCategory,_aRootCategory,_aGame,_nViewCount,_nLikeCount,_nDownloadCount,_aFiles,_bIsNsfw";

    let mut url = format!("https://gamebanana.com/apiv6/{}/", model);
    if let Some(q) = search.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let encoded = urlencoding::encode(q);
        url.push_str(&format!("ByName?_sName=*{}*&_idGameRow={}&", encoded, gamebanana_id));
    } else if let Some(cat_id) = category_id {
        url.push_str(&format!("ByCategory?_aCategoryRowIds[]={}&", cat_id));
    } else {
        url.push_str(&format!("ByGame?_aGameRowIds[]={}&", gamebanana_id));
    }

    url.push_str(&format!("_csvProperties={}&_nPerpage={}&_nPage={}", props, per_page, page.max(1)));

    if !include_nsfw {
        url.push_str("&_aArgs[]=_sbIsNsfw%20=%20false");
    }

    match sort {
        "featured" => url.push_str("&_aArgs[]=_sbWasFeatured%20=%20true&_sOrderBy=_tsDateAdded,DESC"),
        "popular" => url.push_str("&_sOrderBy=_nDownloadCount,DESC"),
        "likes" => url.push_str("&_sOrderBy=_nLikeCount,DESC"),
        _ => url.push_str("&_sOrderBy=_tsDateUpdated,DESC"),
    }

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed contacting GameBanana: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("GameBanana returned HTTP {}", resp.status()));
    }

    let total_records = resp
        .headers()
        .get("X-GbApi-Metadata_nRecordCount")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    let json: Value = resp
        .json()
        .await
        .map_err(|e| format!("Failed parsing GameBanana response: {}", e))?;

    let records: Vec<GameBananaModSummary> = json
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| parse_mod_record(item, model))
                .collect()
        })
        .unwrap_or_default();

    let total_pages = if total_records > 0 {
        ((total_records as f64) / (per_page.max(1) as f64)).ceil() as u32
    } else if records.len() >= per_page as usize {
        page + 1
    } else {
        page.max(1)
    };

    Ok(GameBananaFeedResponse {
        records,
        page: page.max(1),
        total_pages: total_pages.max(1),
        total_records,
    })
}

pub async fn fetch_categories(
    gamebanana_id: u64,
    model_type: &str,
) -> Result<Vec<GameBananaCategory>, String> {
    let client = build_client()?;
    let cat_model = match model_type {
        "Wip" | "WiPs" => "WipCategory",
        "Sound" | "Sounds" => "SoundCategory",
        _ => "ModCategory",
    };
    let url = format!(
        "https://gamebanana.com/apiv6/{}/ByGame?_aGameRowIds[]={}&_csvProperties=_idRow,_sName,_nItemCount,_sIconUrl,_idParentCategoryRow&_nPerpage=50&_sOrderBy=_nItemCount,DESC",
        cat_model, gamebanana_id
    );
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed fetching categories: {}", e))?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let json: Value = resp.json().await.unwrap_or(Value::Array(vec![]));
    let mut cats: Vec<GameBananaCategory> = json
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let id = val_u64(item.get("_idRow"));
                    let name = val_str(item.get("_sName"));
                    if id == 0 || name.is_empty() {
                        return None;
                    }
                    Some(GameBananaCategory {
                        id,
                        name,
                        item_count: val_u64(item.get("_nItemCount")),
                        icon_url: val_opt_str(item.get("_sIconUrl")),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    cats.truncate(24);
    Ok(cats)
}

pub async fn fetch_mod_details(
    model_type: &str,
    mod_id: u64,
) -> Result<GameBananaModSummary, String> {
    let client = build_client()?;
    let props = "_idRow,_sName,_sModelName,_sProfileUrl,_aSubmitter,_tsDateUpdated,_tsDateAdded,_aPreviewMedia,_sText,_sDescription,_aCategory,_aSuperCategory,_aGame,_nViewCount,_nLikeCount,_nDownloadCount,_aFiles,_bIsNsfw";
    let url = format!(
        "https://gamebanana.com/apiv6/{}/{}?_csvProperties={}",
        model_type, mod_id, props
    );
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed fetching mod details: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("GameBanana returned HTTP {}", resp.status()));
    }
    let mut json: Value = resp
        .json()
        .await
        .map_err(|e| format!("Failed parsing mod details: {}", e))?;
    if let Some(obj) = json.as_object_mut() {
        if !obj.contains_key("_idRow") {
            obj.insert("_idRow".to_string(), Value::from(mod_id));
        }
    }
    parse_mod_record(&json, model_type).ok_or_else(|| "Invalid mod record from GameBanana".into())
}

/// Parse an Unverum 1-click URI from GameBanana:
/// `unverum:https://gamebanana.com/mmdl/123456,Mod,543210`
/// or `unverum://https://gamebanana.com/mmdl/123456,Mod,543210`
pub fn parse_unverum_uri(raw: &str) -> Result<DeepLinkInstallPayload, String> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("unverum://")
        .or_else(|| trimmed.strip_prefix("unverum:"))
        .ok_or_else(|| format!("Not an unverum: URI: {}", trimmed))?;

    let parts: Vec<&str> = stripped.split(',').collect();
    if parts.len() < 3 {
        return Err(format!(
            "Invalid Unverum 1-click link format (expected url,ModelType,ModId): {}",
            trimmed
        ));
    }

    let download_url = parts[0].trim().to_string();
    let model_type = parts[1].trim().to_string();
    let mod_id = parts[2]
        .trim()
        .parse::<u64>()
        .map_err(|_| format!("Invalid mod ID in URI: {}", parts[2]))?;

    let file_id = Regex::new(r"(\d+)$")
        .ok()
        .and_then(|re| re.captures(&download_url))
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u64>().ok());

    Ok(DeepLinkInstallPayload {
        raw_uri: trimmed.to_string(),
        download_url,
        model_type,
        mod_id,
        file_id,
    })
}

/// Download a file from GameBanana with streamed progress events emitted to the UI.
pub async fn download_archive_with_progress(
    app: &AppHandle,
    task_id: &str,
    game_id: &str,
    mod_name: &str,
    download_url: &str,
    file_name: &str,
) -> Result<PathBuf, String> {
    let client = build_client()?;
    let dl_dir = downloads_dir();
    let safe_name = crate::mods::sanitize_folder_name(file_name);
    let target_path = dl_dir.join(format!("{}_{}", task_id, safe_name));

    let resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| format!("Download request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let total_bytes = resp.content_length().unwrap_or(0);
    let mut file = fs::File::create(&target_path)
        .map_err(|e| format!("Failed creating download file: {}", e))?;

    let mut downloaded: u64 = 0;
    let mut last_emit: u64 = 0;
    let mut stream = resp.bytes_stream();

    let _ = app.emit(
        "download-progress",
        DownloadTaskEvent {
            task_id: task_id.to_string(),
            game_id: game_id.to_string(),
            mod_name: mod_name.to_string(),
            file_name: file_name.to_string(),
            downloaded_bytes: 0,
            total_bytes,
            status: "downloading".to_string(),
            error: None,
        },
    );

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Stream read error: {}", e))?;
        file.write_all(&bytes)
            .map_err(|e| format!("Write error: {}", e))?;
        downloaded += bytes.len() as u64;

        if downloaded.saturating_sub(last_emit) >= 65_536 || (total_bytes > 0 && downloaded >= total_bytes) {
            last_emit = downloaded;
            let _ = app.emit(
                "download-progress",
                DownloadTaskEvent {
                    task_id: task_id.to_string(),
                    game_id: game_id.to_string(),
                    mod_name: mod_name.to_string(),
                    file_name: file_name.to_string(),
                    downloaded_bytes: downloaded,
                    total_bytes,
                    status: "downloading".to_string(),
                    error: None,
                },
            );
        }
    }

    let _ = file.flush();
    Ok(target_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_unverum_uri() {
        let parsed = parse_unverum_uri("unverum:https://gamebanana.com/mmdl/1234567,Mod,543210").unwrap();
        assert_eq!(parsed.download_url, "https://gamebanana.com/mmdl/1234567");
        assert_eq!(parsed.model_type, "Mod");
        assert_eq!(parsed.mod_id, 543210);
        assert_eq!(parsed.file_id, Some(1234567));
    }

    #[test]
    fn parses_double_slash_unverum_uri() {
        let parsed = parse_unverum_uri("unverum://https://gamebanana.com/mmdl/9988,Wip,7766").unwrap();
        assert_eq!(parsed.download_url, "https://gamebanana.com/mmdl/9988");
        assert_eq!(parsed.model_type, "Wip");
        assert_eq!(parsed.mod_id, 7766);
        assert_eq!(parsed.file_id, Some(9988));
    }
}

