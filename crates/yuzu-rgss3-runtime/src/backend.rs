//! 可插拔 Ruby 执行后端。
//! 最小可运行验证：本机 mruby CLI（由 env `YUZU_MRUBY` 指定可执行文件路径）。
//! 同一 trait 后续可接嵌入式 mruby C ABI（Android 原生内核用），Rust 层不变。

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug)]
pub enum Error {
    NotConfigured,
    Io(std::io::Error),
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotConfigured => write!(f, "未配置 mruby（设置 YUZU_MRUBY）"),
            Error::Io(e) => write!(f, "IO: {e}"),
            Error::Failed(s) => write!(f, "Ruby 执行失败: {s}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Ruby 脚本执行后端。
pub trait Backend {
    /// 执行一段受信任的 Ruby 源码，返回 stdout。
    fn eval(&self, source: &str) -> Result<String>;
    fn name(&self) -> &str;
}

/// 本机 mruby CLI 后端。
pub struct MrubyCli {
    exe: PathBuf,
}

impl MrubyCli {
    pub fn from_env() -> Result<Self> {
        let exe = std::env::var_os("YUZU_MRUBY")
            .map(PathBuf::from)
            .ok_or(Error::NotConfigured)?;
        if !exe.exists() {
            return Err(Error::NotConfigured);
        }
        Ok(MrubyCli { exe })
    }

    pub fn new(exe: impl Into<PathBuf>) -> Result<Self> {
        let exe = exe.into();
        if !exe.exists() {
            return Err(Error::NotConfigured);
        }
        Ok(MrubyCli { exe })
    }
}

impl Backend for MrubyCli {
    fn eval(&self, source: &str) -> Result<String> {
        let mut child = Command::new(&self.exe)
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or(Error::NotConfigured)?
            .write_all(source.as_bytes())?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            return Err(Error::Failed(
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn name(&self) -> &str {
        "mruby-cli"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_env_is_not_configured() {
        let saved = std::env::var_os("YUZU_MRUBY");
        std::env::remove_var("YUZU_MRUBY");
        let r = MrubyCli::from_env();
        assert!(matches!(r, Err(Error::NotConfigured)));
        if let Some(v) = saved {
            std::env::set_var("YUZU_MRUBY", v);
        }
    }
}
