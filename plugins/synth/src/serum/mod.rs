//! Reading Serum 2's files. A preset is a short JSON header and a
//! zstd-compressed CBOR body; [`file`] opens it, [`import`] turns the body
//! into a [`Patch`](crate::patch::Patch).

pub mod cbor;
pub mod file;
pub mod import;

pub use import::{import, Imported};

/// Whether these bytes start like a Serum 2 file.
pub fn is_serum2(bytes: &[u8]) -> bool {
    bytes.starts_with(file::MAGIC)
}
