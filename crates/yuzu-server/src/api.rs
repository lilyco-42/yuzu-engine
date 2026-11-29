//! HTTP API 层(路由 → 服务 → 仓储)。
//!
//! | 端点 | 说明 |
//! |---|---|
//! | `GET /api/health` | 健康检查 |
//! | `GET /api/archives` | 列出数据目录中的 .xp3 |
//! | `GET /api/archives/:name/files` | 归档条目列表(懒打开索引) |
//! | `GET /api/archives/:name/file?path=…` | 原始提取单个文件(懒解压) |
//! | `GET /api/archives/:name/scn?path=…` | 反编译 SCN 剧本为文本 |
//! | `GET /api/archives/:name/img?path=…` | 解码图像(TLG/PSB→PNG,WebP 透传) |
//! | 其它 | 静态服务 web 目录 |

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path as AxPath, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::decode;
use crate::repo::ArchiveRepo;

/// 解码图像缓存类型(键:归档名+条目路径;值:PNG 字节 + MIME)。
pub type ImageCache = moka::sync::Cache<(String, String), (Arc<Vec<u8>>, &'static str)>;

pub struct AppState {
    pub repo: Arc<ArchiveRepo>,
    pub web_dir: PathBuf,
    pub data_dir: PathBuf,
    /// 解码图像缓存(键:归档名+条目路径;权重:字节数)。重复请求不再解码。
    pub image_cache: ImageCache,
    /// CG 鉴赏索引（首次构建后缓存）。
    pub cg_index: Mutex<Option<serde_json::Value>>,
}

pub fn router(state: Arc<AppState>) -> Router {
    let serve = ServeDir::new(&state.web_dir).append_index_html_on_directories(true);
    // 静态 web 一律 no-cache:每次重新校验,避免旧 index.html/main.js 版本错配
    // (新 JS 引用旧 HTML 缺失的 #id → 启动期 addEventListener 于 null)。
    let no_cache = SetResponseHeaderLayer::overriding(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache"),
    );
    Router::new()
        .merge(api_routes(state))
        .fallback_service(serve)
        .layer(no_cache)
        // 压缩最外层:JSON/HTML/JS/WASM 显著减小;已压缩的 WebP/M4A 由 Content-Type 谓词跳过。
        .layer(tower_http::compression::CompressionLayer::new())
}

/// 纯 API 路由(无静态回退),供嵌入式宿主(如 yuzu-cli web)自行挂载静态资源。
pub fn api_routes(state: Arc<AppState>) -> Router {
    let media_dir = state.data_dir.join("video");
    Router::new()
        .route("/api/health", get(health))
        .route("/api/version", get(version_manifest))
        .route("/api/archives", get(list_archives))
        .route("/api/archives/:name/files", get(archive_files))
        .route("/api/archives/:name/file", get(archive_file))
        .route("/api/archives/:name/scn", get(archive_scn))
        .route("/api/archives/:name/img", get(archive_img))
        .route("/api/cg", get(cg_index))
        .route("/api/media", get(media_list))
        .nest_service("/media", ServeDir::new(media_dir))
        .with_state(state)
}

// ---------- 处理器 ----------

async fn health() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })),
    )
}

/// 版本清单(热更新):引擎/服务端版本 + 各归档的大小与 mtime 指纹。
async fn version_manifest(State(st): State<Arc<AppState>>) -> impl IntoResponse {
    let archives = st.repo.manifest();
    (
        StatusCode::OK,
        Json(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "archives": archives,
        })),
    )
}

async fn list_archives(State(st): State<Arc<AppState>>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({ "archives": st.repo.list_archives() })),
    )
}

async fn archive_files(AxPath(name): AxPath<String>, State(st): State<Arc<AppState>>) -> Response {
    let repo = st.repo.clone();
    let name2 = name.clone();
    match tokio::task::spawn_blocking(move || repo.entries(&name2)).await {
        Ok(Ok(files)) => (
            StatusCode::OK,
            Json(json!({ "archive": name, "count": files.len(), "files": files })),
        )
            .into_response(),
        Ok(Err(e)) => err_response(StatusCode::NOT_FOUND, &e.to_string()),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct EntryQuery {
    path: String,
    /// PIMG 的 CG 变体后缀（如 `ab`）；仅 `/img` 使用。
    #[serde(default)]
    layer: Option<String>,
}

async fn archive_file(
    AxPath(name): AxPath<String>,
    Query(q): Query<EntryQuery>,
    State(st): State<Arc<AppState>>,
) -> Response {
    let repo = st.repo.clone();
    let name2 = name.clone();
    let path2 = q.path.clone();
    match tokio::task::spawn_blocking(move || repo.read(&name2, &path2)).await {
        Ok(Ok(bytes)) => {
            let mime = decode::content_type(&q.path, &bytes);
            bytes_response(bytes, mime)
        }
        Ok(Err(e)) => err_response(StatusCode::NOT_FOUND, &e.to_string()),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn archive_scn(
    AxPath(name): AxPath<String>,
    Query(q): Query<EntryQuery>,
    State(st): State<Arc<AppState>>,
) -> Response {
    let repo = st.repo.clone();
    let name2 = name.clone();
    let path2 = q.path.clone();
    let out = tokio::task::spawn_blocking(move || {
        repo.read(&name2, &path2).and_then(|bytes| {
            decode::decompile_scn(&bytes).map_err(|e| anyhow::anyhow!("反编译失败: {e}"))
        })
    })
    .await;
    match out {
        Ok(Ok(text)) => bytes_response(text.into_bytes(), "text/plain; charset=utf-8"),
        Ok(Err(e)) => err_response(StatusCode::UNPROCESSABLE_ENTITY, &e.to_string()),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn archive_img(
    AxPath(name): AxPath<String>,
    Query(q): Query<EntryQuery>,
    State(st): State<Arc<AppState>>,
) -> Response {
    let layer = q.layer.clone();
    let key = (
        name.clone(),
        match &layer {
            Some(l) => format!("{}#{}", q.path, l),
            None => q.path.clone(),
        },
    );
    if let Some((bytes, mime)) = st.image_cache.get(&key) {
        return bytes_response((*bytes).clone(), mime);
    }
    let repo = st.repo.clone();
    let name2 = name.clone();
    let path2 = q.path.clone();
    let out = tokio::task::spawn_blocking(move || {
        repo.read(&name2, &path2).and_then(|bytes| {
            match layer.as_deref() {
                Some(l) => decode::decode_image_layer(&bytes, l),
                None => decode::decode_image(&bytes),
            }
            .map_err(|e| anyhow::anyhow!("解码失败: {e}"))
        })
    })
    .await;
    match out {
        Ok(Ok((bytes, mime))) => {
            let arc = Arc::new(bytes);
            st.image_cache.insert(key, (arc.clone(), mime));
            bytes_response((*arc).clone(), mime)
        }
        Ok(Err(e)) => err_response(StatusCode::UNPROCESSABLE_ENTITY, &e.to_string()),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

// ---------- CG 鉴赏 / 影片 ----------

const CG_INDEX_VERSION: u32 = 2;

/// 构建 CG 索引：cglist.csv 的变体名 → (PIMG 归档、图层后缀)。
/// 千恋万花把同一 CG 的差分存进一个 PIMG 的多个 layer；`cglist.csv`
/// 只给变体名（`ev101aa` 等），这里通过「PIMG 文件名去掉末位 + 图层名小写」
/// 反推映射（如 `ev101a` + `Aa` → `ev101aa`）。
fn build_cg_index(repo: &ArchiveRepo) -> anyhow::Result<serde_json::Value> {
    let raw = repo.read("data.xp3", r"main\cglist.csv")?;
    let text = yuzu_xp3::scenario::decode(&raw)
        .ok_or_else(|| anyhow::anyhow!("cglist.csv 不是 KiriKiri 文本编码"))?;

    // variant -> (archive, storage path, layer suffix)
    let mut variant_map: HashMap<String, (String, String, Option<String>)> = HashMap::new();
    for entry in repo.entries("evimage1080.xp3")? {
        let name = entry.name;
        if !name.to_ascii_lowercase().ends_with(".pimg") {
            continue;
        }
        let stem = name
            .strip_suffix(".pimg")
            .or_else(|| name.strip_suffix(".PIMG"))
            .unwrap_or(&name);
        if stem.len() < 2 {
            continue;
        }
        let Ok(bytes) = repo.read("evimage1080.xp3", &name) else {
            continue;
        };
        let Ok(pimg) = yuzu_pimg::parse(&bytes) else {
            continue;
        };
        let prefix = &stem[..stem.len() - 1];
        for layer in &pimg.layers {
            if layer.name.is_empty() {
                continue;
            }
            let suffix = layer.name.to_ascii_lowercase();
            let variant = format!("{prefix}{suffix}");
            variant_map
                .entry(variant)
                .or_insert_with(|| ("evimage1080.xp3".to_string(), name.clone(), Some(suffix)));
        }
    }

    // SD 变体是 data1080/patch_data1080 里的独立 PNG（SD001AA.PNG 等），
    // 不在 evimage 的 PIMG 图层里；一并纳入，才能和原作 123 组 CG 对齐。
    for archive in ["data1080.xp3", "patch_data1080.xp3"] {
        let Ok(entries) = repo.entries(archive) else {
            continue;
        };
        for entry in entries {
            let file = entry.name;
            let lower = file.to_ascii_lowercase();
            let Some(stem) = lower.strip_suffix(".png") else {
                continue;
            };
            if !stem.starts_with("sd") || stem.len() < 5 {
                continue;
            }
            variant_map
                .entry(stem.to_string())
                .or_insert_with(|| (archive.to_string(), file.clone(), None));
        }
    }

    let mut groups = Vec::new();
    for line in text.lines() {
        if !line.starts_with("thum_") {
            continue;
        }
        let Some((thumb, list)) = line.split_once('\t') else {
            continue;
        };
        let id = thumb
            .trim_start_matches("thum_")
            .trim_end_matches(',')
            .trim();
        let mut variants = Vec::new();
        let mut seen = HashSet::new();
        for raw in list.split(',') {
            let name = raw.split('|').next().unwrap_or("").trim();
            if name.is_empty() || !seen.insert(name.to_string()) {
                continue;
            }
            if let Some((archive, storage, layer)) = variant_map.get(&name.to_ascii_lowercase()) {
                variants.push(json!({
                    "name": name,
                    "archive": archive,
                    "storage": storage,
                    "layer": layer,
                }));
            } else if name == "END_normal" {
                variants.push(json!({
                    "name": name,
                    "archive": "evimage1080.xp3",
                    "storage": "END_normal.PNG",
                    "layer": null,
                }));
            }
        }
        if variants.is_empty() {
            continue;
        }
        groups.push(json!({
            "id": id,
            "thumb": format!("thum\\thum_{}.jpg", id.to_ascii_uppercase()),
            "variants": variants,
        }));
    }

    Ok(json!({ "version": CG_INDEX_VERSION, "count": groups.len(), "groups": groups }))
}

async fn cg_index(State(st): State<Arc<AppState>>) -> Response {
    if let Some(v) = st.cg_index.lock().unwrap().clone() {
        return Json(v).into_response();
    }
    // CG 索引要解析 112 个 PIMG，首次约数秒；落到数据目录，重启后直接读。
    let cache_path = st.data_dir.join(".yuzu-cg-index.json");
    if let Ok(bytes) = std::fs::read(&cache_path) {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            if v.get("version").and_then(serde_json::Value::as_u64) == Some(CG_INDEX_VERSION as u64)
            {
                *st.cg_index.lock().unwrap() = Some(v.clone());
                return Json(v).into_response();
            }
        }
    }
    let repo = st.repo.clone();
    match tokio::task::spawn_blocking(move || build_cg_index(&repo)).await {
        Ok(Ok(v)) => {
            if let Ok(bytes) = serde_json::to_vec(&v) {
                let _ = std::fs::write(&cache_path, bytes);
            }
            *st.cg_index.lock().unwrap() = Some(v.clone());
            Json(v).into_response()
        }
        Ok(Err(e)) => err_response(StatusCode::UNPROCESSABLE_ENTITY, &e.to_string()),
        Err(e) => err_response(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn media_list(State(st): State<Arc<AppState>>) -> Response {
    let dir = st.data_dir.join("video");
    let mut files = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            let ext = p
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| x.to_ascii_lowercase())
                .unwrap_or_default();
            if (ext == "mp4" || ext == "webm") && p.is_file() {
                files.push(
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    files.sort();
    Json(json!({ "files": files })).into_response()
}

// ---------- 响应工具 ----------

fn err_response(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn bytes_response(bytes: Vec<u8>, mime: &str) -> Response {
    let mut res = Response::new(Body::from(bytes));
    if let Ok(v) = HeaderValue::from_str(mime) {
        res.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    res
}
