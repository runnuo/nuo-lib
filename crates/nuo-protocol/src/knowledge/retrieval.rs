//! Portable document ownership, citations, and deterministic lexical retrieval.
//! Identities are supplied by the host. Query text never confers read access.
use super::Principal;
pub use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub const MAX_DOCUMENT_BYTES: usize = 128 * 1024;
pub const MAX_RESULT_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentInput {
    pub id: String,
    pub source: String,
    pub text: String,
    #[serde(default)]
    pub readers: Vec<Principal>,
    #[serde(default)]
    pub expires_at: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentInfo {
    pub id: String,
    pub source: String,
    pub owner: Principal,
    pub readers: Vec<Principal>,
    pub expires_at: Option<Timestamp>,
    pub revision: String,
    pub bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hit {
    pub id: String,
    pub source: String,
    pub revision: String,
    /// One-based position in the original UTF-8 document.
    pub chunk: usize,
    pub text: String,
    pub score: u32,
}

impl Hit {
    pub fn citation(&self) -> String {
        format!(
            "knowledge {}@{}#{} · {}",
            self.id, self.revision, self.chunk, self.source
        )
    }
}

pub fn validate_scope(scope: &str) -> Result<(), String> {
    if scope.len() > 96 || !crate::is_valid_agent_definition_id(scope) {
        return Err("invalid collection scope".into());
    }
    Ok(())
}

fn valid_label(s: &str, limit: usize) -> bool {
    !s.is_empty() && s.len() <= limit && s.trim() == s && !s.chars().any(char::is_control)
}

pub fn validate_readers(readers: &[Principal]) -> Result<(), String> {
    if readers.len() > 32 {
        return Err("too many document readers".into());
    }
    let mut distinct = BTreeSet::new();
    for p in readers {
        p.validate()?;
        if p == &Principal::Owner || !distinct.insert(p) {
            return Err("invalid or repeated document reader".into());
        }
    }
    Ok(())
}

fn revision(scope: &str, id: &str, source: &str, text: &str) -> String {
    let mut hash = Sha256::new();
    for field in ["nuo-document-v1", scope, id, source, text] {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field.as_bytes());
    }
    hex::encode(hash.finalize())
}

impl DocumentInput {
    pub fn metadata(&self, scope: &str, now: Timestamp) -> Result<DocumentInfo, String> {
        validate_scope(scope)?;
        if self.text.trim().is_empty()
            || self.text.len() > MAX_DOCUMENT_BYTES
            || self
                .text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
            || self.expires_at.is_some_and(|end| now >= end)
        {
            return Err("invalid or expired document".into());
        }
        let info = DocumentInfo {
            id: self.id.clone(),
            source: self.source.clone(),
            owner: Principal::Owner,
            readers: self.readers.clone(),
            expires_at: self.expires_at,
            revision: revision(scope, &self.id, &self.source, &self.text),
            bytes: self.text.len(),
        };
        info.validate()?;
        Ok(info)
    }
}

impl DocumentInfo {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_label(&self.id, 96)
            || !self
                .id
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
            || self.id == "."
            || self.id == ".."
            || !valid_label(&self.source, 256)
            || self.owner != Principal::Owner
            || !(1..=MAX_DOCUMENT_BYTES).contains(&self.bytes)
            || self.revision.len() != 64
            || !self
                .revision
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        {
            return Err("invalid document metadata".into());
        }
        validate_readers(&self.readers)
    }

    pub fn verify(&self, scope: &str, text: &str) -> Result<(), String> {
        if self.bytes != text.len()
            || self.revision != revision(scope, &self.id, &self.source, text)
        {
            return Err("document content does not match its approved revision".into());
        }
        Ok(())
    }

    pub fn expired(&self, now: Timestamp) -> bool {
        self.expires_at.is_some_and(|end| now >= end)
    }

    pub fn readable(&self, actors: &[Principal], now: Timestamp) -> bool {
        !self.expired(now)
            && actors
                .iter()
                .any(|p| p == &self.owner || self.readers.contains(p))
    }
}

const CHUNK_BYTES: usize = 1536;
const MAX_TERM_BYTES: usize = 128;

fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

// A term is either a complete case-insensitive word or a Han bigram. Also
// index individual Han characters so a one-character query remains usable.
fn terms(text: &str, query: bool, mut emit: impl FnMut(&str, usize, usize)) {
    let mut word = None;
    let mut previous = None;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let end = i + c.len_utf8();
        if han(c) {
            if let Some(start) = previous {
                emit(&text[start..end], start, end);
            }
            if !query || (previous.is_none() && !chars.peek().is_some_and(|p| han(p.1))) {
                emit(&text[i..end], i, end);
            }
            previous = Some(i);
        } else {
            previous = None;
            if c.is_alphanumeric() {
                let start = *word.get_or_insert(i);
                if !chars
                    .peek()
                    .is_some_and(|p| p.1.is_alphanumeric() && !han(p.1))
                {
                    if end - start <= MAX_TERM_BYTES {
                        emit(&text[start..end].to_lowercase(), start, end);
                    }
                    word = None;
                }
            }
        }
    }
}

/// A compact persistent term filter. Collisions only add candidates. Every
/// candidate is verified against the original text before it can be returned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermFilter([u64; 32]);

impl TermFilter {
    // FNV-1a is stable across toolchains. Used only to select a filter bit.
    fn slot(term: &str) -> (usize, u64) {
        let h = term.bytes().fold(2166136261u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(16777619)
        });
        (((h >> 6) & 31) as usize, 1 << (h & 63))
    }

    pub fn build(text: &str) -> Self {
        let mut bits = [0; 32];
        terms(text, false, |term, _, _| {
            let (i, mask) = Self::slot(term);
            bits[i] |= mask;
        });
        Self(bits)
    }

    pub fn may_match(&self, query: &Query) -> bool {
        query.words.iter().any(|term| {
            let (i, mask) = Self::slot(term);
            self.0[i] & mask != 0
        })
    }
}

pub struct Query {
    words: BTreeSet<String>,
    phrase: String,
    limit: usize,
    max_bytes: usize,
}

struct Candidate<'a> {
    info: &'a DocumentInfo,
    passage: &'a str,
    anchor: (usize, usize),
    chunk: usize,
    score: u32,
}

impl Query {
    pub fn new(text: &str, limit: usize, max_bytes: usize) -> Result<Self, String> {
        if text.trim().is_empty()
            || text.len() > 16 * 1024
            || !(1..=20).contains(&limit)
            || !(1..=MAX_RESULT_BYTES).contains(&max_bytes)
        {
            return Err("invalid retrieval query, hit count or byte budget".into());
        }
        let mut words = BTreeSet::new();
        terms(text, true, |term, _, _| {
            words.insert(term.to_owned());
        });
        let phrase = text.trim().to_lowercase();
        Ok(Self {
            words,
            phrase,
            limit,
            max_bytes,
        })
    }

    fn best<'a>(&self, info: &'a DocumentInfo, body: &'a str) -> Option<Candidate<'a>> {
        let mut best = None;
        let mut start = 0;
        let mut chunk = 0;
        loop {
            chunk += 1;
            let end = body.floor_char_boundary((start + CHUNK_BYTES).min(body.len()));
            let passage = &body[start..end];
            let mut anchor = None;
            let mut distinct = BTreeSet::new();
            let mut count = 0;
            terms(passage, false, |term, from, to| {
                // A word fragment at a window boundary must not match a query.
                if !term.chars().next().is_some_and(han)
                    && ((from == 0 && start != 0) || (to == passage.len() && end != body.len()))
                {
                    return;
                }
                if let Some(key) = self.words.get(term) {
                    distinct.insert(key);
                    anchor.get_or_insert((from, to));
                    count += 1;
                }
            });
            if let Some(anchor) = anchor {
                // Coverage always dominates repetition. A complete contiguous
                // query wins ties and repetition contributes at most four points.
                let exact = distinct.len() == self.words.len()
                    && passage.to_lowercase().contains(&self.phrase);
                let score = 10 * distinct.len() as u32 + 5 * u32::from(exact) + count.min(4);
                if best
                    .as_ref()
                    .is_none_or(|b: &Candidate<'_>| score > b.score)
                {
                    best = Some(Candidate {
                        info,
                        passage,
                        anchor,
                        chunk,
                        score,
                    });
                }
            }
            if end == body.len() {
                break;
            }
            // Overlap is wider than the longest word or Han bigram.
            start = body.floor_char_boundary(end - MAX_TERM_BYTES - 8);
        }
        best
    }

    /// Rank authorized, revision-verified documents. Return the best passage
    /// from each document, with deterministic ties independent of I/O order.
    /// Charge both citation and excerpt bytes to the requested budget.
    pub fn rank<'a>(
        &self,
        docs: impl IntoIterator<Item = (&'a DocumentInfo, &'a str)>,
    ) -> Vec<Hit> {
        let mut candidates: Vec<_> = docs
            .into_iter()
            .filter_map(|(info, body)| self.best(info, body))
            .collect();
        candidates.sort_by(|a, b| b.score.cmp(&a.score).then(a.info.id.cmp(&b.info.id)));
        let mut available = self.max_bytes;
        let mut hits = Vec::new();
        for c in candidates {
            let mut hit = Hit {
                id: c.info.id.clone(),
                source: c.info.source.clone(),
                revision: c.info.revision.clone(),
                chunk: c.chunk,
                score: c.score,
                text: String::new(),
            };
            let citation = hit.citation().len();
            let budget = available.saturating_sub(citation);
            let (left, right) = c.anchor;
            if right - left > budget {
                continue;
            }
            let from = left
                .saturating_sub((budget - (right - left)) / 2)
                .min(c.passage.len().saturating_sub(budget));
            let from = c.passage.ceil_char_boundary(from);
            let to = c
                .passage
                .floor_char_boundary((from + budget).min(c.passage.len()));
            hit.text = c.passage[from..to].trim().to_owned();
            available -= citation + hit.text.len();
            hits.push(hit);
            if hits.len() == self.limit {
                break;
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: &str, text: &str) -> DocumentInput {
        DocumentInput {
            id: id.into(),
            source: "Handbook".into(),
            text: text.into(),
            readers: vec![Principal::Role("analyst".into())],
            expires_at: Some(Timestamp::from_second(10).unwrap()),
        }
    }

    #[test]
    fn reader_grants_and_document_limits_are_closed() {
        let now = Timestamp::UNIX_EPOCH;
        let mut input = doc("team", "shared entry");
        let info = input.metadata("scope", now).unwrap();
        let role = Principal::Role("analyst".into());
        let session = Principal::Session("analyst".into());
        assert!(info.readable(std::slice::from_ref(&role), now));
        assert!(!info.readable(&[session], now));
        assert!(!info.readable(&[], now));
        assert!(!info.readable(&[Principal::Owner], Timestamp::from_second(10).unwrap()));
        assert!(
            input
                .metadata("scope", Timestamp::from_second(10).unwrap())
                .is_err()
        );
        assert!(info.verify("other", &input.text).is_err());
        assert!(info.verify("scope", "forged entry").is_err());
        assert!(doc("../a", "body").metadata("scope", now).is_err());
        assert!(
            doc("ok", &"x".repeat(MAX_DOCUMENT_BYTES + 1))
                .metadata("scope", now)
                .is_err()
        );
        for invalid in [role, Principal::Owner, Principal::Role("*".into())] {
            input.readers.push(invalid);
            assert!(input.metadata("scope", now).is_err());
            input.readers.pop();
        }
        input.source = "bad\nreference".into();
        assert!(input.metadata("scope", now).is_err());
    }

    #[test]
    fn ranking_is_stable_bounded_and_utf8_safe() {
        let body = format!(
            "{}团队流程审批指南 {}",
            "锚".repeat(510),
            "trailing text ".repeat(200)
        );
        let now = Timestamp::UNIX_EPOCH;
        let a = doc("a", &body).metadata("docs", now).unwrap();
        let b = doc("b", &body).metadata("docs", now).unwrap();
        let docs = [(&b, body.as_str()), (&a, body.as_str())];
        let query = Query::new("团队流程审批", 2, 65536).unwrap();
        assert!(TermFilter::build(&body).may_match(&query));
        let hits = query.rank(docs);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, "a");
        assert_eq!(hits[0].chunk, 2);
        assert!(hits[0].text.contains("团队流程审批"));
        assert!(hits[0].citation().contains(&a.revision));
        for budget in [1, 95, 103, 127, 200, 500] {
            let result = Query::new("审批", 2, budget).unwrap().rank(docs);
            assert!(result.iter().all(|h| h.text.contains("审批")));
            let cost: usize = result
                .iter()
                .map(|h| h.citation().len() + h.text.len())
                .sum();
            assert!(cost <= budget);
        }
        let one = Query::new("团", 1, 256).unwrap().rank(docs);
        assert_eq!(one.len(), 1);
        assert!(one[0].text.contains('团'));
        assert!(Query::new("word", 21, 9).is_err());
        assert!(Query::new(" ", 2, 9).is_err());
        assert!(Query::new("x", 2, 0).is_err());
    }
}
