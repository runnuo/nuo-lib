use base64::{Engine, engine::general_purpose::STANDARD};
use nuo_host::{
    artifact::ArtifactStore,
    data::{DataStore, Reader, Source, command},
};
use nuo_protocol::knowledge::{
    ArtifactRequest as A, Principal, Request,
    artifact::{ArtifactPage, ArtifactRef, MAX_ARTIFACT_BYTES, MAX_UPLOAD_BYTES, Upload, Uploaded},
};
use serde_json::{Value, json};
use std::{fs, future::ready, time::Instant};

const OWNER: Principal = Principal::Owner;

#[test]
fn upload_resume_requires_exact_metadata_and_visit_rechecks_access() {
    let tmp = tempfile::tempdir().unwrap();
    let open = || ArtifactStore::new(tmp.path());
    let first = Upload {
        id: None,
        offset: 0,
        total: 700_000,
        media_type: "text/plain".into(),
        ttl_secs: 300,
        data_base64: STANDARD.encode(vec![7; 600_000]),
    };
    let reader = Principal::Role("reader".into());
    let id = open().upload(&OWNER, first.clone()).unwrap().id;
    assert!(open().list(&OWNER).unwrap().is_empty());
    let next = Upload {
        id: Some(id.clone()),
        offset: 600_000,
        data_base64: STANDARD.encode(vec![9; 50_000]),
        ..first.clone()
    };
    for invalid in [
        Upload {
            offset: 600_001,
            ..next.clone()
        },
        Upload {
            ttl_secs: 1,
            ..next.clone()
        },
        Upload {
            total: MAX_ARTIFACT_BYTES + 1,
            ..next.clone()
        },
        Upload {
            id: Some(uuid::Uuid::new_v4().to_string()),
            ..next.clone()
        },
        Upload {
            data_base64: STANDARD.encode(vec![0; MAX_UPLOAD_BYTES as usize + 1]),
            ..first.clone()
        },
    ] {
        assert!(open().upload(&OWNER, invalid).is_err());
    }
    assert!(open().upload(&reader, next.clone()).is_err());
    assert!(open().cancel_upload(&reader, &id).is_err());
    assert_eq!(
        open().upload(&OWNER, next.clone()).unwrap().next_offset,
        650_000
    );
    assert!(open().upload(&OWNER, next.clone()).is_err());
    let last = Upload {
        offset: 650_000,
        ..next
    };
    assert!(
        open()
            .upload(&OWNER, last.clone())
            .unwrap()
            .artifact
            .is_some()
    );
    assert!(open().upload(&OWNER, last).is_err());
    assert!(open().cancel_upload(&OWNER, &id).is_err());
    open().grant(&OWNER, &id, &reader).unwrap();
    let mut blocks = 0;
    assert!(
        open()
            .visit(&reader, &id, |_| {
                blocks += 1;
                open().revoke(&OWNER, &id, &reader)
            })
            .is_err()
    );
    assert_eq!(blocks, 1);
    assert_eq!(
        open()
            .visit(&OWNER, &id, |_| Err("cancel".into()))
            .unwrap_err(),
        "cancel"
    );
    let pending = open().upload(&OWNER, first).unwrap();
    open().cancel_upload(&OWNER, &pending.id).unwrap();
    assert!(!tmp.path().join(pending.id).exists());
}

#[tokio::test]
async fn client_never_publishes_unverified_or_overwriting_downloads() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("private");
    let store = DataStore::new(&root);
    let data = vec![3; 70_000];
    let a = ArtifactStore::new(root.join("artifacts"))
        .put(&OWNER, "text/plain", 60, data.as_slice())
        .unwrap();
    let out = tmp.path().join("out");
    let args = [
        "download".into(),
        a.id.clone(),
        out.to_str().unwrap().into(),
    ];
    #[cfg(unix)]
    let original = fs::metadata(tmp.path()).unwrap().permissions();
    for kind in 0..5 {
        let result = command(&args, |r| {
            let mut page: ArtifactPage =
                serde_json::from_str(&store.execute_owner(r).unwrap()).unwrap();
            match kind {
                0 => page.artifact.id = uuid::Uuid::new_v4().to_string(),
                1 => page.offset += 1,
                2 => page.data_base64 = STANDARD.encode(vec![0; page.decode().unwrap().len()]),
                3 if page.offset > 0 => page.artifact.media_type = "text/html".into(),
                4 => page.next_offset = None,
                _ => {}
            }
            ready(Ok(serde_json::to_string(&page).unwrap()))
        })
        .await;
        assert!(result.is_err());
        assert!(!out.exists());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
    assert!(
        command(&args, |r| {
            if !out.exists() {
                fs::write(&out, "racer").unwrap();
            }
            ready(store.execute_owner(r))
        })
        .await
        .is_err()
    );
    assert_eq!(fs::read(&out).unwrap(), b"racer");
    fs::remove_file(&out).unwrap();
    command(&args, |r| ready(store.execute_owner(r)))
        .await
        .unwrap();
    assert_eq!(fs::read(&out).unwrap(), data);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(tmp.path()).unwrap().permissions(), original);
        assert_eq!(fs::metadata(out).unwrap().permissions().mode() & 0o077, 0);
    }
}

#[tokio::test]
async fn client_cancels_failed_uploads_and_rejects_forged_acknowledgements() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("input");
    let args = [
        "upload".into(),
        input.to_str().unwrap().into(),
        "text/plain".into(),
        "60".into(),
    ];
    for kind in 0..4 {
        fs::write(&input, vec![0; MAX_UPLOAD_BYTES as usize * 2 + 1]).unwrap();
        let store = DataStore::new(tmp.path());
        let mut cancelled = false;
        let result = command(&args, |r| {
            let uploading = matches!(r, Request::Artifact(A::Upload { .. }));
            if matches!(r, Request::Artifact(A::CancelUpload { .. })) {
                cancelled = true;
            }
            let response = store.execute_owner(r).unwrap();
            if !uploading {
                return ready(Ok(response));
            }
            let mut ack: Uploaded = serde_json::from_str(&response).unwrap();
            if ack.next_offset == u64::from(MAX_UPLOAD_BYTES) {
                if kind == 0 {
                    fs::write(&input, "truncated").unwrap();
                }
            } else {
                match kind {
                    1 => ack.id = uuid::Uuid::new_v4().to_string(),
                    2 => ack.next_offset += 1,
                    _ => return ready(Err("transport".into())),
                }
            }
            ready(Ok(serde_json::to_string(&ack).unwrap()))
        })
        .await;
        assert!(result.is_err() && cancelled);
        assert!(
            !fs::read_dir(tmp.path().join("artifacts"))
                .unwrap()
                .any(|e| e.unwrap().path().is_dir())
        );
    }
    fs::write(&input, "").unwrap();
    let store = DataStore::new(tmp.path());
    let response = command(&args, |r| ready(store.execute_owner(r)))
        .await
        .unwrap();
    let a: ArtifactRef = serde_json::from_str(&response).unwrap();
    assert_eq!(a.bytes, 0);
    let out = tmp.path().join("empty");
    command(
        &["download".into(), a.id, out.to_str().unwrap().into()],
        |r| ready(store.execute_owner(r)),
    )
    .await
    .unwrap();
    assert_eq!(fs::read(out).unwrap(), b"");
    assert!(
        command(&args, |r| {
            let mut ack: Uploaded = serde_json::from_str(&store.execute_owner(r).unwrap()).unwrap();
            ack.artifact.as_mut().unwrap().sha256 = "00".repeat(32);
            ready(Ok(serde_json::to_string(&ack).unwrap()))
        })
        .await
        .is_err()
    );
}

#[test]
fn streamed_statistics_handle_split_rows_binary_and_deadlines() {
    let tmp = tempfile::tempdir().unwrap();
    let store = DataStore::new(tmp.path());
    let analyze = |media: &str, data: &[u8]| {
        let a = ArtifactStore::new(tmp.path().join("artifacts"))
            .put(&OWNER, media, 60, data)
            .unwrap();
        let result = store
            .execute_owner(Request::Artifact(A::Analyze { id: a.id }))
            .unwrap();
        serde_json::from_str::<Value>(&result).unwrap()
    };
    let text = "10\n".repeat(174_762) + "9223372036854775807\r\n-3";
    let stats = analyze("text/plain", text.as_bytes());
    assert_eq!(stats["lines"], 174764);
    assert_eq!(
        stats["integer_column"],
        json!({"min":-3,"max":i64::MAX,"sum":(i128::from(i64::MAX)+1747617).to_string()})
    );
    let wide = analyze("text/plain", &vec![b'1'; 600_000]);
    assert_eq!(wide["max_line_bytes"], 600_000);
    assert!(wide.get("integer_column").is_none());
    let binary = analyze("application/octet-stream", b"13\n");
    assert!(binary.get("lines").is_none() && binary.get("integer_column").is_none());
    let user = Reader::new("analyst", "session");
    for source in [Source::Artifacts, Source::Knowledge("manual".into())] {
        assert!(
            store
                .evidence(&user, &source, "test", 1, Instant::now())
                .is_err()
        );
    }
}

#[test]
fn collection_lock_contention_respects_the_round_deadline() {
    use nuo_host::fsutil::FileLock;
    use std::time::Duration;
    let tmp = tempfile::tempdir().unwrap();
    let store = DataStore::new(tmp.path());
    store.execute_owner(serde_json::from_value(json!({"kind":"documents","request":{"action":"put",
        "scope":"manual","document":{"id":"code","source":"guide","text":"code","readers":[{"role":"developer"}]}
    }})).unwrap()).unwrap();
    let dir = fs::read_dir(tmp.path().join("knowledge"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let _lock = FileLock::acquire(&dir.join("catalog.json")).unwrap();
    let start = Instant::now();
    let result = store.evidence(
        &Reader::new("developer", "session"),
        &Source::Knowledge("manual".into()),
        "code",
        1,
        start + Duration::from_millis(100),
    );
    assert!(result.is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
}
