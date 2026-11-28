//! yuzu-engine × Lilyco：一个注册表同时提供 CLI / Web GUI / MCP。
//!
//! - `library`：扫描本地 XP3/APK，返回 Table 视图（只读 T0，MCP 可调用）
//! - `play`：启动本地 yuzu 资源服务，返回播放器 URL（有副作用 T1，MCP 默认拒绝）
//! - `sessions`：列出当前进程内启动的会话（只读 T0）
//!
//! GUI：`yuzu-lilyco --gui`；MCP：`yuzu-lilyco --mcp`。
//! 播放器本身仍是 yuzu-web；本 crate 是控制面/游戏库，不是渲染内核。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lilyco::__core::safety::{DenyElevated, Interactive, SafetyPolicy};
use lilyco::prelude::*;
use lilyco::{detect_registry_backend, Backend};
use serde_json::json;

#[derive(Clone)]
struct Session {
    id: String,
    data: String,
    url: String,
    started: u64,
}

static SESSIONS: OnceLock<Mutex<Vec<Session>>> = OnceLock::new();

fn sessions() -> &'static Mutex<Vec<Session>> {
    SESSIONS.get_or_init(|| Mutex::new(Vec::new()))
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ── 游戏库 ────────────────────────────────────────────────

#[derive(App)]
#[app(
    name = "library",
    about = "扫描本地游戏库（XP3/APK）",
    run = "run_library"
)]
#[view(id = "library", title = "游戏库", kind = "table")]
struct Library {
    /// 要扫描的目录
    #[arg(default = ".")]
    dir: String,
}

fn run_library(app: &Library, ctx: &Context) -> Result<serde_json::Value, AppError> {
    let dir = Path::new(&app.dir);
    if !dir.is_dir() {
        return Err(AppError::InvalidArg(format!("目录不存在: {}", app.dir)));
    }

    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .collect();
    entries.sort();

    let mut rows = Vec::new();
    for path in entries {
        let Some(ext) = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
        else {
            continue;
        };
        if ext != "xp3" && ext != "apk" {
            continue;
        }
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        rows.push(vec![
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            ext.to_uppercase(),
            format!("{:.1}", size as f64 / 1024.0 / 1024.0),
        ]);
    }

    ctx.view(
        "library",
        Component::Table {
            caption: Some(format!("{} 个候选", rows.len())),
            columns: vec!["文件".into(), "类型".into(), "大小(MB)".into()],
            rows: rows.clone(),
            sortable: true,
        },
    );
    let result = json!({
        "dir": app.dir,
        "count": rows.len(),
        "items": rows,
    });
    ctx.done(result.clone(), 0);
    Ok(result)
}

// ── 会话启动 ──────────────────────────────────────────────

#[derive(App)]
#[app(
    name = "play",
    about = "启动本地 yuzu 资源服务并返回播放器地址",
    run = "run_play",
    safety = "t1"
)]
#[view(id = "play", title = "会话", kind = "card")]
struct Play {
    /// 已解包的游戏数据目录（含 *.xp3）
    data: String,
    /// 播放器前端目录（参数名避开 Lilyco 的后端标志 --web）
    #[arg(default = "web")]
    web_dir: String,
    /// 本地端口（Lilyco 端口分配：4300 游戏段）
    #[arg(default = 4300, range = 4300..=4399)]
    port: u16,
}

fn run_play(app: &Play, ctx: &Context) -> Result<serde_json::Value, AppError> {
    if !Path::new(&app.data).is_dir() {
        return Err(AppError::InvalidArg(format!(
            "数据目录不存在: {}",
            app.data
        )));
    }
    if !Path::new(&app.web_dir).is_dir() {
        return Err(AppError::InvalidArg(format!(
            "web 目录不存在: {}",
            app.web_dir
        )));
    }

    let id = format!("yuzu-{}", app.port);
    {
        let list = sessions().lock().unwrap();
        if list.iter().any(|s| s.id == id) {
            return Err(AppError::InvalidArg(format!("端口 {} 已有会话", app.port)));
        }
    }

    let url = format!("http://127.0.0.1:{}/", app.port);
    let addr = format!("127.0.0.1:{}", app.port);
    let data = app.data.clone();
    let web = app.web_dir.clone();

    ctx.emit(Progress::Started {
        total: Some(2),
        message: Some("启动本地资源服务".into()),
    });

    // yuzu-server 的 serve 是同步阻塞 + 自带 tokio runtime；放线程里，不阻塞 Lilyco。
    std::thread::Builder::new()
        .name(format!("yuzu-serve-{}", app.port))
        .spawn(move || {
            if let Err(e) = yuzu_server::serve(data, web, addr) {
                eprintln!("[yuzu-lilyco] server error: {e}");
            }
        })
        .map_err(|e| AppError::Runtime(format!("启动服务线程失败: {e}")))?;

    ctx.tick(1, Some(2), "等待端口就绪");
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut ready = false;
    while Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", app.port)).is_ok() {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if !ready {
        return Err(AppError::Runtime(format!("服务未在端口 {} 就绪", app.port)));
    }

    let session = Session {
        id: id.clone(),
        data: app.data.clone(),
        url: url.clone(),
        started: now_unix(),
    };
    {
        let mut list = sessions().lock().unwrap();
        list.retain(|s| s.id != id);
        list.push(session);
    }

    ctx.tick(2, Some(2), "就绪");
    ctx.view(
        "play",
        Component::Alert {
            title: "播放器已启动".into(),
            description: Some(format!("打开 {url}")),
            tone: Tone::Success,
        },
    );
    let result = json!({
        "id": id,
        "url": url,
        "port": app.port,
        "data": app.data,
    });
    ctx.done(result.clone(), 0);
    Ok(result)
}

// ── 会话列表 ──────────────────────────────────────────────

#[derive(App)]
#[app(
    name = "sessions",
    about = "列出当前进程内启动的 yuzu 会话",
    run = "run_sessions"
)]
#[view(id = "sessions", title = "运行中会话", kind = "table")]
struct Sessions {
    /// 保留参数（当前无过滤）
    #[arg(default = false)]
    compact: bool,
}

fn run_sessions(_app: &Sessions, ctx: &Context) -> Result<serde_json::Value, AppError> {
    let _ = _app.compact; // 保留参数位；当前不过滤
    let list = sessions().lock().unwrap().clone();
    let rows: Vec<Vec<String>> = list
        .iter()
        .map(|s| {
            vec![
                s.id.clone(),
                s.data.clone(),
                s.url.clone(),
                s.started.to_string(),
            ]
        })
        .collect();

    ctx.view(
        "sessions",
        Component::Table {
            caption: Some(format!("{} 个会话", rows.len())),
            columns: vec![
                "ID".into(),
                "数据目录".into(),
                "URL".into(),
                "启动时间".into(),
            ],
            rows: rows.clone(),
            sortable: true,
        },
    );
    let result = json!({
        "count": list.len(),
        "sessions": list.iter().map(|s| json!({
            "id": s.id,
            "data": s.data,
            "url": s.url,
            "started": s.started,
        })).collect::<Vec<_>>(),
    });
    ctx.done(result.clone(), 0);
    Ok(result)
}

fn main() {
    // 仅 GUI 使用游戏段 4301，避免 Lilyco 默认 8080 与常见服务冲突。
    // 不能无条件设置 LILYCO_PORT：Lilyco 会把它当作 Web 后端信号，导致普通 CLI 命令也去起 GUI。
    let gui = std::env::args().any(|arg| arg == "--gui");
    if gui && std::env::var_os("LILYCO_PORT").is_none() {
        std::env::set_var("LILYCO_PORT", "4301");
    }

    // 关键：Registry 默认 DenyElevated，且安全门在 register 时就包住 handler。
    // 必须在注册前按调用面选策略：CLI/GUI 用 Interactive（T1 人工确认），MCP 用 DenyElevated。
    let backend = detect_registry_backend();
    let policy: Arc<dyn SafetyPolicy> = match backend {
        Backend::Mcp => Arc::new(DenyElevated),
        _ => Arc::new(Interactive),
    };
    let mut registry = Registry::new().with_policy(policy);
    registry
        .register(RegisteredCommand::from_app::<Library>())
        .expect("register library");
    registry
        .register(RegisteredCommand::from_app::<Play>())
        .expect("register play");
    registry
        .register(RegisteredCommand::from_app::<Sessions>())
        .expect("register sessions");
    lilyco::run_registry_with("yuzu-lilyco", registry, backend);
}
