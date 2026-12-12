use crate::models::{
    DeepLinkInstallPayload, DownloadTaskEvent, GameBananaCategory, GameBananaFeedResponse,
    GameBananaFile, GameBananaModSummary,
};
use crate::storage::downloads_dir;
use futures_util::future::join_all;
use futures_util::StreamExt;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

type CategoryCache = HashMap<(u64, String), Vec<GameBananaCategory>>;
type SubcategoryCountsCache = HashMap<(String, u64), HashMap<u64, u64>>;

static CATEGORY_CACHE: OnceLock<Mutex<CategoryCache>> = OnceLock::new();
static SUBCATEGORY_COUNTS_CACHE: OnceLock<Mutex<SubcategoryCountsCache>> = OnceLock::new();
static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

const API_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_CHUNK_TIMEOUT: Duration = Duration::from_secs(60);

fn category_cache() -> &'static Mutex<CategoryCache> {
    CATEGORY_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn subcategory_counts_cache() -> &'static Mutex<SubcategoryCountsCache> {
    SUBCATEGORY_COUNTS_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn clear_category_cache() {
    category_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    subcategory_counts_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

fn http_client() -> &'static reqwest::Client {
    HTTP_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!(
                "UniversalWillLauncher/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/swansonianxiv/universal-will-launcher)"
            ))
            .connect_timeout(Duration::from_secs(20))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .expect("failed building shared reqwest HTTP client")
    })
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
    let mut card_preview: Option<String> = None;

    let arr = val.and_then(|v| {
        v.as_array()
            .or_else(|| v.get("_aImages").and_then(|imgs| imgs.as_array()))
    });
    let Some(arr) = arr else {
        return (None, screenshots);
    };

    for item in arr {
        let media_type = val_str(item.get("_sType"));
        if !media_type.is_empty() && media_type != "image" {
            continue;
        }
        let base = val_str(item.get("_sBaseUrl"));
        let base = base.trim_end_matches('/');
        if base.is_empty() {
            continue;
        }
        let thumb_file = val_str(item.get("_sFile530"));
        let full_file = val_str(item.get("_sFile"));
        let chosen = if !full_file.is_empty() {
            full_file
        } else {
            thumb_file.clone()
        };
        if chosen.is_empty() {
            continue;
        }
        if card_preview.is_none() {
            let preview_file = if !thumb_file.is_empty() {
                &thumb_file
            } else {
                &chosen
            };
            card_preview = Some(format!("{}/{}", base, preview_file));
        }
        let full_url = format!("{}/{}", base, chosen);
        if !screenshots.contains(&full_url) {
            screenshots.push(full_url);
        }
    }
    let preview = card_preview.or_else(|| screenshots.first().cloned());
    (preview, screenshots)
}

fn parse_mod_record(v: &Value, fallback_model: &str) -> Option<GameBananaModSummary> {
    let name = val_str(v.get("_sName"));
    if name.is_empty() {
        return None;
    }
    let id = val_u64(v.get("_idRow"));
    let model_type =
        val_opt_str(v.get("_sModelName")).unwrap_or_else(|| fallback_model.to_string());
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

    let cat_obj = v.get("_aCategory");
    let root_obj = v.get("_aRootCategory").or_else(|| v.get("_aSuperCategory"));

    let cat_name = cat_obj
        .and_then(|c| val_opt_str(c.get("_sName")))
        .unwrap_or_else(|| "Mods".to_string());
    let cat_id = cat_obj
        .map(|c| val_u64(c.get("_idRow")))
        .filter(|&x| x > 0);
    let root_name = root_obj.and_then(|c| val_opt_str(c.get("_sName")));
    let root_id = root_obj
        .map(|c| val_u64(c.get("_idRow")))
        .filter(|&x| x > 0);

    let (category, root_category, sub_category) = match root_name {
        Some(ref r) if !r.eq_ignore_ascii_case(&cat_name) => (
            format!("{} / {}", r, cat_name),
            Some(r.clone()),
            Some(cat_name.clone()),
        ),
        _ => (cat_name.clone(), Some(cat_name.clone()), None),
    };

    let category_icon = cat_obj.and_then(|c| val_opt_str(c.get("_sIconUrl")));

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
        root_category,
        sub_category,
        category_id: cat_id,
        root_category_id: root_id,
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

fn normalize_model(model_type: &str) -> &'static str {
    match model_type.trim().to_ascii_lowercase().as_str() {
        "wip" | "wips" => "Wip",
        "sound" | "sounds" => "Sound",
        _ => "Mod",
    }
}

fn validate_model_type(model_type: &str) -> Result<&'static str, String> {
    match model_type.trim().to_ascii_lowercase().as_str() {
        "mod" | "mods" => Ok("Mod"),
        "wip" | "wips" => Ok("Wip"),
        "sound" | "sounds" => Ok("Sound"),
        other => Err(format!(
            "Unsupported GameBanana submission type '{}' (expected Mod, Wip, or Sound)",
            other
        )),
    }
}

/// Fetch the FULL paginated category + subcategory (character / UI / music / stage) tree for a game,
/// using Unverum's apiv4 Category/ByGame pagination + apiv11 item count enrichment, cached in memory.
pub async fn fetch_categories(
    gamebanana_id: u64,
    model_type: &str,
) -> Result<Vec<GameBananaCategory>, String> {
    let model = normalize_model(model_type);
    let cache_key = (gamebanana_id, model.to_string());

    {
        let cache = category_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = cache.get(&cache_key) {
            return Ok(existing.clone());
        }
    }

    let client = http_client();
    let base_url = format!(
        "https://gamebanana.com/apiv4/{}Category/ByGame?_aGameRowIds[]={}&_sRecordSchema=Custom&_csvProperties=_idRow,_sName,_sProfileUrl,_sIconUrl,_idParentCategoryRow&_nPerpage=50",
        model, gamebanana_id
    );

    let first_resp = client
        .get(format!("{}&_nPage=1", base_url))
        .timeout(API_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Failed fetching categories: {}", e))?;

    if !first_resp.status().is_success() {
        return Ok(Vec::new());
    }

    let total_records = first_resp
        .headers()
        .get("x-gbapi-metadata_nrecordcount")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let total_pages = if total_records > 50 {
        ((total_records as f64) / 50.0).ceil() as u32
    } else {
        1
    };

    let mut all_raw: Vec<Value> = first_resp
        .json::<Value>()
        .await
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();

    // Fetch remaining pages concurrently (capped at 10 pages = 500 categories)
    let page_futs = (2..=total_pages.min(10)).map(|page| {
        let url = format!("{}&_nPage={}", base_url, page);
        async move {
            let resp = client.get(&url).timeout(API_TIMEOUT).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            resp.json::<Value>().await.ok().and_then(|v| match v {
                Value::Array(items) => Some(items),
                _ => None,
            })
        }
    });
    for items in join_all(page_futs).await.into_iter().flatten() {
        all_raw.extend(items);
    }

    // Enrich root categories with exact _nItemCount and _nCategoryCount from apiv11
    let mut v11_counts: HashMap<u64, (u64, u64)> = HashMap::new();
    let v11_url = format!(
        "https://gamebanana.com/apiv11/{}/Categories?_idGameRow={}&_sSort=a_to_z&_bShowEmpty=false",
        model, gamebanana_id
    );
    if let Ok(resp) = client.get(&v11_url).timeout(API_TIMEOUT).send().await {
        if resp.status().is_success() {
            if let Ok(Value::Array(items)) = resp.json::<Value>().await {
                for item in items {
                    let id = val_u64(item.get("_idRow"));
                    if id > 0 {
                        v11_counts.insert(
                            id,
                            (
                                val_u64(item.get("_nItemCount")),
                                val_u64(item.get("_nCategoryCount")),
                            ),
                        );
                    }
                }
            }
        }
    }

    let mut parsed: Vec<GameBananaCategory> = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    for item in all_raw {
        let id = val_u64(item.get("_idRow"));
        let name = val_str(item.get("_sName"));
        if id == 0 || name.is_empty() || !seen_ids.insert(id) {
            continue;
        }
        let parent_id = val_u64(item.get("_idParentCategoryRow"));
        let (item_count, child_count) = v11_counts.get(&id).copied().unwrap_or((0, 0));
        parsed.push(GameBananaCategory {
            id,
            parent_id,
            name,
            item_count,
            child_count,
            icon_url: val_opt_str(item.get("_sIconUrl")),
            profile_url: val_opt_str(item.get("_sProfileUrl")),
        });
    }

    // Compute exact child counts from parent_id references
    let mut children_per_parent: HashMap<u64, u64> = HashMap::new();
    for c in &parsed {
        if c.parent_id > 0 {
            *children_per_parent.entry(c.parent_id).or_insert(0) += 1;
        }
    }
    for c in &mut parsed {
        if let Some(&cnt) = children_per_parent.get(&c.id) {
            c.child_count = c.child_count.max(cnt);
        }
    }

    // Sort roots by item_count desc then name, children alphabetically A-Z
    parsed.sort_by(|a, b| {
        if a.parent_id == 0 && b.parent_id == 0 {
            b.item_count
                .cmp(&a.item_count)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        } else {
            a.name.to_lowercase().cmp(&b.name.to_lowercase())
        }
    });

    category_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(cache_key, parsed.clone());

    Ok(parsed)
}

/// Fetch live item counts for all subcategories under a given parent category via apiv11
/// (e.g., all 35 Guilty Gear -Strive- characters under `Skins` with exact mod counts), cached in memory.
pub async fn fetch_subcategory_counts(
    model_type: &str,
    parent_category_id: u64,
) -> Result<HashMap<u64, u64>, String> {
    let model = normalize_model(model_type);
    let cache_key = (model.to_string(), parent_category_id);
    {
        let cache = subcategory_counts_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = cache.get(&cache_key) {
            return Ok(existing.clone());
        }
    }

    let client = http_client();
    let url = format!(
        "https://gamebanana.com/apiv11/{}/Categories?_idCategoryRow={}&_sSort=a_to_z&_bShowEmpty=false",
        model, parent_category_id
    );
    let resp = client
        .get(&url)
        .timeout(API_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Failed fetching subcategory counts: {}", e))?;
    if !resp.status().is_success() {
        return Ok(HashMap::new());
    }
    let mut counts = HashMap::new();
    if let Ok(Value::Array(items)) = resp.json::<Value>().await {
        for item in items {
            let id = val_u64(item.get("_idRow"));
            if id > 0 {
                counts.insert(id, val_u64(item.get("_nItemCount")));
            }
        }
    }
    subcategory_counts_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(cache_key, counts.clone());
    Ok(counts)
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_feed(
    gamebanana_id: u64,
    model_type: &str,
    sort: &str,
    page: u32,
    per_page: u32,
    search: Option<&str>,
    category_id: Option<u64>,
    sub_category_id: Option<u64>,
    include_nsfw: bool,
    hide_zerospark: bool,
    hide_colorz: bool,
) -> Result<GameBananaFeedResponse, String> {
    let client = http_client();
    let model = normalize_model(model_type);
    let effective_cat_id = sub_category_id.or(category_id);
    let search_trimmed = search.map(|s| s.trim()).filter(|s| !s.is_empty());

    let props = "_idRow,_sName,_sModelName,_sProfileUrl,_aSubmitter,_tsDateUpdated,_tsDateAdded,_aPreviewMedia,_sText,_sDescription,_aCategory,_aRootCategory,_aGame,_nViewCount,_nLikeCount,_nDownloadCount,_aFiles,_bIsNsfw";

    // When both search + category are active, request a broader page from ByName and filter cleanly
    let fetch_per_page = if search_trimmed.is_some() && effective_cat_id.is_some() {
        50
    } else {
        per_page.clamp(10, 50)
    };

    let mut url = format!("https://gamebanana.com/apiv6/{}/", model);
    if let Some(q) = search_trimmed {
        let encoded = urlencoding::encode(q);
        url.push_str(&format!(
            "ByName?_sName=*{}*&_idGameRow={}&",
            encoded, gamebanana_id
        ));
    } else if let Some(cid) = effective_cat_id {
        url.push_str(&format!("ByCategory?_aCategoryRowIds[]={}&", cid));
    } else {
        url.push_str(&format!("ByGame?_aGameRowIds[]={}&", gamebanana_id));
    }

    url.push_str(&format!(
        "_csvProperties={}&_nPerpage={}&_nPage={}",
        props,
        fetch_per_page,
        page.max(1)
    ));

    if !include_nsfw {
        url.push_str("&_aArgs[]=_sbIsNsfw%20=%20false");
    }

    match sort {
        "featured" => {
            url.push_str("&_aArgs[]=_sbWasFeatured%20=%20true&_sOrderBy=_tsDateAdded,DESC")
        }
        "popular" => url.push_str("&_sOrderBy=_nDownloadCount,DESC"),
        "likes" => url.push_str("&_sOrderBy=_nLikeCount,DESC"),
        "newest" => url.push_str("&_sOrderBy=_tsDateAdded,DESC"),
        _ => url.push_str("&_sOrderBy=_tsDateUpdated,DESC"),
    }

    let resp = client
        .get(&url)
        .timeout(API_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("Failed contacting GameBanana: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("GameBanana returned HTTP {}", resp.status()));
    }

    let total_records = resp
        .headers()
        .get("x-gbapi-metadata_nrecordcount")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    let json: Value = resp
        .json()
        .await
        .map_err(|e| format!("Failed parsing GameBanana response: {}", e))?;

    let mut records: Vec<GameBananaModSummary> = json
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| parse_mod_record(item, model))
                .collect()
        })
        .unwrap_or_default();

    // Enforce SFW filter locally too because GameBanana's apiv6 `_sbIsNsfw` arg can leak NSFW entries.
    if !include_nsfw {
        records.retain(|r| !r.is_nsfw);
    }

    // If user combined text search with a category/character filter, enforce category membership!
    if search_trimmed.is_some() {
        if let Some(target_cid) = effective_cat_id {
            records.retain(|r| {
                r.category_id == Some(target_cid) || r.root_category_id == Some(target_cid)
            });
        }
    }

    // Sparking! ZERO smart exclusion filters (matching TekkaGB/Unverum's FeedGenerator.cs)
    if gamebanana_id == 21179 {
        if hide_zerospark {
            records.retain(|r| r.category_id != Some(33583));
        }
        if hide_colorz {
            records.retain(|r| {
                !(r.category_id == Some(32453) && r.name.to_lowercase().contains("colorz"))
            });
        }
    }

    let total_pages = if total_records > 0 {
        ((total_records as f64) / (fetch_per_page.max(1) as f64)).ceil() as u32
    } else if records.len() >= fetch_per_page as usize {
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

pub async fn fetch_mod_details(
    model_type: &str,
    mod_id: u64,
) -> Result<GameBananaModSummary, String> {
    let client = http_client();
    let model = normalize_model(model_type);
    let props = "_idRow,_sName,_sModelName,_sProfileUrl,_aSubmitter,_tsDateUpdated,_tsDateAdded,_aPreviewMedia,_sText,_sDescription,_aCategory,_aSuperCategory,_aGame,_nViewCount,_nLikeCount,_nDownloadCount,_aFiles,_bIsNsfw";
    let url = format!(
        "https://gamebanana.com/apiv6/{}/{}?_csvProperties={}",
        model, mod_id, props
    );
    let resp = client
        .get(&url)
        .timeout(API_TIMEOUT)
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

/// Parse an Unverum 1-click URI (`unverum:https://gamebanana.com/mmdl/123456,Mod,543210`)
/// OR a standard GameBanana web page URL (`https://gamebanana.com/mods/543210`, `/sounds/...`, `/wips/...`).
pub fn parse_unverum_uri(raw: &str) -> Result<DeepLinkInstallPayload, String> {
    let trimmed = raw.trim();

    if let Some(stripped) = trimmed
        .strip_prefix("unverum://")
        .or_else(|| trimmed.strip_prefix("unverum:"))
    {
        let parts: Vec<&str> = stripped.split(',').collect();
        if parts.len() < 3 {
            return Err(format!(
                "Invalid Unverum 1-click link format (expected url,ModelType,ModId): {}",
                trimmed
            ));
        }

        let download_url = parts[0].trim().to_string();
        let model_type = validate_model_type(parts[1])?.to_string();
        let mod_id = parts[2]
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("Invalid mod ID in URI: {}", parts[2]))?;

        static FILE_ID_RE: OnceLock<Regex> = OnceLock::new();
        let file_id = FILE_ID_RE
            .get_or_init(|| Regex::new(r"(\d+)$").expect("valid file_id regex"))
            .captures(&download_url)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<u64>().ok());

        return Ok(DeepLinkInstallPayload {
            raw_uri: trimmed.to_string(),
            download_url,
            model_type,
            mod_id,
            file_id,
        });
    }

    // Standard GameBanana submission URL (inspired by Grimoire's direct link paste)
    static GB_WEB_RE: OnceLock<Regex> = OnceLock::new();
    let web_re = GB_WEB_RE.get_or_init(|| {
        Regex::new(r"(?i)^https?://(?:www\.)?gamebanana\.com/(mods|sounds|wips)/(\d+)")
            .expect("valid gamebanana web url regex")
    });
    if let Some(caps) = web_re.captures(trimmed) {
        let model_type = match caps[1].to_lowercase().as_str() {
            "sounds" => "Sound",
            "wips" => "Wip",
            _ => "Mod",
        }
        .to_string();
        let mod_id = caps[2]
            .parse::<u64>()
            .map_err(|_| format!("Invalid GameBanana mod ID in URL: {}", trimmed))?;
        return Ok(DeepLinkInstallPayload {
            raw_uri: trimmed.to_string(),
            download_url: trimmed.to_string(),
            model_type,
            mod_id,
            file_id: None,
        });
    }

    Err(format!(
        "Unsupported link (paste an unverum: 1-click URI or a gamebanana.com/mods/<id> URL): {}",
        trimmed
    ))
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
    let client = http_client();
    let dl_dir = downloads_dir();
    let safe_name = crate::mods::sanitize_folder_name(file_name);
    let target_path = dl_dir.join(format!("{}_{}", task_id, safe_name));

    let resp = tokio::time::timeout(API_TIMEOUT, client.get(download_url).send())
        .await
        .map_err(|_| "Download timed out waiting for GameBanana server response.".to_string())?
        .map_err(|e| format!("Download request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let total_bytes = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(&target_path)
        .await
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

    let transfer_res: Result<(), String> = async {
        while let Some(chunk) = tokio::time::timeout(DOWNLOAD_CHUNK_TIMEOUT, stream.next())
            .await
            .map_err(|_| "Download stalled for 60 seconds and was aborted.".to_string())?
        {
            let bytes = chunk.map_err(|e| format!("Stream read error: {}", e))?;
            file.write_all(&bytes)
                .await
                .map_err(|e| format!("Write error: {}", e))?;
            downloaded += bytes.len() as u64;

            if downloaded.saturating_sub(last_emit) >= 65_536
                || (total_bytes > 0 && downloaded >= total_bytes)
            {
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
        file.flush()
            .await
            .map_err(|e| format!("Flush error: {}", e))?;
        Ok(())
    }
    .await;

    if let Err(err) = transfer_res {
        drop(file);
        let _ = tokio::fs::remove_file(&target_path).await;
        return Err(err);
    }

    Ok(target_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_unverum_uri() {
        let parsed =
            parse_unverum_uri("unverum:https://gamebanana.com/mmdl/1234567,Mod,543210").unwrap();
        assert_eq!(parsed.download_url, "https://gamebanana.com/mmdl/1234567");
        assert_eq!(parsed.model_type, "Mod");
        assert_eq!(parsed.mod_id, 543210);
        assert_eq!(parsed.file_id, Some(1234567));
    }

    #[test]
    fn parses_double_slash_unverum_uri() {
        let parsed =
            parse_unverum_uri("unverum://https://gamebanana.com/mmdl/9988,Wip,7766").unwrap();
        assert_eq!(parsed.download_url, "https://gamebanana.com/mmdl/9988");
        assert_eq!(parsed.model_type, "Wip");
        assert_eq!(parsed.mod_id, 7766);
        assert_eq!(parsed.file_id, Some(9988));
    }

    #[test]
    fn parses_standard_gamebanana_web_urls() {
        let parsed = parse_unverum_uri("https://gamebanana.com/mods/543210").unwrap();
        assert_eq!(parsed.model_type, "Mod");
        assert_eq!(parsed.mod_id, 543210);
        assert_eq!(parsed.file_id, None);

        let sound = parse_unverum_uri("https://www.gamebanana.com/sounds/77889?foo=1").unwrap();
        assert_eq!(sound.model_type, "Sound");
        assert_eq!(sound.mod_id, 77889);
    }

    #[test]
    fn parses_distinct_preview_screenshots_and_deduplicates() {
        let media = serde_json::json!([
            {
                "_sType": "image",
                "_sBaseUrl": "https://images.gamebanana.com/img/ss/mods/",
                "_sFile": "one.jpg",
                "_sFile530": "530-90_one.jpg"
            },
            {
                "_sType": "image",
                "_sBaseUrl": "https://images.gamebanana.com/img/ss/mods",
                "_sFile": "two.jpg"
            },
            {
                "_sType": "image",
                "_sBaseUrl": "https://images.gamebanana.com/img/ss/mods",
                "_sFile": "two.jpg"
            }
        ]);
        let (preview, shots) = parse_preview_media(Some(&media));
        assert_eq!(
            preview.as_deref(),
            Some("https://images.gamebanana.com/img/ss/mods/530-90_one.jpg")
        );
        assert_eq!(
            shots,
            vec![
                "https://images.gamebanana.com/img/ss/mods/one.jpg",
                "https://images.gamebanana.com/img/ss/mods/two.jpg",
            ]
        );
    }

    #[test]
    fn parse_unverum_uri_normalizes_case_and_rejects_invalid_model_type() {
        let wip = parse_unverum_uri("unverum:https://gamebanana.com/mmdl/12,wips,34").unwrap();
        assert_eq!(wip.model_type, "Wip");
        let sound = parse_unverum_uri("unverum:https://gamebanana.com/mmdl/12,SOUNDS,34").unwrap();
        assert_eq!(sound.model_type, "Sound");
        assert!(parse_unverum_uri("unverum:https://gamebanana.com/mmdl/12,../../evil,34").is_err());
    }
}
