//! Immutable local artifacts. Use one dedicated host-controlled directory.
//! Uploads stream to private blocks. Atomically publishing the manifest makes
//! the object visible. Every page checks current grants and verifies all
//! intersecting blocks before returning bytes. Run on a blocking worker.
use crate::{fsutil, secure_file};
use base64::{Engine, engine::general_purpose::STANDARD};
use nuo_protocol::knowledge::{
    Principal,
    artifact::{
        ArtifactPage, ArtifactPolicy, ArtifactRef, MAX_ARTIFACT_BYTES, Timestamp, Upload, Uploaded,
        validate_id, validate_upload,
    },
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

// The pending manifest includes one unfinished block as base64, plus at
// most 512 digests. Even in the worst case this fits a 1 MiB private record.
const BLOCK: u64 = 512 * 1024;
const UPLOAD_LIFETIME: Duration = Duration::from_secs(3600);
const MANIFEST: &str = "manifest";
const UNAVAILABLE: &str = "artifact unavailable";
const DAMAGED: &str = "damaged artifact";
type Hash = [u8; 32];

#[derive(Serialize, Deserialize)]
#[serde(tag = "version", content = "record", deny_unknown_fields)]
enum Manifest {
    #[serde(rename = "upload.v1")]
    Pending(Pending),
    #[serde(rename = "artifact.v1")]
    Published(Stored),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    policy: ArtifactPolicy,
    blocks: Vec<Hash>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    owner: Principal,
    id: String,
    media_type: String,
    ttl_secs: u32,
    total: u64,
    next_offset: u64,
    expires_at: Timestamp,
    blocks: Vec<Hash>,
    tail_base64: String,
}

fn io_error(error: io::Error) -> String {
    format!("artifact storage error ({})", error.kind())
}

// Reject symlinks (including junctions) before traversing a private object.
fn check_path(path: &Path, directory: bool) -> Result<bool, String> {
    let meta = match path.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_error(e)),
    };
    if (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
        return Err(DAMAGED.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(DAMAGED.into());
        }
    }
    #[cfg(unix)]
    if !directory && std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(DAMAGED.into());
    }
    Ok(true)
}

impl Manifest {
    fn save(&self, dir: &Path) -> Result<(), String> {
        let path = dir.join(MANIFEST);
        let payload = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        let mut bytes = Sha256::digest(&payload).to_vec();
        bytes.extend(payload);
        // Persist all new block names before making the record depend on them.
        fsutil::sync_parent(&path).map_err(io_error)?;
        fsutil::atomic_write_bytes(&path, &bytes).map_err(io_error)?;
        fsutil::sync_parent(&path).map_err(io_error)
    }

    fn load(dir: &Path, id: &str) -> Result<Option<Self>, String> {
        let path = dir.join(MANIFEST);
        if !check_path(dir, true)? || !check_path(&path, false)? {
            return Ok(None);
        }
        let bytes = secure_file::read_private(&path).map_err(io_error)?;
        let (checksum, payload) = bytes.split_at_checked(32).ok_or(DAMAGED)?;
        if checksum != &Sha256::digest(payload)[..] {
            return Err(DAMAGED.into());
        }
        let record: Self = serde_json::from_slice(payload).map_err(|_| DAMAGED)?;
        match &record {
            Self::Published(stored) => {
                stored.policy.validate()?;
                let artifact = stored.policy.artifact();
                if artifact.id != id || artifact.bytes.div_ceil(BLOCK) != stored.blocks.len() as u64
                {
                    return Err(DAMAGED.into());
                }
            }
            Self::Pending(upload) => {
                validate_upload(&upload.owner, &upload.media_type, upload.ttl_secs)?;
                if upload.id != id
                    || upload.total > MAX_ARTIFACT_BYTES
                    || !(1..upload.total).contains(&upload.next_offset)
                    || upload.next_offset / BLOCK != upload.blocks.len() as u64
                {
                    return Err(DAMAGED.into());
                }
            }
        }
        Ok(Some(record))
    }
}

impl Pending {
    fn append(mut self, dir: &Path, data: Vec<u8>) -> Result<Uploaded, String> {
        let mut tail = STANDARD.decode(&self.tail_base64).map_err(|_| DAMAGED)?;
        if tail.len() as u64 != self.next_offset % BLOCK {
            return Err(DAMAGED.into());
        }
        self.next_offset += data.len() as u64;
        let mut result = Uploaded {
            id: self.id.clone(),
            next_offset: self.next_offset,
            artifact: None,
        };
        tail.extend(data);
        if self.next_offset == self.total {
            // Rebuild the full digest once at publication. This also checks
            // every previously acknowledged block before it becomes visible.
            let mut writer = Writer::resume(dir, self.blocks)?;
            for block in tail.chunks(BLOCK as usize) {
                writer.write(block)?;
            }
            if Timestamp::now() >= self.expires_at {
                return Err(UNAVAILABLE.into());
            }
            result.artifact =
                Some(writer.publish(&self.owner, self.id, self.media_type, self.ttl_secs)?);
        } else {
            let (chunks, remainder) = tail.as_chunks::<{ BLOCK as usize }>();
            for block in chunks {
                write_block(dir, &mut self.blocks, block)?;
            }
            self.tail_base64 = STANDARD.encode(remainder);
            Manifest::Pending(self).save(dir)?;
        }
        Ok(result)
    }
}

fn read_block(dir: &Path, blocks: &[Hash], number: u64, total: u64) -> Result<Vec<u8>, String> {
    let digest = blocks.get(number as usize).ok_or(DAMAGED)?;
    let path = dir.join(number.to_string());
    if !check_path(&path, false)? {
        return Err(DAMAGED.into());
    }
    let bytes = secure_file::read_private(&path).map_err(io_error)?;
    let expected = (total - number * BLOCK).min(BLOCK);
    if bytes.len() as u64 != expected || digest[..] != Sha256::digest(&bytes)[..] {
        return Err(DAMAGED.into());
    }
    Ok(bytes)
}

fn write_block(dir: &Path, blocks: &mut Vec<Hash>, data: &[u8]) -> Result<(), String> {
    let path = dir.join(blocks.len().to_string());
    // A failed attempt may have left an uncommitted block at this index.
    // Never change a block referenced by the last durable manifest.
    check_path(&path, false)?;
    fsutil::atomic_write_bytes(&path, data).map_err(io_error)?;
    blocks.push(Sha256::digest(data).into());
    Ok(())
}

struct Writer<'a> {
    dir: &'a Path,
    blocks: Vec<Hash>,
    bytes: u64,
    hash: Sha256,
}

impl<'a> Writer<'a> {
    fn resume(dir: &'a Path, blocks: Vec<Hash>) -> Result<Self, String> {
        let bytes = blocks.len() as u64 * BLOCK;
        let mut hash = Sha256::new();
        for number in 0..blocks.len() as u64 {
            hash.update(read_block(dir, &blocks, number, bytes)?);
        }
        Ok(Self {
            dir,
            blocks,
            bytes,
            hash,
        })
    }

    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        self.bytes += data.len() as u64;
        if self.bytes > MAX_ARTIFACT_BYTES {
            return Err("artifact byte limit exceeded".into());
        }
        write_block(self.dir, &mut self.blocks, data)?;
        self.hash.update(data);
        Ok(())
    }

    fn publish(
        self,
        owner: &Principal,
        id: String,
        media_type: String,
        ttl_secs: u32,
    ) -> Result<ArtifactRef, String> {
        let now = Timestamp::now();
        let artifact = ArtifactRef {
            id,
            media_type,
            bytes: self.bytes,
            sha256: format!("{:x}", self.hash.finalize()),
            expires_at: now
                .checked_add(Duration::from_secs(ttl_secs.into()))
                .map_err(|e| e.to_string())?,
        };
        let policy = ArtifactPolicy::new(owner.clone(), artifact.clone(), now)?;
        Manifest::Published(Stored {
            policy,
            blocks: self.blocks,
        })
        .save(self.dir)?;
        Ok(artifact)
    }
}

#[derive(Clone)]
pub struct ArtifactStore {
    pub(crate) deadline: Option<std::time::Instant>,
    root: PathBuf,
}

impl ArtifactStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            deadline: None,
        }
    }

    // A fixed set of companion locks bounds disk use for arbitrary lookup IDs.
    // All operations on a given ID, including ACL edits and GC, use the same lock.
    fn lock(&self, id: &str) -> Result<fsutil::FileLock, String> {
        let uuid = validate_id(id)?;
        check_path(&self.root, true)?;
        let shard = self.root.join(format!(".{:02x}", uuid.as_bytes()[0]));
        secure_file::create_private_parent(&shard).map_err(io_error)?;
        check_path(
            &self.root.join(format!(".{:02x}.lock", uuid.as_bytes()[0])),
            false,
        )?;
        fsutil::FileLock::acquire_until(&shard, self.deadline).map_err(io_error)
    }

    fn create<T>(
        &self,
        write: impl FnOnce(&Path, String) -> Result<T, String>,
    ) -> Result<T, String> {
        let id = Uuid::new_v4().to_string();
        let _lock = self.lock(&id)?;
        let dir = self.root.join(&id);
        fs::create_dir(&dir).map_err(io_error)?;
        let result = (|| {
            secure_file::create_private_parent(&dir.join(MANIFEST)).map_err(io_error)?;
            fsutil::sync_parent(&dir).map_err(io_error)?;
            write(&dir, id)
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(dir);
        }
        result
    }

    pub fn put(
        &self,
        owner: &Principal,
        media_type: &str,
        ttl_secs: u32,
        mut data: impl Read,
    ) -> Result<ArtifactRef, String> {
        validate_upload(owner, media_type, ttl_secs)?;
        self.create(|dir, id| {
            let mut writer = Writer::resume(dir, Vec::new())?;
            let mut buf = Vec::with_capacity(BLOCK as usize);
            loop {
                buf.clear();
                let limit = BLOCK.min(MAX_ARTIFACT_BYTES - writer.bytes + 1);
                data.by_ref()
                    .take(limit)
                    .read_to_end(&mut buf)
                    .map_err(io_error)?;
                if buf.is_empty() {
                    break;
                }
                writer.write(&buf)?;
                if buf.len() as u64 != BLOCK {
                    break;
                }
            }
            writer.publish(owner, id, media_type.into(), ttl_secs)
        })
    }

    /// Accept one contiguous chunk. The upload deadline is fixed at the first
    /// chunk, independent of the published artifact's lifetime.
    pub fn upload(&self, owner: &Principal, chunk: Upload) -> Result<Uploaded, String> {
        let data = chunk.decode(owner)?;
        let Some(id) = &chunk.id else {
            return self.create(|dir, id| {
                Pending {
                    id,
                    owner: owner.clone(),
                    media_type: chunk.media_type,
                    ttl_secs: chunk.ttl_secs,
                    total: chunk.total,
                    next_offset: 0,
                    expires_at: Timestamp::now()
                        .checked_add(UPLOAD_LIFETIME)
                        .map_err(|e| e.to_string())?,
                    blocks: Vec::new(),
                    tail_base64: String::new(),
                }
                .append(dir, data)
            });
        };
        let _lock = self.lock(id)?;
        let dir = self.root.join(id);
        let Some(Manifest::Pending(pending)) = Manifest::load(&dir, id)? else {
            return Err(UNAVAILABLE.into());
        };
        if &pending.owner != owner || Timestamp::now() >= pending.expires_at {
            return Err(UNAVAILABLE.into());
        }
        if pending.next_offset != chunk.offset
            || pending.total != chunk.total
            || pending.media_type != chunk.media_type
            || pending.ttl_secs != chunk.ttl_secs
        {
            return Err("upload metadata or offset mismatch".into());
        }
        pending.append(&dir, data)
    }

    fn visible(&self, actor: &Principal, id: &str) -> Result<Stored, String> {
        actor.validate()?;
        match Manifest::load(&self.root.join(id), id)? {
            Some(Manifest::Published(record))
                if record.policy.can_read(actor, Timestamp::now()) =>
            {
                Ok(record)
            }
            _ => Err(UNAVAILABLE.into()),
        }
    }

    pub fn inspect(&self, actor: &Principal, id: &str) -> Result<ArtifactRef, String> {
        let _lock = self.lock(id)?;
        Ok(self.visible(actor, id)?.policy.artifact().clone())
    }

    /// Stream verified blocks for local processing. The callback runs outside
    /// the lock, so revocation can take effect between blocks. Only publish
    /// derived results after this operation returns success.
    pub fn visit(
        &self,
        actor: &Principal,
        id: &str,
        mut consume: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<ArtifactRef, String> {
        let artifact = self.inspect(actor, id)?;
        let dir = self.root.join(id);
        let mut hash = Sha256::new();
        for number in 0..artifact.bytes.div_ceil(BLOCK) {
            let block = {
                let _lock = self.lock(id)?;
                let record = self.visible(actor, id)?;
                if record.policy.artifact() != &artifact {
                    return Err(DAMAGED.into());
                }
                let block = read_block(&dir, &record.blocks, number, artifact.bytes)?;
                if !record.policy.can_read(actor, Timestamp::now()) {
                    return Err(UNAVAILABLE.into());
                }
                block
            };
            hash.update(&block);
            consume(&block)?;
        }
        if format!("{:x}", hash.finalize()) != artifact.sha256
            || self.inspect(actor, id)? != artifact
        {
            return Err(DAMAGED.into());
        }
        Ok(artifact)
    }

    pub fn read(
        &self,
        actor: &Principal,
        id: &str,
        offset: u64,
        limit: u32,
    ) -> Result<ArtifactPage, String> {
        let _lock = self.lock(id)?;
        let record = self.visible(actor, id)?;
        let artifact = record.policy.artifact();
        let end = artifact.page_end(offset, limit)?;
        let mut data = Vec::with_capacity((end - offset) as usize);
        let mut current = offset;
        while current < end {
            let block = read_block(
                &self.root.join(id),
                &record.blocks,
                current / BLOCK,
                artifact.bytes,
            )?;
            let start = (current % BLOCK) as usize;
            let count = (block.len() - start).min((end - current) as usize);
            data.extend_from_slice(&block[start..start + count]);
            current += count as u64;
        }
        if !record.policy.can_read(actor, Timestamp::now()) {
            return Err(UNAVAILABLE.into());
        }
        ArtifactPage::new(artifact.clone(), offset, &data)
    }

    pub fn grant(&self, owner: &Principal, id: &str, reader: &Principal) -> Result<(), String> {
        let _lock = self.lock(id)?;
        let mut record = self.visible(owner, id)?;
        record.policy.grant(owner, reader, Timestamp::now())?;
        Manifest::Published(record).save(&self.root.join(id))
    }

    pub fn revoke(&self, owner: &Principal, id: &str, reader: &Principal) -> Result<(), String> {
        let _lock = self.lock(id)?;
        let mut record = self.visible(owner, id)?;
        record.policy.revoke(owner, reader)?;
        Manifest::Published(record).save(&self.root.join(id))
    }

    pub fn cancel_upload(&self, owner: &Principal, id: &str) -> Result<(), String> {
        owner.validate()?;
        let _lock = self.lock(id)?;
        let dir = self.root.join(id);
        match Manifest::load(&dir, id)? {
            Some(Manifest::Pending(p)) if &p.owner == owner => remove(&dir, true),
            _ => Err(UNAVAILABLE.into()),
        }
    }

    pub fn delete(&self, owner: &Principal, id: &str) -> Result<(), String> {
        owner.validate()?;
        let _lock = self.lock(id)?;
        let dir = self.root.join(id);
        let record = Manifest::load(&dir, id)?.ok_or(UNAVAILABLE)?;
        let owned = match record {
            Manifest::Pending(upload) => &upload.owner == owner,
            Manifest::Published(stored) => stored.policy.owned_by(owner),
        };
        if !owned {
            return Err(UNAVAILABLE.into());
        }
        remove(&dir, true)
    }

    fn scan(
        &self,
        mut visit: impl FnMut(&Path, Option<Manifest>) -> Result<(), String>,
    ) -> Result<(), String> {
        if !check_path(&self.root, true)? {
            return Ok(());
        }
        for entry in fs::read_dir(&self.root).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if validate_id(&id).is_err() {
                continue;
            }
            let _lock = self.lock(&id)?;
            let dir = entry.path();
            if check_path(&dir, true)? {
                visit(&dir, Manifest::load(&dir, &id)?)?;
            }
        }
        Ok(())
    }

    pub fn list(&self, actor: &Principal) -> Result<Vec<ArtifactRef>, String> {
        actor.validate()?;
        let mut entries = Vec::new();
        self.scan(|_, record| {
            if let Some(Manifest::Published(record)) = record
                && record.policy.can_read(actor, Timestamp::now())
            {
                entries.push(record.policy.artifact().clone());
            }
            Ok(())
        })?;
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(entries)
    }

    /// Host maintenance. Also reclaim interrupted uploads or deletions, which
    /// have no committed manifest and no remaining writer holding their lock.
    pub fn purge_expired(&self) -> Result<usize, String> {
        let mut count = 0;
        self.scan(|dir, record| {
            let expired = match &record {
                None => true,
                Some(Manifest::Pending(upload)) => Timestamp::now() >= upload.expires_at,
                Some(Manifest::Published(stored)) => {
                    Timestamp::now() >= stored.policy.artifact().expires_at
                }
            };
            if expired {
                remove(dir, record.is_some())?;
                count += 1;
            }
            Ok(())
        })?;
        Ok(count)
    }
}

fn remove(dir: &Path, published: bool) -> Result<(), String> {
    if published {
        let path = dir.join(MANIFEST);
        fs::remove_file(&path).map_err(io_error)?;
        fsutil::sync_parent(&path).map_err(io_error)?;
    }
    fs::remove_dir_all(dir).map_err(io_error)?;
    fsutil::sync_parent(dir).map_err(io_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_and_abandoned_uploads_are_reclaimed() {
        let root = tempfile::tempdir().unwrap();
        let owner = Principal::Owner;
        let store = ArtifactStore::new(root.path());
        let mut expired = store.put(&owner, "text/plain", 3600, &b"gone"[..]).unwrap();
        let keep = store.put(&owner, "text/plain", 3600, &b"keep"[..]).unwrap();
        let dir = root.path().join(&expired.id);
        let Manifest::Published(mut manifest) = Manifest::load(&dir, &expired.id).unwrap().unwrap()
        else {
            unreachable!()
        };
        expired.expires_at = Timestamp::from_second(1).unwrap();
        manifest.policy =
            ArtifactPolicy::new(owner.clone(), expired.clone(), Timestamp::UNIX_EPOCH).unwrap();
        Manifest::Published(manifest).save(&dir).unwrap();
        let upload = store
            .upload(
                &owner,
                Upload {
                    id: None,
                    offset: 0,
                    total: 2,
                    media_type: "text/plain".into(),
                    ttl_secs: 10,
                    data_base64: STANDARD.encode(b"a"),
                },
            )
            .unwrap();
        let pending = root.path().join(&upload.id);
        let Manifest::Pending(mut transfer) =
            Manifest::load(&pending, &upload.id).unwrap().unwrap()
        else {
            unreachable!()
        };
        transfer.expires_at = Timestamp::UNIX_EPOCH;
        Manifest::Pending(transfer).save(&pending).unwrap();
        let abandoned = root.path().join(Uuid::new_v4().to_string());
        fs::create_dir(&abandoned).unwrap();
        fs::write(abandoned.join("0"), b"partial").unwrap();
        assert!(store.read(&owner, &expired.id, 0, 1).is_err());
        assert!(store.inspect(&owner, &expired.id).is_err());
        assert_eq!(store.list(&owner).unwrap(), std::slice::from_ref(&keep));
        assert_eq!(store.purge_expired().unwrap(), 3);
        assert!(!pending.exists());
        assert_eq!(store.purge_expired().unwrap(), 0);
        assert!(!dir.exists());
        assert!(!abandoned.exists());
        assert_eq!(store.list(&owner).unwrap(), [keep]);
    }
}
