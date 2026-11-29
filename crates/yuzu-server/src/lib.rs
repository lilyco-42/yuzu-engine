//! yuzu-server —— yuzu-web 资源后端(库)。
//!
//! 提供懒加载 XP3 资源 / 反编译剧本 / 解码图像的 axum 路由,
//! 以及嵌入式宿主可用的 `serve` / `api_routes`。
//! 独立二进制入口见 `main.rs`;yuzu-cli 的傻瓜模式(`yuzu <file.apk>`)内嵌本库。

pub mod api;
pub mod decode;
pub mod repo;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use repo::ArchiveRepo;

/// 同步阻塞启动服务器(内建 tokio 运行时),供命令行工具调用。
pub fn serve(
    data: impl Into<String>,
    web: impl Into<String>,
    addr: impl Into<String>,
) -> Result<()> {
    let data = data.into();
    let web = web.into();
    let addr = addr.into();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(async {
        let image_cache: api::ImageCache = moka::sync::Cache::builder()
            .max_capacity(128 * 1024 * 1024)
            .weigher(|_k: &(String, String), v: &(Arc<Vec<u8>>, &'static str)| v.0.len() as u32)
            .build();
        let state = Arc::new(api::AppState {
            repo: Arc::new(ArchiveRepo::new(&data)),
            web_dir: PathBuf::from(&web),
            data_dir: PathBuf::from(&data),
            image_cache,
            cg_index: Mutex::new(None),
        });
        let app = api::router(state);
        let listener = tokio::net::TcpListener::bind(&addr).await?;
        println!("yuzu-server 就绪: http://{addr}  (data={data}  web={web})");
        axum::serve(listener, app).await?;
        Ok::<(), anyhow::Error>(())
    })?;
    Ok(())
}

// Blocking C ABI entry; host owns the worker process and its lifetime.
#[no_mangle]
pub extern "C" fn lyco_abi_version() -> u32 {
    1
}

/// # Safety
/// Both pointers must reference valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn lyco_yuzu_serve(
    data: *const std::ffi::c_char,
    web: *const std::ffi::c_char,
    port: u16,
) -> i32 {
    if data.is_null() || web.is_null() || port == 0 {
        return -1;
    }
    std::panic::catch_unwind(|| {
        let Ok(data) = std::ffi::CStr::from_ptr(data).to_str() else {
            return -1;
        };
        let Ok(web) = std::ffi::CStr::from_ptr(web).to_str() else {
            return -1;
        };
        match serve(data, web, format!("127.0.0.1:{port}")) {
            Ok(()) => 0,
            Err(_) => -2,
        }
    })
    .unwrap_or(-3)
}
