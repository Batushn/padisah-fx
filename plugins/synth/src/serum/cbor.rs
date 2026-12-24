//! A small CBOR reader (RFC 8949) for the parts Serum 2 writes. Long lists
//! of numbers (embedded audio) are kept packed.

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
    List(Vec<Value>),
    /// A list of nothing but floats.
    Floats(Vec<f32>),
    Map(Vec<(String, Value)>),
}

static NULL: Value = Value::Null;

impl Value {
    /// A map's entry, [`Value::Null`] if there is none.
    pub fn get(&self, key: &str) -> &Value {
        match self {
            Value::Map(m) => m.iter().find(|(k, _)| k == key).map_or(&NULL, |(_, v)| v),
            _ => &NULL,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// Any number; true is 1. `"On"` and `"Off"` count too, some versions
    /// write switches that way.
    pub fn num(&self) -> Option<f32> {
        match self {
            Value::Int(i) => Some(*i as f32),
            Value::Float(f) if f.is_finite() => Some(*f as f32),
            Value::Bool(b) => Some(*b as u8 as f32),
            Value::Text(t) if t.eq_ignore_ascii_case("on") => Some(1.0),
            Value::Text(t) if t.eq_ignore_ascii_case("off") => Some(0.0),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }

    pub fn map(&self) -> &[(String, Value)] {
        match self {
            Value::Map(m) => m,
            _ => &[],
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Value::List(l) => l.len(),
            Value::Floats(l) => l.len(),
            Value::Map(m) => m.len(),
            _ => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// A list's numbers.
    pub fn floats(&self) -> Vec<f32> {
        match self {
            Value::Floats(l) => l.clone(),
            Value::List(l) => l.iter().map(|v| v.num().unwrap_or(0.0)).collect(),
            _ => Vec::new(),
        }
    }

    pub fn list(&self) -> &[Value] {
        match self {
            Value::List(l) => l,
            _ => &[],
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

type Res<T> = Result<T, String>;

const DEPTH: usize = 64;

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Res<&[u8]> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.b.len()).ok_or("the preset ends too early")?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }

    fn byte(&mut self) -> Res<u8> {
        Ok(self.take(1)?[0])
    }

    fn uint(&mut self, info: u8) -> Res<u64> {
        Ok(match info {
            0..=23 => info as u64,
            24 => self.byte()? as u64,
            25 => u16::from_be_bytes(self.take(2)?.try_into().unwrap()) as u64,
            26 => u32::from_be_bytes(self.take(4)?.try_into().unwrap()) as u64,
            27 => u64::from_be_bytes(self.take(8)?.try_into().unwrap()),
            _ => return Err(format!("bad length code {info}")),
        })
    }

    /// The remaining bytes bound every count, so a broken length can't ask
    /// for more memory than the file could fill.
    fn count(&mut self, info: u8) -> Res<usize> {
        let n = self.uint(info)?;
        if n > (self.b.len() - self.at) as u64 {
            return Err("a list is longer than the preset".into());
        }
        Ok(n as usize)
    }

    fn at_break(&mut self) -> bool {
        if self.b.get(self.at) == Some(&0xff) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn string(&mut self, major: u8, info: u8) -> Res<Vec<u8>> {
        if info != 31 {
            let n = self.count(info)?;
            return Ok(self.take(n)?.to_vec());
        }
        let mut out = Vec::new();
        while !self.at_break() {
            let h = self.byte()?;
            if h >> 5 != major || h & 31 == 31 {
                return Err("a broken string".into());
            }
            let n = self.count(h & 31)?;
            out.extend_from_slice(self.take(n)?);
        }
        Ok(out)
    }

    fn list(&mut self, info: u8, depth: usize) -> Res<Value> {
        let n = if info == 31 { None } else { Some(self.count(info)?) };
        let mut floats: Vec<f32> = Vec::new();
        let mut rest: Vec<Value> = Vec::new();
        let mut packed = true;
        let mut i = 0;
        loop {
            match n {
                Some(n) if i == n => break,
                None if self.at_break() => break,
                _ => {}
            }
            let v = self.value(depth + 1)?;
            match v {
                Value::Float(f) if packed => {
                    if floats.is_empty() {
                        floats.reserve(n.unwrap_or(16));
                    }
                    floats.push(f as f32)
                }
                v => {
                    if packed {
                        packed = false;
                        rest = floats.drain(..).map(|f| Value::Float(f as f64)).collect();
                    }
                    rest.push(v);
                }
            }
            i += 1;
        }
        Ok(if packed && i > 0 { Value::Floats(floats) } else { Value::List(rest) })
    }

    fn value(&mut self, depth: usize) -> Res<Value> {
        if depth > DEPTH {
            return Err("nested too deep".into());
        }
        let h = self.byte()?;
        let (major, info) = (h >> 5, h & 31);
        Ok(match major {
            0 => Value::Int(self.uint(info)?.min(i64::MAX as u64) as i64),
            1 => Value::Int(-1 - self.uint(info)?.min(i64::MAX as u64 - 1) as i64),
            2 => Value::Bytes(self.string(2, info)?),
            3 => Value::Text(String::from_utf8_lossy(&self.string(3, info)?).into_owned()),
            4 => self.list(info, depth)?,
            5 => {
                let n = if info == 31 { None } else { Some(self.count(info)?) };
                let mut m = Vec::with_capacity(n.unwrap_or(8).min(256));
                loop {
                    match n {
                        Some(n) if m.len() == n => break,
                        None if self.at_break() => break,
                        _ => {}
                    }
                    let k = match self.value(depth + 1)? {
                        Value::Text(t) => t,
                        Value::Int(i) => i.to_string(),
                        _ => return Err("a map key that isn't text".into()),
                    };
                    m.push((k, self.value(depth + 1)?));
                }
                Value::Map(m)
            }
            6 => {
                self.uint(info)?;
                self.value(depth + 1)?
            }
            _ => match info {
                20 => Value::Bool(false),
                21 => Value::Bool(true),
                25 => Value::Float(half(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))),
                26 => Value::Float(f32::from_be_bytes(self.take(4)?.try_into().unwrap()) as f64),
                27 => Value::Float(f64::from_be_bytes(self.take(8)?.try_into().unwrap())),
                24 => {
                    self.byte()?;
                    Value::Null
                }
                31 => return Err("a stray end marker".into()),
                _ => Value::Null,
            },
        })
    }
}

fn half(h: u16) -> f64 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = (h >> 10 & 31) as i32;
    let man = (h & 1023) as f64;
    sign * match exp {
        0 => man * 2f64.powi(-24),
        31 if man == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        _ => (man + 1024.0) * 2f64.powi(exp - 25),
    }
}

/// Reads one value.
pub fn read(bytes: &[u8]) -> Result<Value, String> {
    Reader { b: bytes, at: 0 }.value(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_basics() {
        // {"a": [1, -2, 1.5], "b": [0.5, 1.0], "c": true, "d": null, "e": "On"}
        let b = [
            0xa5, 0x61, b'a', 0x83, 0x01, 0x21, 0xf9, 0x3e, 0x00, 0x61, b'b', 0x82, 0xfa, 0x3f, 0, 0, 0, 0xfb, 0x3f, 0xf0, 0, 0, 0, 0, 0, 0, 0x61, b'c', 0xf5, 0x61, b'd', 0xf6, 0x61, b'e', 0x62, b'O', b'n',
        ];
        let v = read(&b).unwrap();
        assert_eq!(v.get("a").floats(), [1.0, -2.0, 1.5]);
        assert_eq!(*v.get("b"), Value::Floats(vec![0.5, 1.0]));
        assert_eq!(v.get("c").num(), Some(1.0));
        assert!(v.get("d").is_null() && v.get("zzz").is_null());
        assert_eq!(v.get("e").num(), Some(1.0));
    }

    #[test]
    fn broken_input_is_an_error() {
        for b in [&[][..], &[0x9a, 0xff, 0xff, 0xff, 0xff], &[0x81; 200], &[0x7f, 0x01], &[0xff], &[0xbf, 0x61], &[0x5b, 255, 255, 255, 255, 255, 255, 255, 255]] {
            assert!(read(b).is_err());
        }
    }
}
