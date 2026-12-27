//! Bounded references to immutable bytes. A reference carries no authority.
//! The host supplies an authenticated principal on each operation and reads
//! the current access policy from its own store.

use super::Principal;
use base64::{Engine, engine::general_purpose::STANDARD};
pub use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

pub const MAX_ARTIFACT_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_PAGE_BYTES: u32 = 64 * 1024;
pub const MAX_UPLOAD_BYTES: u32 = 1024 * 1024;
pub const MAX_TTL_SECS: u32 = 30 * 24 * 60 * 60;
pub const MAX_READERS: usize = 64;

/// Requiring the canonical UUID spelling prevents aliases in storage keys.
pub fn validate_id(id: &str) -> Result<Uuid, String> {
    Uuid::parse_str(id)
        .ok()
        .filter(|u| {
            u.get_version_num() == 4
                && u.get_variant() == uuid::Variant::RFC4122
                && u.to_string() == id
        })
        .ok_or_else(|| "invalid artifact ID".into())
}

fn valid_media_type(media_type: &str) -> bool {
    fn name(part: &str) -> bool {
        (1..=127).contains(&part.len())
            && part.as_bytes()[0].is_ascii_alphanumeric()
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"!#$&^_-.+".contains(&c))
    }
    media_type
        .split_once('/')
        .is_some_and(|(kind, subtype)| name(kind) && name(subtype))
}

/// Validate before consuming any user-supplied stream.
pub fn validate_upload(owner: &Principal, media_type: &str, ttl_secs: u32) -> Result<(), String> {
    owner.validate()?;
    if !valid_media_type(media_type) || !(1..=MAX_TTL_SECS).contains(&ttl_secs) {
        return Err("invalid artifact media type or lifetime".into());
    }
    Ok(())
}

fn decode_bounded(encoded: &str, limit: u32) -> Result<Vec<u8>, String> {
    if encoded.len() > (limit as usize).div_ceil(3) * 4 {
        return Err("artifact chunk too large".into());
    }
    let data = STANDARD
        .decode(encoded)
        .map_err(|_| "invalid artifact encoding")?;
    if data.len() > limit as usize {
        return Err("artifact chunk too large".into());
    }
    Ok(data)
}

/// Start with no ID at offset zero. Repeat all metadata and the server-assigned
/// ID for each continuation. Offsets and totals are measured in decoded bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Upload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub offset: u64,
    pub total: u64,
    pub media_type: String,
    pub ttl_secs: u32,
    pub data_base64: String,
}

impl Upload {
    pub fn decode(&self, actor: &Principal) -> Result<Vec<u8>, String> {
        validate_upload(actor, &self.media_type, self.ttl_secs)?;
        if let Some(id) = &self.id {
            validate_id(id)?;
        }
        if self.id.is_some() != (self.offset != 0)
            || self.total > MAX_ARTIFACT_BYTES
            || self.offset > self.total
        {
            return Err("invalid upload range".into());
        }
        let bytes = decode_bounded(&self.data_base64, MAX_UPLOAD_BYTES)?;
        if (bytes.is_empty() && self.total != 0) || bytes.len() as u64 > self.total - self.offset {
            return Err("invalid upload chunk length".into());
        }
        Ok(bytes)
    }
}

/// The final response carries the published reference. Before publication
/// only the original uploader can resume or cancel the pending transfer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Uploaded {
    pub id: String,
    pub next_offset: u64,
    pub artifact: Option<ArtifactRef>,
}

/// Opaque reference suitable for JSON transport. The SHA-256 digest is
/// lowercase hex over the complete unencoded byte sequence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactRef {
    pub id: String,
    pub media_type: String,
    pub bytes: u64,
    pub sha256: String,
    pub expires_at: Timestamp,
}

impl ArtifactRef {
    pub fn validate(&self) -> Result<(), String> {
        validate_id(&self.id)?;
        if !valid_media_type(&self.media_type)
            || self.bytes > MAX_ARTIFACT_BYTES
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid artifact reference".into());
        }
        Ok(())
    }

    /// Offsets and page limits count decoded bytes. An empty terminal page
    /// is valid only at EOF, including the case of a zero-byte object.
    pub fn page_end(&self, offset: u64, limit: u32) -> Result<u64, String> {
        self.validate()?;
        if offset > self.bytes || !(1..=MAX_PAGE_BYTES).contains(&limit) {
            return Err("invalid artifact page range".into());
        }
        Ok((offset + u64::from(limit)).min(self.bytes))
    }
}

/// Page responses repeat the reference so clients can reject a mix of
/// objects and independently verify the digest after the last page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactPage {
    pub artifact: ArtifactRef,
    pub offset: u64,
    pub data_base64: String,
    pub next_offset: Option<u64>,
}

impl ArtifactPage {
    pub fn new(artifact: ArtifactRef, offset: u64, data: &[u8]) -> Result<Self, String> {
        let next_offset = continuation(&artifact, offset, data.len())?;
        Ok(Self {
            artifact,
            offset,
            data_base64: STANDARD.encode(data),
            next_offset,
        })
    }

    pub fn decode(&self) -> Result<Vec<u8>, String> {
        let bytes = decode_bounded(&self.data_base64, MAX_PAGE_BYTES)?;
        if self.next_offset != continuation(&self.artifact, self.offset, bytes.len())? {
            return Err("invalid artifact continuation".into());
        }
        Ok(bytes)
    }
}

fn continuation(
    reference: &ArtifactRef,
    offset: u64,
    length: usize,
) -> Result<Option<u64>, String> {
    reference.validate()?;
    if length > MAX_PAGE_BYTES as usize
        || offset > reference.bytes
        || (length == 0 && offset != reference.bytes)
        || length as u64 > reference.bytes - offset
    {
        return Err("invalid artifact page length".into());
    }
    let end = offset + length as u64;
    Ok((end < reference.bytes).then_some(end))
}

/// Host-private policy. Persist it atomically with the reference. No reader
/// can delegate its grant or extend the original lifetime.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactPolicy {
    owner: Principal,
    readers: BTreeSet<Principal>,
    created_at: Timestamp,
    artifact: ArtifactRef,
}

impl ArtifactPolicy {
    pub fn new(
        owner: Principal,
        artifact: ArtifactRef,
        created_at: Timestamp,
    ) -> Result<Self, String> {
        let policy = Self {
            owner,
            readers: BTreeSet::new(),
            created_at,
            artifact,
        };
        policy.validate()?;
        Ok(policy)
    }

    pub fn validate(&self) -> Result<(), String> {
        self.artifact.validate()?;
        self.owner.validate()?;
        let lifetime = self.artifact.expires_at.as_nanosecond() - self.created_at.as_nanosecond();
        if !(1..=i128::from(MAX_TTL_SECS) * 1_000_000_000).contains(&lifetime)
            || self.readers.contains(&self.owner)
            || self.readers.len() > MAX_READERS
        {
            return Err("invalid artifact access policy".into());
        }
        self.readers.iter().try_for_each(Principal::validate)
    }

    pub fn artifact(&self) -> &ArtifactRef {
        &self.artifact
    }

    pub fn owned_by(&self, actor: &Principal) -> bool {
        actor == &self.owner
    }

    pub fn can_read(&self, actor: &Principal, now: Timestamp) -> bool {
        self.validate().is_ok()
            && self.created_at <= now
            && now < self.artifact.expires_at
            && (self.owned_by(actor) || self.readers.contains(actor))
    }

    pub fn grant(
        &mut self,
        actor: &Principal,
        reader: &Principal,
        now: Timestamp,
    ) -> Result<(), String> {
        if !self.owned_by(actor) || !self.can_read(actor, now) || self.owned_by(reader) {
            return Err("artifact grant denied".into());
        }
        reader.validate()?;
        if self.readers.len() >= MAX_READERS && !self.readers.contains(reader) {
            return Err("artifact reader limit reached".into());
        }
        self.readers.insert(reader.clone());
        Ok(())
    }

    pub fn revoke(&mut self, actor: &Principal, reader: &Principal) -> Result<(), String> {
        if !self.owned_by(actor) || self.owned_by(reader) {
            return Err("artifact revocation denied".into());
        }
        reader.validate()?;
        self.readers.remove(reader);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ArtifactRef {
        ArtifactRef {
            id: Uuid::new_v4().to_string(),
            media_type: "application/octet-stream".into(),
            bytes: 3,
            sha256: "af".repeat(32),
            expires_at: Timestamp::from_second(60).unwrap(),
        }
    }

    #[test]
    fn references_enforce_bounded_pages_and_exact_continuations() {
        let reference = sample();
        for id in [
            "../bad",
            "file:///etc/hosts",
            "00000000-0000-0000-0000-000000000000",
            &reference.sha256,
        ] {
            assert!(validate_id(id).is_err());
        }
        for (offset, limit) in [(u64::MAX, 1), (0, 0), (0, MAX_PAGE_BYTES + 1)] {
            assert!(reference.page_end(offset, limit).is_err());
        }
        let mut page = ArtifactPage::new(reference.clone(), 1, b"a").unwrap();
        assert_eq!(page.next_offset, Some(2));
        assert_eq!(page.decode().unwrap(), b"a");
        page.next_offset = None;
        assert!(page.decode().is_err());
        page.data_base64 = "!?".into();
        assert!(page.decode().is_err());
        assert!(ArtifactPage::new(reference.clone(), 0, b"").is_err());
        assert!(ArtifactPage::new(reference.clone(), 1, b"abc").is_err());
        assert!(ArtifactPage::new(reference.clone(), u64::MAX, b"a").is_err());
        assert!(
            ArtifactPage::new(reference, 3, b"")
                .unwrap()
                .decode()
                .unwrap()
                .is_empty()
        );
        let mut large = sample();
        large.bytes = MAX_ARTIFACT_BYTES;
        assert!(
            ArtifactPage::new(large.clone(), 0, &vec![0; MAX_PAGE_BYTES as usize + 1]).is_err()
        );
        large.bytes += 1;
        assert!(large.validate().is_err());
    }

    #[test]
    fn policies_scope_readers_and_expire_at_the_deadline() {
        let owner = Principal::Owner;
        let approved = Principal::Session("a".into());
        let role = Principal::Role("a".into());
        let now = Timestamp::UNIX_EPOCH;
        let reference = sample();
        let end = reference.expires_at;
        for mime in ["", "text", "../name", "text/plain\n", "a/b/c"] {
            assert!(validate_upload(&owner, mime, 10).is_err());
        }
        for ttl in [0, MAX_TTL_SECS + 1] {
            assert!(validate_upload(&owner, &reference.media_type, ttl).is_err());
        }
        let mut policy = ArtifactPolicy::new(owner.clone(), reference, now).unwrap();
        assert!(policy.can_read(&owner, now));
        assert!(!policy.can_read(&approved, now));
        assert!(
            policy
                .grant(&owner, &Principal::Role("*".into()), now)
                .is_err()
        );
        policy.grant(&owner, &approved, now).unwrap();
        assert!(policy.can_read(&approved, now));
        assert!(!policy.can_read(&role, now));
        assert!(!policy.can_read(&approved, Timestamp::MIN));
        assert!(!policy.can_read(&approved, end));
        assert!(!policy.can_read(&owner, end));
        assert!(policy.grant(&owner, &role, end).is_err());
        assert!(policy.grant(&approved, &role, now).is_err());
        policy.revoke(&owner, &approved).unwrap();
        assert!(!policy.can_read(&approved, now));
    }
}
