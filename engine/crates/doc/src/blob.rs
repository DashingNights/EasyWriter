//! A blob of the media store, named by the SHA-256 of its bytes.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A blob of the media store by the SHA-256 of its bytes: 64 lowercase hex digits.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BlobRef(pub String);

impl BlobRef {
    /// The blob these bytes are.
    pub fn of(bytes: &[u8]) -> BlobRef {
        BlobRef(
            Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        )
    }

    /// Whether the text is 64 lowercase hex digits.
    pub fn is_hash(text: &str) -> bool {
        text.len() == 64
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    }
}

/// For `#[serde(with)]`: a `BlobRef` checked as it is read, so a key from a log row names one object of the media bucket
/// and nothing else.
pub mod blob_hex {
    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serializer};

    use super::BlobRef;

    /// Writes the hash as its text.
    pub fn serialize<S: Serializer>(blob: &BlobRef, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&blob.0)
    }

    /// Reads a hash, refusing anything but 64 lowercase hex digits.
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<BlobRef, D::Error> {
        let hex = String::deserialize(d)?;
        if BlobRef::is_hash(&hex) {
            Ok(BlobRef(hex))
        } else {
            Err(D::Error::custom("a blob is 64 lowercase hex digits"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BlobRef;

    #[test]
    fn a_blob_is_the_sha256_of_its_bytes_in_lowercase_hex() {
        let blob = BlobRef::of(b"cut");
        assert_eq!(
            blob.0, "378bfce5cda2599a6cda399f1cacef861e4e575ec794744dcf0e55e9c4780633",
            "the SHA-256 of `cut` as hashlib writes it"
        );
        assert!(BlobRef::is_hash(&blob.0), "a blob's text is a hash");
        assert!(
            !BlobRef::is_hash(&blob.0.to_uppercase()),
            "upper case hex is not a hash"
        );
        assert!(!BlobRef::is_hash(&blob.0[..63]), "63 digits are not a hash");
    }
}
