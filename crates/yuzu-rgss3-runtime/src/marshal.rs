//! Ruby 4.8 Marshal 子集解析（够 RGSS3 的 Scripts.rvdata2 / rvdata2 数据库使用）。
//! 支持类型：nil/true/false/fixnum/symbol/symlink/link/ivar/array/string。
//! 其余类型（hash/object/float/bignum/class 等）在 rvdata2 数据库里出现，
//! 这里把它们保守地跳过/占位；脚本表只需上述类型。

#[derive(Debug, Clone)]
pub enum Error {
    TooShort,
    BadHeader,
    UnknownType(u8, usize),
    BadIndex(usize),
    Limit(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::TooShort => write!(f, "Marshal 数据过短"),
            Error::BadHeader => write!(f, "非 Ruby 4.8 marshal"),
            Error::UnknownType(t, p) => write!(f, "未知 marshal 类型 0x{t:02x} @ {p}"),
            Error::BadIndex(i) => write!(f, "marshal 引用越界: {i}"),
            Error::Limit(s) => write!(f, "超出安全上限: {s}"),
        }
    }
}
impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

const MAX_ALLOC: usize = 64 * 1024 * 1024;
const MAX_DEPTH: usize = 128;

/// 解析后的 Ruby 值（仅子集）。
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Str(Vec<u8>),
    Sym(String),
    Array(Vec<Value>),
}

impl Value {
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Str(b) => Some(b),
            _ => None,
        }
    }
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
}

pub struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
    symbols: Vec<String>,
    objects: Vec<Value>,
    depth: usize,
}

impl<'a> Parser<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        if data.len() < 2 {
            return Err(Error::TooShort);
        }
        Ok(Parser {
            data,
            pos: 0,
            symbols: Vec::new(),
            objects: Vec::new(),
            depth: 0,
        })
    }

    /// 解析一个 marshal 段（自动校验 `04 08` 头）。
    pub fn parse(&mut self) -> Result<Value> {
        if self.pos + 2 > self.data.len() {
            return Err(Error::TooShort);
        }
        if self.data[self.pos] != 4 || self.data[self.pos + 1] != 8 {
            return Err(Error::BadHeader);
        }
        self.pos += 2;
        let v = self.any()?;
        Ok(v)
    }

    fn byte(&mut self) -> Result<u8> {
        if self.pos >= self.data.len() {
            return Err(Error::TooShort);
        }
        let b = self.data[self.pos];
        self.pos += 1;
        Ok(b)
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > MAX_ALLOC || self.pos + n > self.data.len() {
            return Err(Error::TooShort);
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn fixnum(&mut self) -> Result<i64> {
        let t = self.byte()? as i8;
        if t == 0 {
            return Ok(0);
        }
        if (-4..=4).contains(&t) {
            let n = t.unsigned_abs() as usize;
            let b = self.bytes(n)?;
            let mut a: i64 = 0;
            for i in (0..n).rev() {
                a = (a << 8) | b[i] as i64;
            }
            return Ok(if t > 0 {
                a
            } else if n == 4 {
                (a as i32) as i64
            } else {
                a | (-1i64 << (n * 8))
            });
        }
        Ok(if t > 0 { t as i64 - 5 } else { t as i64 + 5 })
    }

    fn chunk(&mut self) -> Result<Vec<u8>> {
        let n = self.fixnum()?;
        if n < 0 {
            return Err(Error::Limit("负长度块".into()));
        }
        Ok(self.bytes(n as usize)?.to_vec())
    }

    fn any(&mut self) -> Result<Value> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Error::Limit("嵌套过深".into()));
        }
        let t = self.byte()?;
        let r = match t {
            b'0' => Ok(Value::Nil),
            b'T' => Ok(Value::Bool(true)),
            b'F' => Ok(Value::Bool(false)),
            b'i' => Ok(Value::Int(self.fixnum()?)),
            b'"' => {
                let v = Value::Str(self.chunk()?);
                self.objects.push(v.clone());
                Ok(v)
            }
            b':' => {
                let s = String::from_utf8_lossy(&self.chunk()?).into_owned();
                self.symbols.push(s.clone());
                Ok(Value::Sym(s))
            }
            b';' => {
                let i = self.fixnum()?;
                self.symbols
                    .get(i as usize)
                    .cloned()
                    .map(Value::Sym)
                    .ok_or(Error::BadIndex(i as usize))
            }
            b'@' => {
                let i = self.fixnum()?;
                self.objects
                    .get(i as usize)
                    .cloned()
                    .ok_or(Error::BadIndex(i as usize))
            }
            b'[' => {
                let n = self.fixnum()?;
                if n < 0 || n as usize > MAX_ALLOC {
                    return Err(Error::Limit("数组过大".into()));
                }
                let mut arr = Vec::with_capacity(n as usize);
                self.objects.push(Value::Nil);
                let idx = self.objects.len() - 1;
                for _ in 0..n {
                    arr.push(self.any()?);
                }
                let v = Value::Array(arr);
                self.objects[idx] = v.clone();
                Ok(v)
            }
            b'I' => {
                let v = self.any()?;
                let n = self.fixnum()?;
                for _ in 0..n.max(0) {
                    self.any()?;
                    self.any()?;
                }
                Ok(v)
            }
            b'e' | b'u' | b'U' | b'C' | b'd' | b'S' | b'{' | b'}' | b'o' => self.skip_compound(t),
            other => Err(Error::UnknownType(other, self.pos - 1)),
        };
        self.depth -= 1;
        r
    }

    /// rvdata2 数据库里出现的复合类型：保守解析为 Nil 占位，不递归求值其语义。
    fn skip_compound(&mut self, tag: u8) -> Result<Value> {
        match tag {
            b'{' | b'}' => {
                let n = self.fixnum()?;
                for _ in 0..n.max(0) {
                    self.any()?;
                    self.any()?;
                }
                if tag == b'}' {
                    self.any()?;
                }
            }
            b'o' => {
                self.any()?;
                let n = self.fixnum()?;
                for _ in 0..n.max(0) {
                    self.any()?;
                    self.any()?;
                }
            }
            b'u' => {
                self.any()?;
                self.chunk()?;
            }
            b'U' | b'd' | b'S' | b'C' => {
                self.any()?;
                self.any()?;
            }
            _ => {}
        }
        Ok(Value::Nil)
    }
}

/// 便捷入口：解析整段 data。
pub fn load(data: &[u8]) -> Result<Value> {
    Parser::new(data)?.parse()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(n: i64) -> u8 {
        (n + 5) as u8
    }

    #[test]
    fn parses_scalar_and_array() {
        let data = [
            4,
            8,
            b'[',
            fix(3),
            b'i',
            fix(1),
            b'"',
            fix(2),
            b'a',
            b'b',
            b':',
            fix(1),
            b'x',
        ];
        let v = load(&data).unwrap();
        let a = v.as_array().unwrap();
        assert_eq!(a.len(), 3);
        assert_eq!(a[0].as_int(), Some(1));
        assert_eq!(a[1].as_bytes(), Some(&b"ab"[..]));
        assert_eq!(a[2], Value::Sym("x".into()));
    }

    #[test]
    fn rejects_bad_header_and_short() {
        assert!(matches!(load(&[1, 2, 3]), Err(Error::BadHeader)));
        assert!(matches!(load(&[4]), Err(Error::TooShort)));
    }
}
