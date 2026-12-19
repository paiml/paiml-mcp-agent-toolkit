//! Sovereign pure-Rust YAML facade (`crate::yaml`), backed by `serde-saphyr` 3.x.
//!
//! Replaces `serde_yaml_ng` (and its `unsafe-libyaml` C dependency, RUSTSEC-2024-0449)
//! behind a narrow, crate-owned API (#2516).

use serde::de::{Deserialize, DeserializeOwned};
use serde::Serialize;
use std::fmt;
use std::io::{Read, Write};

/// Dynamic YAML value representation (re-exported from `serde_json::Value`).
pub use serde_json::Value;

/// 1-based line and column of a YAML parse error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    line: usize,
    column: usize,
}

impl Location {
    /// 1-based line number.
    #[must_use]
    pub fn line(&self) -> usize {
        self.line
    }

    /// 1-based column number.
    #[must_use]
    pub fn column(&self) -> usize {
        self.column
    }
}

/// Error returned by YAML serialization or deserialization.
#[derive(Debug, Clone)]
pub struct Error {
    message: String,
    location: Option<Location>,
}

impl Error {
    fn new(msg: impl fmt::Display) -> Self {
        Self {
            message: msg.to_string(),
            location: None,
        }
    }

    fn from_de(err: serde_saphyr::Error) -> Self {
        let location = err.location().map(|loc| Location {
            line: loc.line() as usize,
            column: loc.column() as usize,
        });
        Self {
            message: err.to_string(),
            location,
        }
    }

    /// Return the 1-based line/column where the error occurred, if known.
    #[must_use]
    pub fn location(&self) -> Option<Location> {
        self.location
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// Deserialize an instance of type `T` from a YAML string.
pub fn from_str<'de, T: Deserialize<'de>>(input: &'de str) -> Result<T, Error> {
    serde_saphyr::from_str(input).map_err(Error::from_de)
}

/// Deserialize an instance of type `T` from a YAML byte slice.
pub fn from_slice<'de, T: Deserialize<'de>>(bytes: &'de [u8]) -> Result<T, Error> {
    serde_saphyr::from_slice(bytes).map_err(Error::from_de)
}

/// Deserialize an instance of type `T` from an I/O reader containing YAML.
pub fn from_reader<R: Read, T: DeserializeOwned>(reader: R) -> Result<T, Error> {
    serde_saphyr::from_reader(reader).map_err(Error::from_de)
}

/// Serialize the given data structure as a YAML string.
pub fn to_string<T: Serialize + ?Sized>(value: &T) -> Result<String, Error> {
    serde_saphyr::to_string(&value).map_err(Error::new)
}

/// Serialize the given data structure as YAML into an I/O writer.
pub fn to_writer<W: Write, T: Serialize + ?Sized>(mut writer: W, value: &T) -> Result<(), Error> {
    let rendered = to_string(value)?;
    writer.write_all(rendered.as_bytes()).map_err(Error::new)
}

/// Interpret a dynamic `Value` as an instance of type `T`.
pub fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, Error> {
    serde_json::from_value(value).map_err(Error::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Sample {
        name: String,
        enabled: bool,
        count: u32,
        items: Vec<String>,
    }

    #[test]
    fn roundtrips_struct_and_value() {
        let orig = Sample {
            name: "pmat".to_string(),
            enabled: true,
            count: 42,
            items: vec!["a".to_string(), "b".to_string()],
        };
        let rendered = to_string(&orig).expect("serialize");
        let parsed: Sample = from_str(&rendered).expect("deserialize");
        assert_eq!(parsed, orig);

        let val: Value = from_str(&rendered).expect("parse value");
        let from_val: Sample = from_value(val).expect("from_value");
        assert_eq!(from_val, orig);
    }

    #[test]
    fn parses_real_repo_contracts_binding_yaml() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("contracts/binding.yaml");
        let text = std::fs::read_to_string(&path).expect("read binding.yaml");
        let val: Value = from_str(&text).expect("binding.yaml parses via serde-saphyr");
        assert!(val.is_object(), "binding.yaml root must be a mapping");
    }

    #[test]
    fn supports_reader_writer_and_slice() {
        let orig = Sample {
            name: "slice".to_string(),
            enabled: false,
            count: 7,
            items: vec!["x".to_string()],
        };
        let mut buf = Vec::new();
        to_writer(&mut buf, &orig).expect("to_writer");
        let from_s: Sample = from_slice(&buf).expect("from_slice");
        let from_r: Sample = from_reader(&buf[..]).expect("from_reader");
        assert_eq!(from_s, orig);
        assert_eq!(from_r, orig);
    }
}
