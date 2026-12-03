//! ABI2 内核端到端验证：YUZU_GAME_DIR 指向真实游戏，调用 C ABI 的 boot/probe。
use std::ffi::CString;

fn main() {
    let dir = std::env::var("YUZU_GAME_DIR").expect("需要 YUZU_GAME_DIR");
    let out = std::env::temp_dir().join("rgss3_abi2_boot.json");
    let d = CString::new(dir).unwrap();
    let o = CString::new(out.to_str().unwrap()).unwrap();
    let version = yuzu_rgss3_server::lyco_abi_version();
    let n = unsafe { yuzu_rgss3_server::lyco_rgss3_boot(d.as_ptr(), o.as_ptr()) };
    println!("abi_version={version} boot_scripts={n}");
    println!("boot_json={}", std::fs::read_to_string(&out).unwrap());
    assert_eq!(version, 2);
    assert!(n >= 393, "真实 BS2 应有 393 脚本, 得到 {n}");
}
