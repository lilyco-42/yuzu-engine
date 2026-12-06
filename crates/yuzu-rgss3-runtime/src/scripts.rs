//! Scripts.rvdata2 → Ruby 源码表。
//! 格式：Ruby marshal 数组，每项 [magic:int, title:bytes, zlib压缩code:bytes]；
//! 用 flate2 解压得到 Ruby 源码（RGSS3 的 Scripts.rvdata2 用 zlib）。

use crate::marshal;
use std::io::Read;

#[derive(Debug, Clone)]
pub struct Script {
    pub magic: i64,
    pub title: String,
    pub source: String,
}

#[derive(Debug)]
pub enum Error {
    Marshal(marshal::Error),
    BadEntry(String),
    Format(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Marshal(e) => write!(f, "marshal: {e}"),
            Error::BadEntry(s) => write!(f, "脚本条目非法: {s}"),
            Error::Format(s) => write!(f, "脚本格式: {s}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<marshal::Error> for Error {
    fn from(e: marshal::Error) -> Self {
        Error::Marshal(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// 解出全部脚本（含原顺序）。
pub fn load_scripts(bytes: &[u8]) -> Result<Vec<Script>> {
    let root = marshal::load(bytes)?;
    let arr = root
        .as_array()
        .ok_or_else(|| Error::Format("Scripts.rvdata2 顶层不是数组".into()))?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let fields = item
            .as_array()
            .ok_or_else(|| Error::BadEntry(format!("第 {i} 项不是数组")))?;
        if fields.len() < 3 {
            return Err(Error::BadEntry(format!("第 {i} 项字段不足 3")));
        }
        let magic = fields[0]
            .as_int()
            .ok_or_else(|| Error::BadEntry(format!("第 {i} 项 magic 非整数")))?;
        let title = String::from_utf8_lossy(fields[1].as_bytes().unwrap_or(b"")).into_owned();
        let compressed = fields[2]
            .as_bytes()
            .ok_or_else(|| Error::BadEntry(format!("第 {i} 项 code 非字节串")))?;
        let mut decoder = flate2::read::ZlibDecoder::new(compressed);
        let mut source = String::new();
        decoder
            .read_to_string(&mut source)
            .map_err(|e| Error::Format(format!("第 {i} 项 zlib 解压失败: {e}")))?;
        out.push(Script {
            magic,
            title,
            source,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn enc_fix(n: usize) -> Vec<u8> {
        if n <= 122 {
            vec![(n + 5) as u8]
        } else {
            let bytes = (n as i64).to_le_bytes();
            let mut v = vec![4u8 + 5];
            v.extend_from_slice(&bytes[..4]);
            v
        }
    }

    fn fixture() -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(b"module Vocab\n  A = 1\nend\n").unwrap();
        let code = z.finish().unwrap();
        let mut d = vec![4, 8, b'['];
        d.extend_from_slice(&enc_fix(1));
        d.push(b'[');
        d.extend_from_slice(&enc_fix(3));
        d.push(b'i');
        d.extend_from_slice(&enc_fix(1));
        d.push(b'"');
        d.extend_from_slice(&enc_fix(2));
        d.extend_from_slice(b"OK");
        d.push(b'"');
        d.extend_from_slice(&enc_fix(code.len()));
        d.extend_from_slice(&code);
        d
    }

    #[test]
    fn extracts_scripts() {
        let scripts = load_scripts(&fixture()).unwrap();
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].magic, 1);
        assert_eq!(scripts[0].title, "OK");
        assert!(scripts[0].source.contains("module Vocab"));
    }
}
