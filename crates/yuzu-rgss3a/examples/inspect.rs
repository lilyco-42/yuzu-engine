//! RGSS3a 实档检视器：YGSS3A_PATH 环境变量指向归档，list/unpack 两种模式。
//! 用法：
//!   YGSS3A_PATH=/path/Game.rgss3a cargo run -p yuzu-rgss3a --example inspect -- list
//!   YGSS3A_PATH=... cargo run -p yuzu-rgss3a --example inspect -- unpack /out 'rvdata2|png|ogg'
use std::collections::hash_map::DefaultHasher;
use std::env;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use yuzu_rgss3a::Archive;

fn short_hash(data: &[u8]) -> String {
    let mut h = DefaultHasher::new();
    data.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn main() {
    let path = env::var("YGSS3A_PATH").expect("需要设置 YGSS3A_PATH");
    let mode = env::args().nth(1).unwrap_or_else(|| "list".into());
    let mut ar = Archive::open(&path).expect("打开归档失败");
    println!("version={} entries={}", ar.version(), ar.len());
    match mode.as_str() {
        "list" => {
            let mut counts = std::collections::BTreeMap::new();
            for e in ar.entries() {
                let ext = e.name.rsplit_once('.').map(|x| x.1).unwrap_or("(none)");
                *counts.entry(ext.to_string()).or_insert(0usize) += 1;
            }
            println!("-- 按扩展名统计 --");
            for (ext, n) in &counts {
                println!("  {ext}: {n}");
            }
            println!("-- 前 5 条 --");
            for e in ar.entries().iter().take(5) {
                println!("  {} size={}", e.name, e.size);
            }
        }
        "unpack" => {
            let out = env::args().nth(2).expect("需要输出目录");
            let filter = env::args().nth(3).unwrap_or_default();
            let out = PathBuf::from(out);
            fs::create_dir_all(&out).unwrap();
            let mut total = 0usize;
            let names: Vec<String> = ar
                .entries()
                .iter()
                .filter(|e| filter.is_empty() || e.name.contains(&filter))
                .map(|e| e.name.clone())
                .collect();
            for name in names {
                let data = ar.read(&name).unwrap();
                let hash = short_hash(&data);
                let dest = out.join(&name);
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::write(&dest, &data).unwrap();
                println!("{} bytes={} hash={}", name, data.len(), hash);
                total += 1;
            }
            println!("解出 {total} 个文件到 {}", out.display());
        }
        other => panic!("未知模式: {other}"),
    }
}
