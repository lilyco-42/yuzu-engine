//! # yuzu-rgss3a
//!
//! RPG Maker VX Ace / XP / VX 的 RGSS 归档读取器（`.rgss3a` / `.rgss2a` / `.rgssad`）。
//!
//! 格式（与 `luxrck/rgssad` / GARbro 对齐）：
//! - 8 字节头 `RGSSAD\0` + 版本（1=RGSSAD, 2=rgss2a, 3=rgss3a）；
//! - v3：头后 4 字节初始 magic，TOC 的 `magic = init*9+3`；
//! - TOC 每条 16 字节：offset / size / start_magic / name_len，全部 XOR 当前 magic；
//!   文件名按 `(magic >> 8*(i%4))` 逐字节 XOR，`\\` 归一化为 `/`；
//! - 数据：按 `advance_magic` 生成密钥流逐 u32 XOR（先取旧 magic 再 `magic=magic*7+3`），
//!   尾部不足 4 字节按字节 XOR 低字节；RGSS 归档本身不压缩，解出即 Ruby Marshal 数据。
//!
//! 安全：条目数/名字长/偏移/大小均有上界并校验越界；拒绝绝对路径与 `..` 穿越；
//! 不执行任何归档内代码（仅返回字节）。对应 yuzu AGENTS.md 的 L0 检测 / L1 索引 /
//! L2 预览分级与「untrusted archive」约束。

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path};

const HEADER: &[u8; 7] = b"RGSSAD\0";
const MAX_ENTRIES: usize = 1_000_000;
const MAX_NAME_LEN: u32 = 4096;

#[derive(Debug)]
pub enum Error {
    NotRgss,
    UnsupportedVersion(u8),
    Io(std::io::Error),
    BadIndex(String),
    OutOfBounds(String),
    UnsafeName(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotRgss => write!(f, "不是 RGSS 归档（魔数不符）"),
            Error::UnsupportedVersion(v) => write!(f, "不支持的 RGSS 版本: {v}"),
            Error::Io(e) => write!(f, "IO: {e}"),
            Error::BadIndex(s) => write!(f, "RGSS 索引非法: {s}"),
            Error::OutOfBounds(s) => write!(f, "RGSS 数据越界: {s}"),
            Error::UnsafeName(s) => write!(f, "RGSS 文件名不安全: {s}"),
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

fn advance_magic(magic: &mut u32) -> u32 {
    let old = *magic;
    *magic = magic.wrapping_mul(7).wrapping_add(3);
    old
}

fn read_u32(stream: &mut File) -> Result<u32> {
    let mut buf = [0u8; 4];
    stream.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

/// 归档内单个条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 归一化后的相对路径（`/` 分隔）。
    pub name: String,
    /// 数据在归档内的偏移。
    pub offset: u32,
    /// 数据长度。
    pub size: u32,
    /// 该条目的起始 XOR magic。
    pub start_magic: u32,
}

/// 已解析的 RGSS 归档（持有文件句柄，按需读取条目）。
pub struct Archive {
    version: u8,
    entries: Vec<Entry>,
    index: HashMap<String, usize>,
    stream: File,
    file_len: u64,
}

impl Archive {
    /// 打开并解析归档索引。
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut stream = File::open(path)?;
        let file_len = stream.metadata()?.len();
        let mut header = [0u8; 8];
        stream.read_exact(&mut header)?;
        if &header[..7] != HEADER {
            return Err(Error::NotRgss);
        }
        let version = header[7];
        if !(1..=3).contains(&version) {
            return Err(Error::UnsupportedVersion(version));
        }
        let entries = if version == 3 {
            read_index_v3(&mut stream, file_len)?
        } else {
            read_index_v1_v2(&mut stream, file_len, version)?
        };
        let mut index = HashMap::with_capacity(entries.len());
        for (i, e) in entries.iter().enumerate() {
            index.entry(e.name.clone()).or_insert(i);
        }
        stream.seek(SeekFrom::Start(0))?;
        Ok(Archive {
            version,
            entries,
            index,
            stream,
            file_len,
        })
    }

    pub fn version(&self) -> u8 {
        self.version
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn find(&self, name: &str) -> Option<&Entry> {
        self.index.get(name).map(|i| &self.entries[*i])
    }

    /// 读取并解密整条数据。
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let i = *self
            .index
            .get(name)
            .ok_or_else(|| Error::BadIndex(format!("条目不存在: {name}")))?;
        let entry = self.entries[i].clone();
        self.read_entry(&entry)
    }

    fn read_entry(&mut self, entry: &Entry) -> Result<Vec<u8>> {
        let end = entry.offset as u64 + entry.size as u64;
        if end > self.file_len {
            return Err(Error::OutOfBounds(format!(
                "{} offset={} size={} 超出文件长度 {}",
                entry.name, entry.offset, entry.size, self.file_len
            )));
        }
        self.stream.seek(SeekFrom::Start(entry.offset as u64))?;
        let mut buf = vec![0u8; entry.size as usize];
        self.stream.read_exact(&mut buf)?;
        decrypt_in_place(&mut buf, entry.start_magic);
        Ok(buf)
    }
}

fn safe_name(raw: &[u8]) -> Result<String> {
    let s =
        String::from_utf8(raw.to_vec()).map_err(|_| Error::BadIndex("文件名不是 UTF-8".into()))?;
    let normalized = s.replace('\\', "/");
    let path = Path::new(&normalized);
    if path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(Error::UnsafeName(normalized));
    }
    Ok(normalized)
}

fn read_index_v3(stream: &mut File, file_len: u64) -> Result<Vec<Entry>> {
    let mut magic = read_u32(stream)?;
    magic = magic.wrapping_mul(9).wrapping_add(3);
    let mut entries = Vec::new();
    while entries.len() < MAX_ENTRIES {
        let mut offset = read_u32(stream)?;
        offset ^= magic;
        if offset == 0 {
            break;
        }
        let mut size = read_u32(stream)?;
        size ^= magic;
        let mut start_magic = read_u32(stream)?;
        start_magic ^= magic;
        let mut name_len = read_u32(stream)?;
        name_len ^= magic;
        if name_len == 0 || name_len > MAX_NAME_LEN {
            return Err(Error::BadIndex(format!("非法文件名长度: {name_len}")));
        }
        let mut name = vec![0u8; name_len as usize];
        stream.read_exact(&mut name)?;
        for (i, b) in name.iter_mut().enumerate() {
            *b ^= (magic >> (8 * (i % 4))) as u8;
        }
        let name = safe_name(&name)?;
        if offset as u64 + size as u64 > file_len {
            return Err(Error::OutOfBounds(format!("{name} 数据越界")));
        }
        entries.push(Entry {
            name,
            offset,
            size,
            start_magic,
        });
    }
    Ok(entries)
}

fn read_index_v1_v2(stream: &mut File, file_len: u64, version: u8) -> Result<Vec<Entry>> {
    let _ = version;
    let mut magic = 0xDEAD_CAFE_u32;
    let mut entries = Vec::new();
    loop {
        let name_len = match read_u32(stream) {
            Ok(v) => v,
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e),
        };
        let name_len = name_len ^ advance_magic(&mut magic);
        if name_len == 0 || name_len > MAX_NAME_LEN {
            return Err(Error::BadIndex(format!("非法文件名长度: {name_len}")));
        }
        let mut name = vec![0u8; name_len as usize];
        stream.read_exact(&mut name)?;
        for b in name.iter_mut() {
            *b ^= advance_magic(&mut magic) as u8;
        }
        let name = safe_name(&name)?;
        let mut size = read_u32(stream)?;
        size ^= advance_magic(&mut magic);
        let offset = stream.stream_position()? as u32;
        let start_magic = magic;
        if offset as u64 + size as u64 > file_len {
            return Err(Error::OutOfBounds(format!("{name} 数据越界")));
        }
        stream.seek(SeekFrom::Current(size as i64))?;
        entries.push(Entry {
            name,
            offset,
            size,
            start_magic,
        });
        if entries.len() >= MAX_ENTRIES {
            break;
        }
    }
    Ok(entries)
}

fn decrypt_in_place(buf: &mut [u8], start_magic: u32) {
    let mut magic = start_magic;
    let chunks = buf.len() / 4;
    for chunk in buf[..chunks * 4].chunks_exact_mut(4) {
        let key = advance_magic(&mut magic);
        let v = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) ^ key;
        chunk.copy_from_slice(&v.to_le_bytes());
    }
    for (i, b) in buf[chunks * 4..].iter_mut().enumerate() {
        *b ^= (magic >> (i * 8)) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn advance(m: u32) -> (u32, u32) {
        let old = m;
        (old, m.wrapping_mul(7).wrapping_add(3))
    }

    fn encrypt(data: &[u8], start_magic: u32) -> Vec<u8> {
        let mut out = data.to_vec();
        let mut magic = start_magic;
        for chunk in out.chunks_exact_mut(4) {
            let (key, m) = advance(magic);
            magic = m;
            let v = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) ^ key;
            chunk.copy_from_slice(&v.to_le_bytes());
        }
        for (i, b) in out[data.len() / 4 * 4..].iter_mut().enumerate() {
            *b ^= (magic >> (i * 8)) as u8;
        }
        out
    }

    fn fixture_v3(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RGSSAD\0\x03");
        let init: u32 = 0x6343;
        out.extend_from_slice(&init.to_le_bytes());
        let toc_magic = init.wrapping_mul(9).wrapping_add(3);
        let name_bytes: usize = entries.iter().map(|(n, _)| n.len()).sum();
        let mut off = (12 + 16 * entries.len() + name_bytes + 4) as u32;
        let mut toc = Vec::new();
        for (name, data) in entries {
            let nb = name.as_bytes();
            toc.extend_from_slice(&(off ^ toc_magic).to_le_bytes());
            toc.extend_from_slice(&((data.len() as u32) ^ toc_magic).to_le_bytes());
            let sm = 0xDEAD_CAFE_u32;
            toc.extend_from_slice(&(sm ^ toc_magic).to_le_bytes());
            toc.extend_from_slice(&((nb.len() as u32) ^ toc_magic).to_le_bytes());
            let enc_name: Vec<u8> = nb
                .iter()
                .enumerate()
                .map(|(i, b)| b ^ (toc_magic >> (8 * (i % 4))) as u8)
                .collect();
            toc.extend_from_slice(&enc_name);
            off += data.len() as u32;
        }
        toc.extend_from_slice(&toc_magic.to_le_bytes());
        out.extend_from_slice(&toc);
        for (_, data) in entries {
            out.extend_from_slice(&encrypt(data, 0xDEAD_CAFE_u32));
        }
        out
    }

    #[test]
    fn detects_magic_and_version() {
        assert!(matches!(Archive::open("/nonexistent"), Err(Error::Io(_))));
        let mut f = File::create(std::env::temp_dir().join("yuzu-rgss3a-bad.bin")).unwrap();
        f.write_all(b"NOTRGSS\x00\x03").unwrap();
        assert!(matches!(
            Archive::open(std::env::temp_dir().join("yuzu-rgss3a-bad.bin")),
            Err(Error::NotRgss)
        ));
    }

    #[test]
    fn parses_v3_index_and_reads_data() {
        let bytes = fixture_v3(&[
            (
                "Data/System.rvdata2",
                &[0x04, 0x08, 0x5b, 0x29, 0x30, 0x6f, 0xAA],
            ),
            ("Graphics/Title.png", b"\x89PNG\r\n\x1a\n"),
        ]);
        let path = std::env::temp_dir().join("yuzu-rgss3a-fixture.7z3a");
        File::create(&path).unwrap().write_all(&bytes).unwrap();
        let mut ar = Archive::open(&path).unwrap();
        assert_eq!(ar.version(), 3);
        assert_eq!(ar.len(), 2);
        let e = ar.find("Data/System.rvdata2").unwrap();
        assert_eq!(e.size, 7);
        let data = ar.read("Data/System.rvdata2").unwrap();
        assert_eq!(data, vec![0x04, 0x08, 0x5b, 0x29, 0x30, 0x6f, 0xAA]);
        let png = ar.read("Graphics/Title.png").unwrap();
        assert_eq!(&png, b"\x89PNG\r\n\x1a\n");
        assert!(ar.read("missing").is_err());
    }

    #[test]
    fn rejects_traversal_name() {
        let raw = b"../evil.rvdata2".to_vec();
        assert!(matches!(safe_name(&raw), Err(Error::UnsafeName(_))));
        let raw = b"/abs.rvdata2".to_vec();
        assert!(matches!(safe_name(&raw), Err(Error::UnsafeName(_))));
        let raw = b"Data\\System.rvdata2".to_vec();
        assert_eq!(safe_name(&raw).unwrap(), "Data/System.rvdata2");
    }

    #[test]
    fn decrypt_roundtrip_tail() {
        let data: Vec<u8> = (0..11).map(|i| i as u8).collect();
        let enc = encrypt(&data, 0x1234_5678);
        let mut dec = enc.clone();
        decrypt_in_place(&mut dec, 0x1234_5678);
        assert_eq!(dec, data);
    }
}
