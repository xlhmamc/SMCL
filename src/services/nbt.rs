//! 最小 NBT 读取器：用于解析 `level.dat`（存档名称/游戏模式/最后游玩时间）。
//!
//! 只读实现，覆盖 NBT 的全部 12 种标签类型；自动识别 gzip 与未压缩数据。

use flate2::read::GzDecoder;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};

#[derive(Clone, Debug)]
pub enum Nbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    Str(String),
    List(Vec<Nbt>),
    Compound(BTreeMap<String, Nbt>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Nbt {
    pub fn get(&self, key: &str) -> Option<&Nbt> {
        match self {
            Nbt::Compound(map) => map.get(key),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Nbt::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Nbt::Byte(v) => Some(*v as i64),
            Nbt::Short(v) => Some(*v as i64),
            Nbt::Int(v) => Some(*v as i64),
            Nbt::Long(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Nbt::Float(v) => Some(*v as f64),
            Nbt::Double(v) => Some(*v),
            other => other.as_i64().map(|v| v as f64),
        }
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.data.len() {
            return Err("NBT 数据不完整".to_owned());
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_be_bytes([self.u8()?, self.u8()?]))
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_be_bytes([self.u8()?, self.u8()?]))
    }

    fn i32(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i64(&mut self) -> Result<i64, String> {
        let b = self.take(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn string(&mut self) -> Result<String, String> {
        let len = self.u16()? as usize;
        let bytes = self.take(len)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    fn payload(&mut self, tag: u8) -> Result<Nbt, String> {
        Ok(match tag {
            1 => Nbt::Byte(self.u8()? as i8),
            2 => Nbt::Short(self.i16()?),
            3 => Nbt::Int(self.i32()?),
            4 => Nbt::Long(self.i64()?),
            5 => Nbt::Float(f32::from_bits(self.i32()? as u32)),
            6 => Nbt::Double(f64::from_bits(self.i64()? as u64)),
            7 => {
                let len = self.i32()?.max(0) as usize;
                Nbt::ByteArray(self.take(len)?.to_vec())
            }
            8 => Nbt::Str(self.string()?),
            9 => {
                let kind = self.u8()?;
                let len = self.i32()?.max(0) as usize;
                // 防御异常长度，避免超大分配
                let len = len.min(1_000_000);
                let mut out = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    out.push(self.payload(kind)?);
                }
                Nbt::List(out)
            }
            10 => {
                let mut map = BTreeMap::new();
                loop {
                    let kind = self.u8()?;
                    if kind == 0 {
                        break;
                    }
                    if map.len() > 100_000 {
                        return Err("NBT 层数异常".to_owned());
                    }
                    let name = self.string()?;
                    let value = self.payload(kind)?;
                    map.insert(name, value);
                }
                Nbt::Compound(map)
            }
            11 => {
                let len = self.i32()?.max(0) as usize;
                let mut out = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    out.push(self.i32()?);
                }
                Nbt::IntArray(out)
            }
            12 => {
                let len = self.i32()?.max(0) as usize;
                let mut out = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    out.push(self.i64()?);
                }
                Nbt::LongArray(out)
            }
            other => return Err(format!("未知 NBT 标签类型 {other}")),
        })
    }
}

/// 解析 NBT：自动识别 gzip（0x1F 0x8B）与未压缩数据。
pub fn parse(data: &[u8]) -> Result<Nbt, String> {
    let owned;
    let bytes: &[u8] = if data.len() > 2 && data[0] == 0x1f && data[1] == 0x8b {
        let mut out = Vec::new();
        GzDecoder::new(Cursor::new(data))
            .read_to_end(&mut out)
            .map_err(|e| format!("gzip 解压失败: {e}"))?;
        owned = out;
        &owned
    } else {
        data
    };

    let mut r = Reader { data: bytes, pos: 0 };
    let kind = r.u8()?;
    if kind != 10 {
        return Err("根标签不是 Compound".to_owned());
    }
    let _name = r.string()?;
    r.payload(10)
}

/// 读取文件并解析 NBT。
pub fn parse_file(path: &std::path::Path) -> Result<Nbt, String> {
    let data = std::fs::read(path).map_err(|e| format!("读取失败 {path:?}: {e}"))?;
    parse(&data)
}
