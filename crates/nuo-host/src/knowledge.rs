//! Local per-collection index with an atomic ACL catalog and immutable revisions.
//! Run on a blocking worker using a private root outside guest control.
use crate::{fsutil, secure_file};
use nuo_protocol::knowledge::{
    Principal,
    retrieval::{
        DocumentInfo, DocumentInput, Hit, Query, TermFilter, Timestamp, validate_readers,
        validate_scope,
    },
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const MAX_CATALOG_BYTES: usize = 1024 * 1024;
const MAX_DOCUMENTS: usize = 256;

#[derive(Debug, Clone)]
pub struct KnowledgeIndex {
    pub(crate) deadline: Option<std::time::Instant>,
    directory: PathBuf,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    info: DocumentInfo,
    filter: TermFilter,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    version: u8,
    scope: String,
    entries: Vec<Entry>,
    digest: [u8; 32],
}

impl Catalog {
    fn checksum(&self) -> Result<[u8; 32], String> {
        let bytes = serde_json::to_vec(&(self.version, &self.scope, &self.entries))
            .map_err(|e| e.to_string())?;
        Ok(Sha256::digest(bytes).into())
    }

    fn load(path: &Path, scope: &str) -> Result<Self, String> {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    version: 1,
                    scope: scope.into(),
                    entries: vec![],
                    digest: [0; 32],
                });
            }
            Ok(m) if m.is_file() => {}
            _ => return Err("invalid document catalog file".into()),
        }
        let raw = secure_file::read_private(path).map_err(|e| e.to_string())?;
        let catalog: Self = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        if catalog.version != 1
            || catalog.scope != scope
            || catalog.entries.len() > MAX_DOCUMENTS
            || catalog.digest != catalog.checksum()?
        {
            return Err("invalid or damaged document catalog".into());
        }
        let mut seen = BTreeSet::new();
        for entry in &catalog.entries {
            entry.info.validate()?;
            if !seen.insert(&entry.info.id) {
                return Err("duplicate document in catalog".into());
            }
        }
        Ok(catalog)
    }

    fn encode(&mut self) -> Result<Vec<u8>, String> {
        self.entries.sort_by(|a, b| a.info.id.cmp(&b.info.id));
        self.digest = self.checksum()?;
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_CATALOG_BYTES {
            return Err("document catalog byte limit exceeded".into());
        }
        Ok(bytes)
    }

    fn remove(&mut self, id: &str) -> Option<Entry> {
        let pos = self.entries.iter().position(|e| e.info.id == id)?;
        Some(self.entries.remove(pos))
    }
}

/// Reads and mutations use the same collection lock. No in-memory cache can
/// outlive a grant. On disk only the current catalog can nominate a revision.
struct Collection {
    _lock: fsutil::FileLock,
    dir: PathBuf,
    catalog: Catalog,
}

impl Collection {
    fn open(
        dir: PathBuf,
        scope: &str,
        deadline: Option<std::time::Instant>,
    ) -> Result<Self, String> {
        let path = dir.join("catalog.json");
        secure_file::create_private_parent(&path).map_err(|e| e.to_string())?;
        if fs::symlink_metadata(dir.join("catalog.json.lock")).is_ok_and(|m| !m.is_file()) {
            return Err("invalid collection lock".into());
        }
        let lock = fsutil::FileLock::acquire_until(&path, deadline).map_err(|e| e.to_string())?;
        let catalog = Catalog::load(&path, scope)?;
        Ok(Self {
            _lock: lock,
            dir,
            catalog,
        })
    }

    fn file(&self, revision: &str) -> PathBuf {
        self.dir.join(format!("{revision}.txt"))
    }

    fn commit(&mut self, body: Option<(&str, &str)>) -> Result<(), String> {
        let bytes = self.catalog.encode()?;
        fsutil::sync_parent(&self.dir).map_err(|e| e.to_string())?;
        if let Some((revision, text)) = body {
            let path = self.file(revision);
            fsutil::atomic_write_bytes(&path, text.as_bytes()).map_err(|e| e.to_string())?;
            fsutil::sync_parent(&path).map_err(|e| e.to_string())?;
        }
        let manifest = self.dir.join("catalog.json");
        fsutil::atomic_write_bytes(&manifest, &bytes).map_err(|e| e.to_string())?;
        fsutil::sync_parent(&manifest).map_err(|e| e.to_string())
    }

    // Only delete unreferenced files after publishing the new catalog.
    // A crash can leave unreachable data, collected by the next purge.
    fn unlink(&self, revision: &str) -> Result<(), String> {
        let path = self.file(revision);
        match fs::remove_file(&path) {
            Ok(()) => fsutil::sync_parent(&path).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn owner(actor: &Principal) -> Result<(), String> {
    if actor != &Principal::Owner {
        return Err("document management requires the owner".into());
    }
    Ok(())
}

impl KnowledgeIndex {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
            deadline: None,
        }
    }

    fn directory_for(&self, scope: &str) -> Result<PathBuf, String> {
        validate_scope(scope)?;
        let dir = self
            .directory
            .join(format!("{:x}", Sha256::digest(scope.as_bytes())));
        for path in [&self.directory, &dir] {
            match fs::symlink_metadata(path) {
                Ok(m) if m.is_dir() => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Err("invalid collection directory".into()),
            }
        }
        Ok(dir)
    }

    // Untrusted retrieval requests must not create empty collections on disk.
    fn existing(&self, scope: &str) -> Result<Option<Collection>, String> {
        let dir = self.directory_for(scope)?;
        if !dir.try_exists().map_err(|e| e.to_string())? {
            return Ok(None);
        }
        Collection::open(dir, scope, self.deadline).map(Some)
    }

    pub fn put(
        &self,
        scope: &str,
        actor: &Principal,
        doc: DocumentInput,
    ) -> Result<DocumentInfo, String> {
        owner(actor)?;
        let mut collection = Collection::open(self.directory_for(scope)?, scope, None)?;
        let info = doc.metadata(scope, Timestamp::now())?;
        let previous = collection.catalog.remove(&info.id);
        if collection.catalog.entries.len() >= MAX_DOCUMENTS {
            return Err("document count limit reached".into());
        }
        let filter = TermFilter::build(&doc.text);
        collection.catalog.entries.push(Entry {
            info: info.clone(),
            filter,
        });
        collection.commit(Some((&info.revision, &doc.text)))?;
        if let Some(old) = previous
            && old.info.revision != info.revision
        {
            collection.unlink(&old.info.revision)?;
        }
        Ok(info)
    }

    /// Metadata includes reader identities, so enumeration is owner-only.
    pub fn list(&self, scope: &str, actor: &Principal) -> Result<Vec<DocumentInfo>, String> {
        owner(actor)?;
        let Some(collection) = self.existing(scope)? else {
            return Ok(vec![]);
        };
        let now = Timestamp::now();
        Ok(collection
            .catalog
            .entries
            .into_iter()
            .map(|e| e.info)
            .filter(|i| !i.expired(now))
            .collect())
    }

    pub fn set_readers(
        &self,
        scope: &str,
        actor: &Principal,
        id: &str,
        readers: Vec<Principal>,
    ) -> Result<DocumentInfo, String> {
        owner(actor)?;
        validate_readers(&readers)?;
        let mut collection = self.existing(scope)?.ok_or("unknown or expired document")?;
        let entry = collection
            .catalog
            .entries
            .iter_mut()
            .find(|e| e.info.id == id && !e.info.expired(Timestamp::now()))
            .ok_or("unknown or expired document")?;
        entry.info.readers = readers;
        let info = entry.info.clone();
        collection.commit(None)?;
        Ok(info)
    }

    pub fn delete(&self, scope: &str, actor: &Principal, id: &str) -> Result<(), String> {
        owner(actor)?;
        let Some(mut collection) = self.existing(scope)? else {
            return Ok(());
        };
        let Some(entry) = collection.catalog.remove(id) else {
            return Ok(());
        };
        collection.commit(None)?;
        collection.unlink(&entry.info.revision)
    }

    pub fn purge_expired(&self, scope: &str, actor: &Principal) -> Result<usize, String> {
        owner(actor)?;
        let Some(mut collection) = self.existing(scope)? else {
            return Ok(0);
        };
        let previous = collection.catalog.entries.len();
        let now = Timestamp::now();
        collection.catalog.entries.retain(|e| !e.info.expired(now));
        let count = previous - collection.catalog.entries.len();
        if count > 0 {
            collection.commit(None)?;
        }
        let live: BTreeSet<_> = collection
            .catalog
            .entries
            .iter()
            .map(|e| e.info.revision.as_str())
            .collect();
        for file in fs::read_dir(&collection.dir).map_err(|e| e.to_string())? {
            let name = file.map_err(|e| e.to_string())?.file_name();
            if let Some(id) = name.to_str().and_then(|s| s.strip_suffix(".txt"))
                && id.len() == 64
                && id
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
                && !live.contains(id)
            {
                collection.unlink(id)?;
            }
        }
        Ok(count)
    }

    /// Authenticate every identity externally. A document is visible if at
    /// least one effective identity has a live, exact grant.
    pub fn search(
        &self,
        scope: &str,
        actors: &[Principal],
        query: &str,
        k: usize,
        max_bytes: usize,
    ) -> Result<Vec<Hit>, String> {
        if actors.is_empty() || actors.len() > 32 {
            return Err("invalid retrieval principals".into());
        }
        for actor in actors {
            actor.validate()?;
        }
        let query = Query::new(query, k, max_bytes)?;
        let Some(collection) = self.existing(scope)? else {
            return Ok(vec![]);
        };
        let now = Timestamp::now();
        let timed_out = || {
            self.deadline
                .is_some_and(|d| std::time::Instant::now() >= d)
        };
        let mut documents = Vec::new();
        for entry in &collection.catalog.entries {
            if timed_out() {
                return Err("retrieval deadline reached".into());
            }
            if !entry.info.readable(actors, now) || !entry.filter.may_match(&query) {
                continue;
            }
            let path = collection.file(&entry.info.revision);
            if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                return Err("invalid or missing document revision".into());
            }
            let raw = secure_file::read_private(&path).map_err(|e| e.to_string())?;
            let text = String::from_utf8(raw).map_err(|e| e.to_string())?;
            entry.info.verify(scope, &text)?;
            documents.push((&entry.info, text));
        }
        let mut hits = query.rank(
            documents
                .iter()
                .take_while(|_| !timed_out())
                .map(|(i, t)| (*i, t.as_str())),
        );
        if timed_out() {
            return Err("retrieval deadline reached".into());
        }
        let end = Timestamp::now();
        hits.retain(|hit| {
            documents
                .iter()
                .any(|(i, _)| i.id == hit.id && i.readable(actors, end))
        });
        Ok(hits)
    }
}
