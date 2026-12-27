//! Shared, headless owner client. Only this process sees local filenames.
use super::{A, D, Principal, Request, encode};
use base64::{Engine, engine::general_purpose::STANDARD};
use nuo_protocol::knowledge::artifact::{
    ArtifactPage, ArtifactRef, MAX_ARTIFACT_BYTES, MAX_PAGE_BYTES, MAX_UPLOAD_BYTES, Upload,
    Uploaded, validate_id, validate_upload,
};
use nuo_protocol::media::{Kind, Request as Media};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub const USAGE: &str = "  data request FILE|-
  data list SCOPE
  data search SCOPE QUERY
  data artifacts
  data analyze ID
  data upload FILE MEDIA_TYPE TTL_SECONDS
  data download ID OUTPUT
  data media submit PROVIDER image|video JOB_UUID PROMPT
  data media status|cancel|revoke JOB_UUID
  data media download JOB_UUID OUTPUT";
const MAX_REQUEST: u64 = 2 * 1024 * 1024;

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn request(input: impl Read) -> Result<Request, String> {
    let mut bytes = Vec::new();
    input
        .take(MAX_REQUEST + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() as u64 > MAX_REQUEST {
        return Err("request exceeds 2 MiB".into());
    }
    serde_json::from_slice(&bytes).map_err(error)
}

/// For command-line entry points. File operations run on the caller's thread.
pub async fn command<F>(
    args: &[String],
    mut call: impl FnMut(Request) -> F,
) -> Result<String, String>
where
    F: Future<Output = Result<String, String>>,
{
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let action = match args.as_slice() {
        ["request", "-"] => request(io::stdin().lock())?,
        ["request", path] => request(File::open(path).map_err(error)?)?,
        ["list", scope] => Request::Documents(D::List {
            scope: scope.to_string(),
        }),
        ["search", scope, query] => Request::Documents(D::Search {
            scope: scope.to_string(),
            query: query.to_string(),
            limit: 10,
        }),
        ["artifacts"] => Request::Artifact(A::List {}),
        ["analyze", id] => {
            validate_id(id)?;
            Request::Artifact(A::Analyze { id: id.to_string() })
        }
        ["upload", path, media, ttl] => {
            let mut pending = None;
            let result = upload(
                path,
                media,
                ttl.parse().map_err(error)?,
                &mut pending,
                &mut call,
            )
            .await;
            if result.is_err()
                && let Some(id) = pending
            {
                // Only cancel an acknowledged, incomplete transfer. A lost
                // final acknowledgement must never delete a published object.
                let _ = call(Request::Artifact(A::CancelUpload { id })).await;
            }
            return result;
        }
        ["download", id, path] => {
            return download(Download::Artifact(id), Path::new(path), call).await;
        }
        ["media", "submit", provider, kind, id, prompt] => Request::Media(Media::Submit {
            id: id.to_string(),
            provider: provider.to_string(),
            kind: match *kind {
                "image" => Kind::Image,
                "video" => Kind::Video,
                _ => return Err(USAGE.into()),
            },
            prompt: prompt.to_string(),
        }),
        ["media", "status", id] => Request::Media(Media::Status { id: id.to_string() }),
        ["media", "cancel", id] => Request::Media(Media::Cancel { id: id.to_string() }),
        ["media", "revoke", id] => Request::Media(Media::Revoke { id: id.to_string() }),
        ["media", "download", id, path] => {
            return download(Download::Media(id), Path::new(path), call).await;
        }
        _ => return Err(USAGE.into()),
    };
    if let Request::Media(request) = &action {
        request.validate()?;
    }
    let json = call(action).await?;
    serde_json::from_str::<serde::de::IgnoredAny>(&json).map_err(error)?;
    Ok(json)
}

async fn upload<F>(
    path: &str,
    media: &str,
    ttl_secs: u32,
    pending: &mut Option<String>,
    mut call: impl FnMut(Request) -> F,
) -> Result<String, String>
where
    F: Future<Output = Result<String, String>>,
{
    validate_upload(&Principal::Owner, media, ttl_secs)?;
    if !fs::metadata(path).map_err(error)?.is_file() {
        return Err("expected a regular file".into());
    }
    let mut file = File::open(path).map_err(error)?;
    let meta = file.metadata().map_err(error)?;
    let total = meta.len();
    if !meta.is_file() || total > MAX_ARTIFACT_BYTES {
        return Err("invalid artifact file or size".into());
    }
    let mut hash = Sha256::new();
    let mut offset = 0;
    let mut buf = vec![0; MAX_UPLOAD_BYTES as usize];
    loop {
        let len = (total - offset).min(u64::from(MAX_UPLOAD_BYTES)) as usize;
        file.read_exact(&mut buf[..len]).map_err(error)?;
        let next = offset + len as u64;
        if next == total && file.read(&mut [0]).map_err(error)? != 0 {
            return Err("file grew during upload".into());
        }
        hash.update(&buf[..len]);
        let chunk = Upload {
            id: pending.clone(),
            offset,
            total,
            media_type: media.into(),
            ttl_secs,
            data_base64: STANDARD.encode(&buf[..len]),
        };
        let response = call(Request::Artifact(A::Upload { chunk })).await?;
        let ack: Uploaded = serde_json::from_str(&response).map_err(error)?;
        validate_id(&ack.id)?;
        if pending.as_ref().is_some_and(|id| id != &ack.id) || ack.next_offset != next {
            return Err("upload acknowledgement mismatch".into());
        }
        if next == total {
            let artifact = ack.artifact.ok_or("missing published artifact")?;
            artifact.validate()?;
            if artifact.id != ack.id
                || artifact.media_type != media
                || artifact.bytes != total
                || artifact.sha256 != format!("{:x}", hash.finalize())
            {
                return Err("published artifact mismatch".into());
            }
            return encode(artifact);
        }
        if ack.artifact.is_some() {
            return Err("premature publication".into());
        }
        *pending = Some(ack.id);
        offset = next;
    }
}

struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[derive(Clone, Copy)]
enum Download<'a> {
    Artifact(&'a str),
    Media(&'a str),
}

impl Download<'_> {
    fn read(self, offset: u64) -> Result<Request, String> {
        match self {
            Self::Artifact(id) => {
                validate_id(id)?;
                Ok(Request::Artifact(A::Read {
                    id: id.into(),
                    offset,
                    limit: MAX_PAGE_BYTES,
                }))
            }
            Self::Media(id) => {
                let request = Media::Read {
                    id: id.into(),
                    offset,
                    limit: MAX_PAGE_BYTES,
                };
                request.validate()?;
                Ok(Request::Media(request))
            }
        }
    }

    fn accepts(self, artifact: &ArtifactRef) -> bool {
        match self {
            Self::Artifact(id) => artifact.id == id,
            Self::Media(job) => {
                artifact.id != job
                    && [Kind::Image, Kind::Video]
                        .iter()
                        .any(|kind| kind.media_type() == artifact.media_type)
            }
        }
    }
}

async fn download<F>(
    source: Download<'_>,
    path: &Path,
    mut call: impl FnMut(Request) -> F,
) -> Result<String, String>
where
    F: Future<Output = Result<String, String>>,
{
    let mut read = source.read(0)?;
    if path.try_exists().map_err(error)? {
        return Err("download destination already exists".into());
    }
    let name = path.with_file_name(format!(".nuo-{}.tmp", uuid::Uuid::new_v4()));
    let file = crate::secure_file::create_new_private_file(&name).map_err(error)?;
    let temp = Temporary(name);
    let mut file = file;
    let mut hash = Sha256::new();
    let mut offset = 0;
    let mut reference: Option<ArtifactRef> = None;
    loop {
        let response = call(read).await?;
        let page: ArtifactPage = serde_json::from_str(&response).map_err(error)?;
        if page.offset != offset
            || !source.accepts(&page.artifact)
            || reference.as_ref().is_some_and(|a| a != &page.artifact)
        {
            return Err("download page mismatch".into());
        }
        let bytes = page.decode()?;
        file.write_all(&bytes).map_err(error)?;
        hash.update(&bytes);
        let Some(next) = page.next_offset else {
            if format!("{:x}", hash.finalize()) != page.artifact.sha256 {
                return Err("download digest mismatch".into());
            }
            file.sync_all().map_err(error)?;
            drop(file);
            // Atomic no-clobber publication, including racing destinations.
            fs::hard_link(&temp.0, path).map_err(error)?;
            return encode(page.artifact);
        };
        reference = Some(page.artifact);
        offset = next;
        read = source.read(offset)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::ready;

    #[test]
    fn accepts_one_bounded_json_request() {
        let body = r#"{"kind":"artifact","request":{"action":"list"}}"#;
        assert!(request(body.as_bytes()).is_ok());
        assert!(request(body.repeat(2).as_bytes()).is_err());
        assert!(request(format!("{body}{}", " ".repeat(MAX_REQUEST as usize)).as_bytes()).is_err());
    }

    fn no_transport(_: Request) -> std::future::Ready<Result<String, String>> {
        panic!("invalid request reached transport")
    }

    #[tokio::test]
    async fn media_commands_preserve_exact_owner_requests() {
        let tmp = tempfile::tempdir().unwrap();
        let job = uuid::Uuid::new_v4().to_string();
        let file = tmp.path().join("request.json");
        for (mode, kind) in [("image", Kind::Image), ("video", Kind::Video)] {
            let prompt = "A mountain path\nin winter";
            let expected = Request::Media(Media::Submit {
                id: job.clone(),
                provider: "studio".into(),
                kind,
                prompt: prompt.into(),
            });
            fs::write(&file, encode(&expected).unwrap()).unwrap();
            for args in [
                vec!["media", "submit", "studio", mode, &job, prompt],
                vec!["request", file.to_str().unwrap()],
            ] {
                let args: Vec<_> = args.into_iter().map(str::to_string).collect();
                let json = command(&args, |request| {
                    assert_eq!(request, expected);
                    ready(Ok("{}".into()))
                })
                .await
                .unwrap();
                assert_eq!(json, "{}");
            }
            assert!(
                crate::data::DataStore::new(tmp.path())
                    .execute_owner(expected)
                    .is_err()
            );
        }
        for (action, expected) in [
            ("status", Media::Status { id: job.clone() }),
            ("cancel", Media::Cancel { id: job.clone() }),
            ("revoke", Media::Revoke { id: job.clone() }),
        ] {
            command(&["media".into(), action.into(), job.clone()], |request| {
                assert_eq!(request, Request::Media(expected.clone()));
                ready(Ok("{}".into()))
            })
            .await
            .unwrap();
        }
        let invalid = Request::Media(Media::Status { id: "other".into() });
        fs::write(&file, encode(invalid).unwrap()).unwrap();
        for args in [
            vec!["media", "status", "other"],
            vec!["media", "submit", "studio", "audio", &job, "ok"],
            vec!["media", "submit", "studio", "image", &job, " "],
            vec!["request", file.to_str().unwrap()],
        ] {
            let args: Vec<_> = args.into_iter().map(str::to_string).collect();
            assert!(command(&args, no_transport).await.is_err());
        }
    }

    #[tokio::test]
    async fn media_download_verifies_one_independent_artifact_without_clobbering() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("output");
        let job = uuid::Uuid::new_v4().to_string();
        let args = [
            "media".into(),
            "download".into(),
            job.clone(),
            path.to_str().unwrap().into(),
        ];
        let bytes = b"abcdefgh";
        let artifact = ArtifactRef {
            id: uuid::Uuid::new_v4().to_string(),
            media_type: "image/png".into(),
            bytes: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(bytes)),
            expires_at: nuo_protocol::knowledge::artifact::Timestamp::MAX,
        };
        for fault in [
            "id", "kind", "alias", "mismatch", "digest", "revoked", "race", "ok",
        ] {
            let result = command(&args, |request| {
                let Request::Media(Media::Read { id, offset, limit }) = request else {
                    panic!()
                };
                assert_eq!(id, job);
                assert_eq!(limit, MAX_PAGE_BYTES);
                let data = match offset {
                    0 => &bytes[..4],
                    4 => &bytes[4..],
                    _ => panic!(),
                };
                let mut page = ArtifactPage::new(artifact.clone(), offset, data).unwrap();
                match fault {
                    "id" if offset > 0 => page.artifact.id = uuid::Uuid::new_v4().to_string(),
                    "kind" => page.artifact.media_type = "text/plain".into(),
                    "alias" => page.artifact.id.clone_from(&job),
                    "mismatch" if offset > 0 => page.artifact.media_type = "video/mp4".into(),
                    "digest" => page.artifact.sha256 = "a".repeat(64),
                    "revoked" if offset > 0 => return ready(Err("access revoked".into())),
                    "race" if offset > 0 => fs::write(&path, b"existing").unwrap(),
                    _ => {}
                }
                ready(encode(page))
            })
            .await;
            if fault == "ok" {
                assert_eq!(
                    serde_json::from_str::<ArtifactRef>(&result.unwrap()).unwrap(),
                    artifact
                );
                assert_eq!(fs::read(&path).unwrap(), bytes);
                assert!(command(&args, no_transport).await.is_err());
            } else {
                assert!(result.is_err(), "{fault}");
                if fault == "race" {
                    assert_eq!(fs::read(&path).unwrap(), b"existing");
                    fs::remove_file(&path).unwrap();
                }
                assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0, "{fault}");
            }
        }
    }
}
