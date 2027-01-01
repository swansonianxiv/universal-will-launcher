use crate::games::{
    SPARKING_ZERO_COLORZ_CAT_ID, SPARKING_ZERO_GB_ID, SPARKING_ZERO_ZEROSPARK_CAT_ID,
};
use crate::models::{
    DeepLinkInstallPayload, DownloadTaskEvent, GameBananaCategory, GameBananaFeedResponse,
    GameBananaFile, GameBananaModSummary,
};
use futures_util::future::join_all;
use futures_util::StreamExt;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

type CategoryCache = HashMap<(u64, String), Vec<GameBananaCategory>>;
type SubcategoryCountsCache = HashMap<(String, u64), HashMap<u64, u64>>;

const DEFAULT_BASE_URL: &str = "https://gamebanana.com";
const API_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_CHUNK_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct FeedQuery {
    pub gamebanana_id: u64,
    pub model_type: String,
    pub sort: String,
    pub page: u32,
    pub per_page: u32,
    pub search: Option<String>,
    pub category_id: Option<u64>,
    pub sub_category_id: Option<u64>,
    pub include_nsfw: bool,
    pub hide_zerospark: bool,
    pub hide_colorz: bool,
}

/// Emits unified `DownloadTaskEvent` updates across all phases (`downloading`, `extracting`, `completed`, `failed`).
pub struct DownloadReporter<F: Fn(DownloadTaskEvent)> {
    task_id: String,
    game_id: String,
    mod_name: String,
    file_name: String,
    total_bytes: u64,
    emit: F,
}

impl<F: Fn(DownloadTaskEvent)> DownloadReporter<F> {
    pub fn new(
        task_id: String,
        game_id: String,
        mod_name: String,
        file_name: String,
        total_bytes: u64,
        emit: F,
    ) -> Self {
        Self {
            task_id,
            game_id,
            mod_name,
            file_name,
            total_bytes,
            emit,
        }
    }

    pub fn downloading(&self, downloaded_bytes: u64, total_bytes: u64) {
        (self.emit)(DownloadTaskEvent {
            task_id: self.task_id.clone(),
            game_id: self.game_id.clone(),
            mod_name: self.mod_name.clone(),
            file_name: self.file_name.clone(),
            downloaded_bytes,
            total_bytes,
            status: "downloading".to_string(),
            error: None,
        });
    }

    pub fn extracting(&self) {
        (self.emit)(DownloadTaskEvent {
            task_id: self.task_id.clone(),
            game_id: self.game_id.clone(),
            mod_name: self.mod_name.clone(),
            file_name: self.file_name.clone(),
            downloaded_bytes: self.total_bytes,
            total_bytes: self.total_bytes,
            status: "extracting".to_string(),
            error: None,
        });
    }

    pub fn completed(&self) {
        (self.emit)(DownloadTaskEvent {
            task_id: self.task_id.clone(),
            game_id: self.game_id.clone(),
            mod_name: self.mod_name.clone(),
            file_name: self.file_name.clone(),
            downloaded_bytes: self.total_bytes,
            total_bytes: self.total_bytes,
            status: "completed".to_string(),
            error: None,
        });
    }

    pub fn failed(&self, downloaded_bytes: u64, error: String) {
        (self.emit)(DownloadTaskEvent {
            task_id: self.task_id.clone(),
            game_id: self.game_id.clone(),
            mod_name: self.mod_name.clone(),
            file_name: self.file_name.clone(),
            downloaded_bytes,
            total_bytes: self.total_bytes,
            status: "failed".to_string(),
            error: Some(error),
        });
    }
}

pub struct GameBananaClient {
    http: reqwest::Client,
    base_url: String,
    category_cache: Mutex<CategoryCache>,
    subcategory_counts_cache: Mutex<SubcategoryCountsCache>,
}

fn trusted_gamebanana_url(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(url.host_str(), Some("gamebanana.com" | "files.gamebanana.com" | "www.gamebanana.com"))
}

impl GameBananaClient {
    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!(
                "UniversalWillLauncher/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/swansonianxiv/universal-will-launcher)"
            ))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 10 || !trusted_gamebanana_url(attempt.url()) {
                    attempt.error("Blocked GameBanana redirect")
                } else {
                    attempt.follow()
                }
            }))
            .connect_timeout(Duration::from_secs(20))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .expect("failed building reqwest HTTP client");
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            category_cache: Mutex::new(HashMap::new()),
            subcategory_counts_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn clear_cache(&self) {
        self.category_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.subcategory_counts_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

pub fn default_client() -> &'static GameBananaClient {
    static CLIENT: OnceLock<GameBananaClient> = OnceLock::new();
    CLIENT.get_or_init(|| GameBananaClient::with_base_url(DEFAULT_BASE_URL))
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

fn build_feed_url(base_url: &str, query: &FeedQuery) -> (String, u32, &'static str) {
    let model = normalize_model(&query.model_type);
    let effective_cat_id = query.sub_category_id.or(query.category_id);
    let search_trimmed = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let props = "_idRow,_sName,_sModelName,_sProfileUrl,_aSubmitter,_tsDateUpdated,_tsDateAdded,_aPreviewMedia,_sText,_sDescription,_aCategory,_aRootCategory,_aGame,_nViewCount,_nLikeCount,_nDownloadCount,_aFiles,_bIsNsfw";

    let fetch_per_page = if search_trimmed.is_some() && effective_cat_id.is_some() {
        50
    } else {
        query.per_page.clamp(10, 50)
    };

    let mut url = format!("{}/apiv6/{}/", base_url, model);
    if let Some(q) = search_trimmed {
        let encoded = urlencoding::encode(q);
        url.push_str(&format!(
            "ByName?_sName=*{}*&_idGameRow={}&",
            encoded, query.gamebanana_id
        ));
    } else if let Some(cid) = effective_cat_id {
        url.push_str(&format!("ByCategory?_aCategoryRowIds[]={}&", cid));
    } else {
        url.push_str(&format!("ByGame?_aGameRowIds[]={}&", query.gamebanana_id));
    }

    url.push_str(&format!(
        "_csvProperties={}&_nPerpage={}&_nPage={}",
        props,
        fetch_per_page,
        query.page.max(1)
    ));

    if !query.include_nsfw {
        url.push_str("&_aArgs[]=_sbIsNsfw%20=%20false");
    }

    match query.sort.as_str() {
        "featured" => {
            url.push_str("&_aArgs[]=_sbWasFeatured%20=%20true&_sOrderBy=_tsDateAdded,DESC")
        }
        "popular" => url.push_str("&_sOrderBy=_nDownloadCount,DESC"),
        "likes" => url.push_str("&_sOrderBy=_nLikeCount,DESC"),
        "newest" => url.push_str("&_sOrderBy=_tsDateAdded,DESC"),
        _ => url.push_str("&_sOrderBy=_tsDateUpdated,DESC"),
    }

    (url, fetch_per_page, model)
}

fn filter_feed_records(records: &mut Vec<GameBananaModSummary>, query: &FeedQuery) {
    if !query.include_nsfw {
        records.retain(|r| !r.is_nsfw);
    }

    let effective_cat_id = query.sub_category_id.or(query.category_id);
    let has_search = query
        .search
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if has_search {
        if let Some(target_cid) = effective_cat_id {
            records.retain(|r| {
                r.category_id == Some(target_cid) || r.root_category_id == Some(target_cid)
            });
        }
    }

    if query.gamebanana_id == SPARKING_ZERO_GB_ID {
        if query.hide_zerospark {
            records.retain(|r| r.category_id != Some(SPARKING_ZERO_ZEROSPARK_CAT_ID));
        }
        if query.hide_colorz {
            records.retain(|r| {
                !(r.category_id == Some(SPARKING_ZERO_COLORZ_CAT_ID)
                    && r.name.to_lowercase().contains("colorz"))
            });
        }
    }
}

impl GameBananaClient {
    /// Fetch the FULL paginated category + subcategory tree for a game, cached in memory.
    pub async fn fetch_categories(
        &self,
        gamebanana_id: u64,
        model_type: &str,
    ) -> Result<Vec<GameBananaCategory>, String> {
        let model = normalize_model(model_type);
        let cache_key = (gamebanana_id, model.to_string());

        {
            let cache = self.category_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = cache.get(&cache_key) {
                return Ok(existing.clone());
            }
        }

        let base_url = format!(
            "{}/apiv4/{}Category/ByGame?_aGameRowIds[]={}&_sRecordSchema=Custom&_csvProperties=_idRow,_sName,_sProfileUrl,_sIconUrl,_idParentCategoryRow&_nPerpage=50",
            self.base_url, model, gamebanana_id
        );

        let first_resp = self
            .http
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

        let page_futs = (2..=total_pages.min(10)).map(|page| {
            let url = format!("{}&_nPage={}", base_url, page);
            let http = &self.http;
            async move {
                let resp = http.get(&url).timeout(API_TIMEOUT).send().await.ok()?;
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

        let mut v11_counts: HashMap<u64, (u64, u64)> = HashMap::new();
        let v11_url = format!(
            "{}/apiv11/{}/Categories?_idGameRow={}&_sSort=a_to_z&_bShowEmpty=false",
            self.base_url, model, gamebanana_id
        );
        if let Ok(resp) = self.http.get(&v11_url).timeout(API_TIMEOUT).send().await {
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

        parsed.sort_by(|a, b| {
            if a.parent_id == 0 && b.parent_id == 0 {
                b.item_count
                    .cmp(&a.item_count)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            } else {
                a.name.to_lowercase().cmp(&b.name.to_lowercase())
            }
        });

        self.category_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cache_key, parsed.clone());

        Ok(parsed)
    }

    pub async fn fetch_subcategory_counts(
        &self,
        model_type: &str,
        parent_category_id: u64,
    ) -> Result<HashMap<u64, u64>, String> {
        let model = normalize_model(model_type);
        let cache_key = (model.to_string(), parent_category_id);
        {
            let cache = self
                .subcategory_counts_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = cache.get(&cache_key) {
                return Ok(existing.clone());
            }
        }

        let url = format!(
            "{}/apiv11/{}/Categories?_idCategoryRow={}&_sSort=a_to_z&_bShowEmpty=false",
            self.base_url, model, parent_category_id
        );
        let resp = self
            .http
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
        self.subcategory_counts_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cache_key, counts.clone());
        Ok(counts)
    }

    pub async fn fetch_feed(&self, query: &FeedQuery) -> Result<GameBananaFeedResponse, String> {
        let (url, fetch_per_page, model) = build_feed_url(&self.base_url, query);

        let resp = self
            .http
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

        filter_feed_records(&mut records, query);

        let total_pages = if total_records > 0 {
            ((total_records as f64) / (fetch_per_page.max(1) as f64)).ceil() as u32
        } else if records.len() >= fetch_per_page as usize {
            query.page + 1
        } else {
            query.page.max(1)
        };

        Ok(GameBananaFeedResponse {
            records,
            page: query.page.max(1),
            total_pages: total_pages.max(1),
            total_records,
        })
    }

    pub async fn fetch_mod_details(
        &self,
        model_type: &str,
        mod_id: u64,
    ) -> Result<GameBananaModSummary, String> {
        let model = normalize_model(model_type);
        let props = "_idRow,_sName,_sModelName,_sProfileUrl,_aSubmitter,_tsDateUpdated,_tsDateAdded,_aPreviewMedia,_sText,_sDescription,_aCategory,_aSuperCategory,_aGame,_nViewCount,_nLikeCount,_nDownloadCount,_aFiles,_bIsNsfw";
        let url = format!(
            "{}/apiv6/{}/{}?_csvProperties={}",
            self.base_url, model, mod_id, props
        );
        let resp = self
            .http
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
        parse_mod_record(&json, model_type)
            .ok_or_else(|| "Invalid mod record from GameBanana".into())
    }

    /// Stream an archive into `dest_dir`, notifying `on_progress(downloaded_bytes, total_bytes)`.
    pub async fn download_archive(
        &self,
        dest_dir: &Path,
        task_id: &str,
        download_url: &str,
        file_name: &str,
        on_progress: impl FnMut(u64, u64),
    ) -> Result<PathBuf, String> {
        let url = reqwest::Url::parse(download_url).map_err(|_| "Invalid download URL")?;
        if !trusted_gamebanana_url(&url) {
            return Err("Expected a secure GameBanana download URL.".into());
        }
        self.stream_archive(dest_dir, task_id, url, file_name, on_progress).await
    }

    async fn stream_archive(
        &self,
        dest_dir: &Path,
        task_id: &str,
        url: reqwest::Url,
        file_name: &str,
        mut on_progress: impl FnMut(u64, u64),
    ) -> Result<PathBuf, String> {
        let safe_name = crate::mods::sanitize_folder_name(file_name);
        let target_path = dest_dir.join(format!("{}_{}", task_id, safe_name));

        let resp = tokio::time::timeout(API_TIMEOUT, self.http.get(url).send())
            .await
            .map_err(|_| "Download timed out waiting for GameBanana server response.".to_string())?
            .map_err(|e| format!("Download request failed: {}", e))?;

        if !resp.status().is_success() {
            return Err(format!("Download failed with HTTP {}", resp.status()));
        }

        let total_bytes = resp.content_length().unwrap_or(0);
        let mut file = tokio::fs::File::create_new(&target_path)
            .await
            .map_err(|e| format!("Failed creating download file: {}", e))?;

        let mut downloaded: u64 = 0;
        let mut last_emit: u64 = 0;
        let mut stream = resp.bytes_stream();
        on_progress(0, total_bytes);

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
                    on_progress(downloaded, total_bytes);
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
        if parts.len() != 3 {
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

        let url = reqwest::Url::parse(&download_url).map_err(|_| "Invalid one-click URL")?;
        if !trusted_gamebanana_url(&url) {
            return Err("Expected a secure GameBanana one-click URL.".into());
        }
        let file_id = url.path().strip_prefix("/mmdl/")
            .or_else(|| url.path().strip_prefix("/dl/"))
            .and_then(|id| id.parse::<u64>().ok())
            .ok_or("Invalid GameBanana file ID")?;

        return Ok(DeepLinkInstallPayload {
            raw_uri: trimmed.to_string(),
            download_url,
            model_type,
            mod_id,
            file_id: Some(file_id),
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn builds_feed_url_and_filters_nsfw_category_and_sparking_zero_exclusions() {
        let query = FeedQuery {
            gamebanana_id: SPARKING_ZERO_GB_ID,
            model_type: "Mod".into(),
            sort: "popular".into(),
            page: 2,
            per_page: 18,
            search: Some("Goku".into()),
            category_id: Some(100),
            sub_category_id: None,
            include_nsfw: false,
            hide_zerospark: true,
            hide_colorz: true,
        };
        let (url, per_page, model) = build_feed_url("http://127.0.0.1:9999", &query);
        assert_eq!(model, "Mod");
        assert_eq!(per_page, 50);
        assert!(url.starts_with("http://127.0.0.1:9999/apiv6/Mod/ByName?_sName=*Goku*"));
        assert!(url.contains("_sbIsNsfw%20=%20false"));
        assert!(url.contains("_sOrderBy=_nDownloadCount,DESC"));

        let make_rec = |id: u64, name: &str, cat: u64, nsfw: bool| GameBananaModSummary {
            id,
            model_type: "Mod".into(),
            name: name.into(),
            description: String::new(),
            text_html: None,
            profile_url: String::new(),
            author: "A".into(),
            author_avatar: None,
            category: String::new(),
            root_category: None,
            sub_category: None,
            category_id: Some(cat),
            root_category_id: Some(100),
            category_icon: None,
            preview_image: None,
            screenshots: vec![],
            likes: 0,
            views: 0,
            downloads: 0,
            date_added: 0,
            date_updated: 0,
            is_nsfw: nsfw,
            game_id: Some(SPARKING_ZERO_GB_ID),
            game_name: None,
            files: vec![],
        };

        let mut records = vec![
            make_rec(1, "Goku SSJ", 100, false),
            make_rec(2, "NSFW Goku", 100, true),
            make_rec(3, "ZeroSpark JSON", SPARKING_ZERO_ZEROSPARK_CAT_ID, false),
            make_rec(4, "Goku ColorZ Pack", SPARKING_ZERO_COLORZ_CAT_ID, false),
        ];
        filter_feed_records(&mut records, &query);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, 1);
    }

    #[tokio::test]
    async fn client_fetches_feed_and_streams_download_against_local_mock_http_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                if req.starts_with("GET /apiv6/Mod/ByGame") {
                    let body = r#"[{"_idRow":77,"_sName":"Test Skin","_aSubmitter":{"_sName":"Alice"},"_aFiles":[{"_idRow":9,"_sFile":"skin.zip","_nFilesize":5,"_sDownloadUrl":"http://unused"}]}]"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nx-gbapi-metadata_nrecordcount: 1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else {
                    let body = b"PK\x03\x04hello";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.write_all(body).await;
                }
            }
        });

        let client = GameBananaClient::with_base_url(format!("http://{}", addr));
        let feed = client
            .fetch_feed(&FeedQuery {
                gamebanana_id: 11534,
                model_type: "Mod".into(),
                sort: "recent".into(),
                page: 1,
                per_page: 18,
                search: None,
                category_id: None,
                sub_category_id: None,
                include_nsfw: true,
                hide_zerospark: false,
                hide_colorz: false,
            })
            .await
            .unwrap();
        assert_eq!(feed.records.len(), 1);
        assert_eq!(feed.records[0].name, "Test Skin");
        assert_eq!(feed.total_records, 1);

        let tmp = std::env::temp_dir().join(format!("unverum-gb-dl-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut progress_updates = Vec::new();
        let local_url = format!("http://{addr}/dl/9");
        assert!(client.download_archive(&tmp, "dl-1", &local_url, "skin.zip", |_, _| {}).await.is_err());
        let dl_path = client
            .stream_archive(
                &tmp,
                "dl-1",
                local_url.parse().unwrap(),
                "skin.zip",
                |done, total| progress_updates.push((done, total)),
            )
            .await
            .unwrap();
        assert_eq!(std::fs::read(&dl_path).unwrap(), b"PK\x03\x04hello");
        assert!(progress_updates.iter().any(|&(d, t)| d == 9 && t == 9));

        server.await.unwrap();
        let _ = std::fs::remove_dir_all(&tmp);
    }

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
    fn rejects_untrusted_or_ambiguous_one_click_downloads() {
        for url in [
            "http://gamebanana.com/mmdl/12",
            "https://gamebanana.com.example.org/mmdl/12",
            "https://user@gamebanana.com/mmdl/12",
            "https://gamebanana.com:8443/mmdl/12",
            "https://gamebanana.com/mods/12",
            "https://gamebanana.com/mmdl/",
        ] {
            assert!(parse_unverum_uri(&format!("unverum:{url},Mod,42")).is_err());
        }
        let parsed = parse_unverum_uri("unverum:https://gamebanana.com/mmdl/12?x=99,Mod,42").unwrap();
        assert_eq!(parsed.file_id, Some(12));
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
