//! RGSS3 内核最小可运行验证：
//!   YUZU_GAME_DIR=/path/to/game YUZU_MRUBY=/path/to/mruby \
//!     cargo run -p yuzu-rgss3-runtime --example boot -- [scripts.rvdata2 路径]
//! 输出：脚本数、首个脚本、mruby 求值结果、首帧契约。
use std::env;
use std::fs;
use std::path::PathBuf;
use yuzu_rgss3_runtime::{
    backend::{Backend, MrubyCli},
    frame, load_scripts,
};

fn main() {
    let game_dir = PathBuf::from(env::var("YUZU_GAME_DIR").expect("需要 YUZU_GAME_DIR"));
    let scripts_path = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| game_dir.join("Data/Scripts.rvdata2"));
    let bytes = fs::read(&scripts_path).expect("读 Scripts.rvdata2 失败");
    let scripts = load_scripts(&bytes).expect("脚本解包失败");
    println!("game={}", game_dir.display());
    println!("scripts={}", scripts.len());
    if let Some(first) = scripts.first() {
        println!(
            "first_script magic={} title={:?} source_len={}",
            first.magic,
            first.title,
            first.source.len()
        );
    }
    let backend = MrubyCli::from_env().expect("需要 YUZU_MRUBY 指向 mruby 可执行文件");
    let boot = yuzu_rgss3_runtime::frame::pick_boot_script(&scripts)
        .or_else(|| scripts.iter().find(|s| !s.source.trim().is_empty()))
        .expect("没有可执行脚本");
    println!(
        "boot_script title={:?} source_len={}",
        boot.title,
        boot.source.len()
    );
    let probe = format!("{}\nputs Vocab::ShopBuy\n", boot.source);
    let result = backend.eval(&probe).unwrap_or_else(|e| {
        eprintln!("mruby 执行首个脚本失败: {e}");
        String::new()
    });
    let sample = if !result.trim().is_empty() {
        result.trim().to_string()
    } else {
        "OK".to_string()
    };
    let frame = frame::describe(&game_dir, &scripts, backend.name(), sample);
    println!("-- 首帧契约 --");
    println!(
        "backend={} title_image={} game_title={} sample={:?}",
        frame.backend, frame.title_image, frame.game_title, frame.sample_text
    );
}
