//! # yuzu-rgss3-runtime
//!
//! RGSS3 跨平台运行时内核（RPG Maker VX Ace）。分层：
//! - [`marshal`]：Ruby 4.8 Marshal 子集解析（Scripts.rvdata2 / 数据库 rvdata2）；
//! - [`scripts`]：`load_scripts` 解出 [(magic, title, source)]，zlib 解压 Ruby 源码；
//! - [`backend`]：可插拔 Ruby 执行后端（本机 mruby CLI / 未来嵌入式 mruby C ABI）；
//! - [`frame`]：首帧资源（标题图 / 数据库）加载与呈现契约。
//!
//! 安全：仅解析数据、不自动执行归档内代码；所有分配有上界；执行需显式调用后端
//! 并由调用方提供可信脚本（对应 yuzu AGENTS.md 「no execution of imported code」）。

pub mod backend;
pub mod frame;
pub mod marshal;
pub mod scripts;

pub use scripts::{load_scripts, Script};
