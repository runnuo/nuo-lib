//! Portable data services. Hosts authenticate administrators before calling
//! execute_owner. Round retrieval has a separate interface with no owner mode.
use crate::{artifact::ArtifactStore, knowledge::KnowledgeIndex};
use nuo_protocol::knowledge::{
    ArtifactRequest as A, DocumentRequest as D, Principal, Request, RetrievalPassage,
    artifact::{ArtifactRef, validate_id},
    retrieval::MAX_RESULT_BYTES,
};
use serde::Serialize;
use std::{path::PathBuf, time::Instant};
mod client;
pub use client::{USAGE, command};

pub struct DataStore {
    index: KnowledgeIndex,
    artifacts: ArtifactStore,
}

/// Construct only from the active binding, never from the model's arguments.
pub struct Reader([Principal; 2]);

impl Reader {
    pub fn new(role: &str, session: &str) -> Self {
        Self([
            Principal::Role(role.to_owned()),
            Principal::Session(session.to_owned()),
        ])
    }
}

pub enum Source {
    Knowledge(String),
    Artifacts,
}

impl Source {
    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "artifacts" => Some(Self::Artifacts),
            _ => id
                .strip_prefix("knowledge:")
                .map(|scope| Self::Knowledge(scope.into())),
        }
    }

    pub async fn search(
        self,
        root: PathBuf,
        reader: Reader,
        query: &str,
        k: usize,
        deadline: tokio::time::Instant,
    ) -> Option<Vec<RetrievalPassage>> {
        let query = query.to_owned();
        let task = tokio::task::spawn_blocking(move || {
            DataStore::new(root).evidence(&reader, &self, &query, k, deadline.into_std())
        });
        tokio::time::timeout_at(deadline, task)
            .await
            .ok()?
            .ok()?
            .ok()
    }

    pub fn permission(&self) -> &'static str {
        match self {
            Self::Knowledge(_) => "search_knowledge",
            Self::Artifacts => "analyze_artifact",
        }
    }
}

fn encode(value: impl Serialize) -> Result<String, String> {
    serde_json::to_string(&value).map_err(|e| e.to_string())
}

impl DataStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            index: KnowledgeIndex::new(root.join("knowledge")),
            artifacts: ArtifactStore::new(root.join("artifacts")),
        }
    }

    /// Synchronous. Run on a blocking worker in an async host.
    pub fn execute_owner(&self, request: Request) -> Result<String, String> {
        let owner = &Principal::Owner;
        match request {
            Request::Documents(action) => match action {
                D::Put { scope, document } => encode(self.index.put(&scope, owner, document)?),
                D::List { scope } => encode(self.index.list(&scope, owner)?),
                D::Search {
                    scope,
                    query,
                    limit,
                } => encode(self.index.search(
                    &scope,
                    std::slice::from_ref(owner),
                    &query,
                    limit,
                    MAX_RESULT_BYTES,
                )?),
                D::SetReaders { scope, id, readers } => {
                    encode(self.index.set_readers(&scope, owner, &id, readers)?)
                }
                D::Delete { scope, id } => {
                    self.index.delete(&scope, owner, &id)?;
                    encode(())
                }
                D::PurgeExpired { scope } => encode(self.index.purge_expired(&scope, owner)?),
            },
            Request::Artifact(action) => match action {
                A::CancelUpload { id } => {
                    self.artifacts.cancel_upload(owner, &id)?;
                    encode(())
                }
                A::Upload { chunk } => encode(self.artifacts.upload(owner, chunk)?),
                A::List {} => encode(self.artifacts.list(owner)?),
                A::Inspect { id } => encode(self.artifacts.inspect(owner, &id)?),
                A::Read { id, offset, limit } => {
                    encode(self.artifacts.read(owner, &id, offset, limit)?)
                }
                A::Grant { id, reader } => {
                    self.artifacts.grant(owner, &id, &reader)?;
                    encode(())
                }
                A::Revoke { id, reader } => {
                    self.artifacts.revoke(owner, &id, &reader)?;
                    encode(())
                }
                A::Delete { id } => {
                    self.artifacts.delete(owner, &id)?;
                    encode(())
                }
                A::PurgeExpired {} => encode(self.artifacts.purge_expired()?),
                A::Analyze { id } => encode(Self::analyze(&self.artifacts, owner, &id)?),
            },
            Request::Memory(_) => {
                Err("memory management requires a host with persistent role memory".into())
            }
            Request::Media(_) => Err("media jobs require the server media service".into()),
        }
    }

    /// No binary data enters the prompt. A literal artifact handle selects
    /// one object. Its ACL is checked independently of the handle.
    pub fn evidence(
        &self,
        reader: &Reader,
        source: &Source,
        query: &str,
        k: usize,
        deadline: Instant,
    ) -> Result<Vec<RetrievalPassage>, String> {
        for principal in &reader.0 {
            principal.validate()?;
        }
        if Instant::now() >= deadline {
            return Err("retrieval deadline reached".into());
        }
        match source {
            Source::Knowledge(scope) => {
                let mut index = self.index.clone();
                index.deadline = Some(deadline);
                Ok(index
                    .search(scope, &reader.0, query, k, MAX_RESULT_BYTES)?
                    .into_iter()
                    .map(|hit| RetrievalPassage {
                        citation: hit.citation(),
                        text: hit.text,
                    })
                    .collect())
            }
            Source::Artifacts => {
                let Some(id) = query
                    .split_whitespace()
                    .filter_map(|w| w.strip_prefix("artifact:"))
                    .find(|s| validate_id(s).is_ok())
                else {
                    return Ok(vec![]);
                };
                let mut artifacts = self.artifacts.clone();
                artifacts.deadline = Some(deadline);
                let Some(actor) = reader.0.iter().find(|p| artifacts.inspect(p, id).is_ok()) else {
                    return Ok(vec![]);
                };
                let summary = Self::analyze(&artifacts, actor, id)?;
                Ok(vec![RetrievalPassage {
                    citation: format!("artifact:{}@{}", id, summary.artifact.sha256),
                    text: encode(summary)?,
                }])
            }
        }
    }

    fn analyze(artifacts: &ArtifactStore, actor: &Principal, id: &str) -> Result<Summary, String> {
        let mut rows = Rows::default();
        let artifact = artifacts.visit(actor, id, |bytes| {
            if artifacts.deadline.is_some_and(|d| Instant::now() >= d) {
                return Err("analysis deadline reached".into());
            }
            rows.consume(bytes);
            Ok(())
        })?;
        if artifacts.deadline.is_some_and(|d| Instant::now() >= d) {
            return Err("analysis deadline reached".into());
        }
        if rows.width > 0 {
            rows.finish();
        }
        let text = artifact.media_type.starts_with("text/")
            || artifact.media_type == "application/x-ndjson";
        Ok(Summary {
            artifact,
            lines: text.then_some(rows.lines),
            max_line_bytes: text.then_some(rows.longest),
            integer_column: (text && rows.lines > 0 && !rows.invalid).then_some(rows.stats),
        })
    }
}

#[derive(Serialize)]
struct Summary {
    artifact: ArtifactRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    lines: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_line_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    integer_column: Option<Integers>,
}

#[derive(Default, Serialize)]
struct Integers {
    min: i64,
    max: i64,
    // Decimal string preserves exact sums across JSON clients.
    #[serde(serialize_with = "decimal")]
    sum: i128,
}

fn decimal<S: serde::Serializer>(n: &i128, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(n)
}

// Count LF-separated lines, including a final unterminated row. Report
// exact single-column aggregates only when every row parses as an i64.
#[derive(Default)]
struct Rows {
    width: u64,
    longest: u64,
    lines: u64,
    pending: Vec<u8>,
    invalid: bool,
    stats: Integers,
}

impl Rows {
    fn consume(&mut self, data: &[u8]) {
        for chunk in data.split_inclusive(|b| *b == b'\n') {
            let part = chunk.strip_suffix(b"\n").unwrap_or(chunk);
            self.width += part.len() as u64;
            self.invalid |= self.width > 64;
            if !self.invalid {
                self.pending.extend_from_slice(part);
            }
            if part.len() < chunk.len() {
                self.finish();
            }
        }
    }

    fn finish(&mut self) {
        self.longest = self.longest.max(self.width);
        self.width = 0;
        if !self.invalid {
            if let Some(value) = std::str::from_utf8(&self.pending)
                .ok()
                .and_then(|s| s.trim_end_matches('\r').parse::<i64>().ok())
            {
                let stats = &mut self.stats;
                if self.lines == 0 || value < stats.min {
                    stats.min = value;
                }
                if self.lines == 0 || value > stats.max {
                    stats.max = value;
                }
                stats.sum += i128::from(value);
            } else {
                self.invalid = true;
            }
        }
        self.pending.clear();
        self.lines += 1;
    }
}
