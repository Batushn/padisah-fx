//! The container around a Serum 2 preset.

use super::cbor::{self, Value};
use std::io::Read;

pub const MAGIC: &[u8] = b"XferJson\0";

/// No real preset comes near this; it keeps a broken one from filling the
/// memory.
const MOST: u64 = 1 << 30;

pub struct File {
    pub header: serde_json::Value,
    pub body: Value,
}

pub fn open(bytes: &[u8]) -> Result<File, String> {
    let rest = bytes.strip_prefix(MAGIC).ok_or("not a Serum 2 preset")?;
    let short = || "the preset is cut short".to_string();
    let n = u64::from_le_bytes(rest.get(..8).ok_or_else(short)?.try_into().unwrap()) as usize;
    let end = n.checked_add(8).ok_or_else(short)?;
    let json = rest.get(8..end).ok_or_else(short)?;
    let header = serde_json::from_slice(json).map_err(|e| format!("the preset's header can't be read: {e}"))?;
    let packed = rest.get(end + 8..).ok_or_else(short)?;
    let mut body = Vec::new();
    ruzstd::decoding::StreamingDecoder::new(packed)
        .map_err(|e| format!("the preset can't be unpacked: {e}"))?
        .take(MOST)
        .read_to_end(&mut body)
        .map_err(|e| format!("the preset can't be unpacked: {e}"))?;
    Ok(File { header, body: cbor::read(&body)? })
}
