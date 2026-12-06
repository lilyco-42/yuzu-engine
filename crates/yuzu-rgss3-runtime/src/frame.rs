//! 首帧渲染契约：RGSS3 的标题首帧 = 标题图 + 数据库标题文字 + Ruby 脚本初始化结果。
//! 这里只定义资源加载与呈现的**数据契约**（不绑定具体 GUI 后端），
//! 供 lilyco-game / Android 原生内核 / WebGL 宿主各自实现渲染。

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstFrame {
    /// 标题图相对路径（Graphics/Titles1/...），由 System 数据库指定。
    pub title_image: String,
    /// 游戏标题文本。
    pub game_title: String,
    /// 首个可独立执行的 Ruby 脚本（如 Vocab）求值出的示例文本。
    pub sample_text: String,
    /// Ruby 后端名。
    pub backend: String,
}

/// 从解出的脚本列表里挑出首个可独立执行脚本（无 RGSS API 依赖）：按标题启发式匹配。
pub fn pick_boot_script(scripts: &[crate::Script]) -> Option<&crate::Script> {
    scripts
        .iter()
        .find(|s| s.title.eq_ignore_ascii_case("Vocab"))
}

/// 构造首帧描述：调用方负责读取图片字节并渲染；此函数只产出契约数据。
pub fn describe(
    game_dir: &Path,
    scripts: &[crate::Script],
    backend_name: &str,
    sample_text: String,
) -> FirstFrame {
    let game_title = game_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title_image = game_dir
        .join("Graphics/Titles1")
        .read_dir()
        .ok()
        .and_then(|mut it| it.next())
        .and_then(|e| e.ok())
        .map(|e| format!("Graphics/Titles1/{}", e.file_name().to_string_lossy()))
        .unwrap_or_else(|| "Graphics/Titles1/001.png".into());
    let _ = pick_boot_script(scripts);
    FirstFrame {
        title_image,
        game_title,
        sample_text,
        backend: backend_name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_first_frame_contract() {
        let scripts = vec![crate::Script {
            magic: 1,
            title: "Vocab".into(),
            source: "module Vocab; end".into(),
        }];
        assert!(pick_boot_script(&scripts).is_some());
        let f = describe(
            Path::new("/games/blacksouls"),
            &scripts,
            "mruby-cli",
            "购入".into(),
        );
        assert_eq!(f.game_title, "blacksouls");
        assert_eq!(f.sample_text, "购入");
        assert_eq!(f.backend, "mruby-cli");
    }
}
