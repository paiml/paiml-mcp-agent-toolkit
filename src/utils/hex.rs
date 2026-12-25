#![cfg_attr(coverage_nightly, coverage(off))]
//! Bytes and SHA-256 digests as lowercase hexadecimal text.

use sha2::{Digest, Sha256};

/// `bytes` as lowercase hexadecimal text, two characters per byte.
pub fn hex(bytes: impl AsRef<[u8]>) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes
        .as_ref()
        .iter()
        .flat_map(|b| [b >> 4, b & 15])
        .map(|digit| char::from(DIGITS[usize::from(digit)]))
        .collect()
}

/// The SHA-256 digest of `data` as lowercase hexadecimal text.
pub fn sha256_hex(data: impl AsRef<[u8]>) -> String {
    hex(Sha256::digest(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_byte_becomes_two_lowercase_digits() {
        assert_eq!(hex([]), "");
        assert_eq!(hex([0x00, 0x0f, 0xa0, 0xff]), "000fa0ff");
        for b in 0..=u8::MAX {
            assert_eq!(hex([b]), format!("{b:02x}"));
        }
    }

    #[test]
    fn digests_match_the_published_test_vectors() {
        assert_eq!(
            sha256_hex(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
