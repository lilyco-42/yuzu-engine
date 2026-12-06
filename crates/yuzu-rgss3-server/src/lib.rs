//! RGSS3 原生内核 C ABI2（供 lilyco-webview Android JNI dlopen 加载）。
//!
//! 与 ABI1(`lyco_yuzu_serve` / KiriKiri)并列，版本通过 [`lyco_abi_version`] 区分：
//! - ABI1 = 1（yuzu-server，KiriKiri Web 服务）
//! - ABI2 = 2（本 crate，RGSS3 解包 + 脚本引导，纯 Rust 无网络依赖，便于 Android 原生）
//!
//! 所有入口 `catch_unwind`，只接受 NUL 结尾 UTF-8 路径，不做任何自动代码执行。

use std::ffi::CStr;
use std::os::raw::c_char;

/// ABI 版本：2 = RGSS3 原生内核。
#[no_mangle]
pub extern "C" fn lyco_abi_version() -> u32 {
    2
}

unsafe fn cstr(p: *const c_char) -> Option<&'static str> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok()
}

/// 解析 RGSS3a 归档，成功返回条目数（>=0），失败返回负错误码。
///
/// # Safety
/// `archive` 必须是有效 NUL 结尾 UTF-8 路径。
#[no_mangle]
pub unsafe extern "C" fn lyco_rgss3_probe(archive: *const c_char) -> i32 {
    std::panic::catch_unwind(|| -> i32 {
        let Some(path) = cstr(archive) else { return -1 };
        let Ok(ar) = yuzu_rgss3a::Archive::open(path) else {
            return -2;
        };
        ar.len() as i32
    })
    .unwrap_or(-99)
}

/// 引导游戏：解出 `Data/Scripts.rvdata2` 的脚本数并写首帧 JSON 到 `out_json`。
/// 返回脚本数（>=0），失败返回负错误码。不执行脚本（执行由宿主按 ABI 约定决定）。
///
/// # Safety
/// 两个指针必须是有效 NUL 结尾 UTF-8 路径。
#[no_mangle]
pub unsafe extern "C" fn lyco_rgss3_boot(game_dir: *const c_char, out_json: *const c_char) -> i32 {
    std::panic::catch_unwind(|| -> i32 {
        let Some(dir) = cstr(game_dir) else { return -1 };
        let Some(out) = cstr(out_json) else { return -1 };
        let root = std::path::Path::new(dir);
        let scripts_path = root.join("Data/Scripts.rvdata2");
        let Ok(bytes) = std::fs::read(&scripts_path) else {
            return -2;
        };
        let Ok(scripts) = yuzu_rgss3_runtime::load_scripts(&bytes) else {
            return -3;
        };
        let count = scripts.len() as i32;
        let title_image = root
            .join("Graphics/Titles1")
            .read_dir()
            .ok()
            .and_then(|mut it| it.next())
            .and_then(|e| e.ok())
            .map(|e| format!("Graphics/Titles1/{}", e.file_name().to_string_lossy()))
            .unwrap_or_default();
        let first = scripts.first().map(|s| s.title.clone()).unwrap_or_default();
        let json = serde_json::json!({
            "abi": 2,
            "engine": "rgss3",
            "scripts": count,
            "first_script": first,
            "title_image": title_image,
            "game": root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        });
        let Ok(payload) = serde_json::to_vec(&json) else {
            return -4;
        };
        if std::fs::write(out, payload).is_err() {
            return -5;
        }
        count
    })
    .unwrap_or(-99)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_is_two() {
        assert_eq!(lyco_abi_version(), 2);
    }

    #[test]
    fn null_pointers_return_negative() {
        unsafe {
            assert_eq!(lyco_rgss3_probe(std::ptr::null()), -1);
            assert_eq!(lyco_rgss3_boot(std::ptr::null(), std::ptr::null()), -1);
        }
    }
}
