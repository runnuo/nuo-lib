use super::*;
use online::Registry;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

const MANIFEST: &[u8] = br#"id = "example"
name = "Example"
version = "1"
root_url = "https://example.org"
"#;

fn index(version: u64, expires: u64) -> Value {
    let mut package = b"provider_plugin_v1\0provider.toml\0".to_vec();
    package.extend((MANIFEST.len() as u64).to_le_bytes());
    package.extend(MANIFEST);
    json!({
        "schema": 3, "version": version, "expires": expires,
        "target": format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        "entries": [{
            "id": "example", "kind": "provider", "target":"any", "provides":{"providers":["example"]}, "name": "Example", "version": "1",
            "description": "", "publisher": "Demo", "digest": sha256(&package),
            "endpoint": "https://example.org", "static_key": true,
            "permissions": [], "dependencies": [],
            "files": [{"path": "provider.toml", "sha256": sha256(MANIFEST), "size": MANIFEST.len()}]
        }]
    })
}

fn signing_key() -> Ed25519KeyPair {
    let bytes = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(bytes.as_ref()).unwrap()
}

fn expiry() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600
}

#[test]
fn rejects_duplicate_ids_missing_dependencies_unsafe_paths_and_oversize() {
    let reject = |value: Value| {
        assert!(Catalog::parse(&serde_json::to_vec(&value).unwrap(), "test").is_err())
    };
    let mut duplicate = index(1, 0);
    let mut agent = duplicate["entries"][0].clone();
    agent["kind"] = json!("agent");
    agent["endpoint"] = json!("");
    agent["static_key"] = json!(false);
    agent["files"][0]["path"] = json!("agent.toml");
    duplicate["entries"]
        .as_array_mut()
        .unwrap()
        .push(agent.clone());
    reject(duplicate);
    agent["dependencies"] = json!(["absent"]);
    let mut omitted = index(1, 0);
    omitted["entries"][0] = agent;
    reject(omitted);
    for path in [
        "../provider.toml",
        "bin/../provider.toml",
        "/tmp/file",
        "C:\\a",
    ] {
        let mut value = index(1, 0);
        value["entries"][0]["files"][0]["path"] = json!(path);
        reject(value);
    }
    let mut huge = index(1, 0);
    huge["entries"][0]["files"][0]["size"] = json!(MAX_PACKAGE + 1);
    reject(huge);
}

#[tokio::test]
async fn bundled_pin_file_integrity_review_identity_and_lifetime() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = serde_json::to_vec(&index(1, 0)).unwrap();
    let store = Store {
        cache: tmp.path().join("cache"),
        bundle: tmp.path().into(),
        pin: sha256(&bytes),
        online: None,
    };
    let path = tmp.path().join("catalog.json");
    fs::write(&path, &bytes).unwrap();
    let folder = tmp.path().join("objects");
    fs::create_dir(&folder).unwrap();
    let object = folder.join(sha256(MANIFEST));
    fs::write(&object, MANIFEST).unwrap();
    let mut entry = store.load(false).await.unwrap().entries.remove(0);
    let staged = store.stage(&entry).await.unwrap();
    let private = staged.path().parent().unwrap();
    assert_eq!(private.parent(), Some(store.cache.as_path()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(private.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    let file = staged.path().join("provider.toml");
    assert_eq!(fs::read(&file).unwrap(), MANIFEST);
    drop(staged);
    assert!(!file.exists());
    assert_eq!(fs::read_dir(&store.cache).unwrap().count(), 0);
    fs::remove_dir(&store.cache).unwrap();
    fs::write(&store.cache, b"occupied").unwrap();
    let error = store.stage(&entry).await.err().unwrap();
    assert!(
        error.contains("example") && error.contains("cache"),
        "{error}"
    );
    assert_eq!(fs::read(&store.cache).unwrap(), b"occupied");
    fs::remove_file(&store.cache).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(tmp.path(), &store.cache).unwrap();
        assert!(store.stage(&entry).await.is_err());
        fs::remove_file(&store.cache).unwrap();
    }
    fs::write(&object, vec![b'x'; MANIFEST.len()]).unwrap();
    assert!(store.stage(&entry).await.is_err());
    #[cfg(unix)]
    {
        let original = tmp.path().join("valid");
        fs::write(&original, MANIFEST).unwrap();
        fs::remove_file(&object).unwrap();
        std::os::unix::fs::symlink(&original, &object).unwrap();
        assert!(store.stage(&entry).await.is_err());
        fs::remove_file(&object).unwrap();
    }
    fs::write(&object, MANIFEST).unwrap();
    entry.name = "Edited after review".into();
    assert!(store.stage(&entry).await.is_err());
    fs::write(path, serde_json::to_vec_pretty(&index(1, 0)).unwrap()).unwrap();
    assert!(store.load(false).await.is_err());
}

#[test]
fn registry_cache_tracks_the_signing_key_across_origins_and_rechecks_signatures() {
    let tmp = tempfile::tempdir().unwrap();
    let key = signing_key();
    let public = key.public_key().as_ref().try_into().unwrap();
    let expires = expiry();
    let data = serde_json::to_vec(&index(2, expires)).unwrap();
    let previous = Registry::new("https://previous.example/catalog/", public, tmp.path()).unwrap();
    previous.accept(&data, key.sign(&data).as_ref()).unwrap();

    let current = Registry::new(online::OFFICIAL_URL, public, tmp.path()).unwrap();
    let cached = current.cached().unwrap().unwrap();
    assert_eq!(cached.version, 2);
    assert_eq!(cached.source, online::OFFICIAL_URL);
    assert_eq!(cached.entries[0].source, online::OFFICIAL_URL);
    let conflict = serde_json::to_vec(&index(2, expires + 1)).unwrap();
    assert!(
        current
            .accept(&conflict, key.sign(&conflict).as_ref())
            .is_err()
    );
    let other = signing_key();
    let other_key = other.public_key().as_ref().try_into().unwrap();
    assert!(
        Registry::new(online::OFFICIAL_URL, other_key, tmp.path())
            .unwrap()
            .cached()
            .unwrap()
            .is_none()
    );

    // Preserve the indexed bytes and revision record, corrupt only the signature.
    let path = tmp
        .path()
        .join("discover")
        .join(sha256(&public))
        .join(sha256(&data));
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 1;
    fs::write(path, bytes).unwrap();
    assert!(current.cached().is_err());
}

#[test]
fn signature_expiry_and_persistent_rollback_floor() {
    let tmp = tempfile::tempdir().unwrap();
    let key = signing_key();
    let public = key.public_key().as_ref().try_into().unwrap();
    let registry = || Registry::new("https://example.org/", public, tmp.path()).unwrap();
    assert!(Registry::new("http://example.org/", public, tmp.path()).is_err());
    assert!(Registry::new("https://user@example.org/", public, tmp.path()).is_err());
    let now = expiry();
    let accept = |v, t| {
        let body = serde_json::to_vec(&index(v, t)).unwrap();
        registry().accept(&body, key.sign(&body).as_ref())
    };
    let data = serde_json::to_vec(&index(3, now)).unwrap();
    assert!(
        registry()
            .accept(&data, signing_key().sign(&data).as_ref())
            .is_err()
    );
    assert!(accept(2, 1).is_err());
    let latest = accept(3, now).unwrap();
    assert_eq!(accept(3, now).unwrap(), latest);
    assert!(accept(3, now + 1).is_err());
    assert!(accept(2, now).is_err());
    assert_eq!(registry().cached().unwrap(), Some(latest));
    let file = tmp
        .path()
        .join("discover")
        .join(sha256(&public))
        .join(sha256(&data));
    fs::remove_file(file).unwrap();
    assert!(registry().cached().is_err());
    assert!(accept(2, now).is_err());
    assert_eq!(accept(4, now).unwrap().version, 4);
}

fn tile(size: u32) -> Vec<u8> {
    use image::{ColorType, ImageEncoder, codecs::png::PngEncoder};
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            &[64, 128, 255, 128].repeat((size * size) as usize),
            size,
            size,
            ColorType::Rgba8.into(),
        )
        .unwrap();
    bytes
}

fn signed_icons(key: &Ed25519KeyPair, catalog: &[u8], id: &str, png: &[u8]) -> Vec<u8> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let body = serde_json::to_vec(&json!({
        "schema": 1, "catalog_sha256": sha256(catalog),
        "icons": {(id): STANDARD.encode(png)}
    }))
    .unwrap();
    [key.sign(&body).as_ref(), &body].concat()
}

#[test]
fn rejects_artwork_from_other_releases_or_publishers_and_invalid_tiles() {
    let key = signing_key();
    let public = key.public_key().as_ref().try_into().unwrap();
    let bytes = serde_json::to_vec(&index(2, expiry())).unwrap();
    let catalog = Catalog::parse(&bytes, "test").unwrap();
    let png = tile(128);
    let text_chunk = b"\0\0\0\x0dtEXtComment\0Hello\x27\x3e\x81\x20";
    let metadata = [&png[..33], text_chunk, &png[33..]].concat();
    for invalid in [
        signed_icons(&signing_key(), &bytes, "example", &png),
        signed_icons(&key, &[bytes.as_slice(), b" "].concat(), "example", &png),
        signed_icons(&key, &bytes, "unknown", &png),
        signed_icons(&key, &bytes, "example", &tile(129)),
        signed_icons(&key, &bytes, "example", &png[..33]),
        signed_icons(&key, &bytes, "example", &metadata),
        signed_icons(
            &key,
            &bytes,
            "example",
            &[png.as_slice(), b"extra"].concat(),
        ),
        signed_icons(&key, &bytes, "example", &vec![0; 64 * 1024 + 1]),
        vec![0; 2 * 1024 * 1024 + 1],
    ] {
        assert!(catalog.signed_artwork(&invalid, &public).is_none());
    }
    let valid = signed_icons(&key, &bytes, "example", &png);
    assert!(catalog.signed_artwork(&valid, &public).is_some());
}

fn with_package_icon(manifest: &[u8], icon: &[u8]) -> Value {
    let mut metadata = index(1, 0);
    let mut package = b"provider_plugin_v1\0provider.toml\0".to_vec();
    package.extend((manifest.len() as u64).to_le_bytes());
    package.extend(manifest);
    package.extend(b"\0icon.png\0");
    package.extend((icon.len() as u64).to_le_bytes());
    package.extend(icon);
    metadata["entries"][0]["digest"] = json!(sha256(&package));
    metadata["entries"][0]["files"] = json!([
        {"path":"provider.toml","sha256":sha256(manifest),"size":manifest.len()},
        {"path":"icon.png","sha256":sha256(icon),"size":icon.len()}
    ]);
    metadata
}

#[tokio::test]
async fn bundled_artwork_requires_a_pinned_manifest_declaration_and_matching_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let png = tile(128);
    let dir = tmp.path().join("objects");
    fs::create_dir(&dir).unwrap();
    let path = dir.join(sha256(&png));
    fs::write(&path, &png).unwrap();
    for declaration in [
        "",
        "icon = 'https://example.org/logo'",
        "icon = '../icon.png'",
        "icon = 'icon.png'",
    ] {
        let raw = [MANIFEST, declaration.as_bytes()].concat();
        let bytes = serde_json::to_vec(&with_package_icon(&raw, &png)).unwrap();
        let store = Store {
            cache: tmp.path().join("cache"),
            online: None,
            bundle: tmp.path().into(),
            pin: sha256(&bytes),
        };
        fs::write(tmp.path().join("catalog.json"), &bytes).unwrap();
        let catalog = store.load(false).await.unwrap();
        let manifest = dir.join(sha256(&raw));
        assert!(catalog.artwork_in(&store).await.unwrap().pixels.is_empty());
        fs::write(&manifest, &raw).unwrap();
        let images = catalog.artwork_in(&store).await.unwrap();
        let staged = store.stage(&catalog.entries[0]).await;
        if declaration != "icon = 'icon.png'" {
            assert!(images.pixels.is_empty());
            assert!(staged.is_err());
            continue;
        }
        assert!(images.pixels.contains_key("example"));
        assert_eq!(
            fs::read(staged.unwrap().path().join("icon.png")).unwrap(),
            png
        );
        fs::write(&manifest, vec![0; raw.len()]).unwrap();
        assert!(catalog.artwork_in(&store).await.unwrap().pixels.is_empty());
        fs::write(manifest, &raw).unwrap();
        fs::write(&path, vec![0; png.len()]).unwrap();
        assert!(catalog.artwork_in(&store).await.unwrap().pixels.is_empty());
    }
}

#[test]
fn package_icon_limits_and_listing_image_limits_are_independent() {
    let raw = [MANIFEST, b"icon = 'icon.png'"].concat();
    let metadata = with_package_icon(&raw, &vec![0; 256 * 1024]);
    let bytes = serde_json::to_vec(&metadata).unwrap();
    let mut entry = Catalog::parse(&bytes, "test").unwrap().entries.remove(0);
    assert!(entry.verify_manifest(&raw).is_ok());
    entry.files[1].size += 1;
    assert!(entry.validate_files().is_err());
    entry.files.pop();
    assert!(entry.verify_manifest(&raw).is_err());
}

#[tokio::test]
async fn signed_loopback_catalog_to_private_snapshot() {
    use std::io::{BufRead, BufReader, Write};
    let tmp = tempfile::tempdir().unwrap();
    let key = signing_key();
    let data = serde_json::to_vec(&index(2, expiry())).unwrap();
    let signature = key.sign(&data).as_ref().to_vec();
    let icons = signed_icons(&key, &data, "example", &tile(128));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for (path, body) in [
            ("catalog.json".into(), data),
            ("catalog.sig".into(), signature),
            ("icons.pack".into(), icons),
            (format!("objects/{}", sha256(MANIFEST)), MANIFEST.to_vec()),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines();
            assert_eq!(
                lines.next().unwrap().unwrap(),
                format!("GET /{path} HTTP/1.1")
            );
            for line in lines {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    let registry = Registry::new(
        &base,
        key.public_key().as_ref().try_into().unwrap(),
        tmp.path(),
    )
    .unwrap();
    let store = Store {
        cache: tmp.path().join("cache"),
        online: Some(registry),
        bundle: tmp.path().join("absent"),
        pin: String::new(),
    };
    let catalog = store.load(true).await.unwrap();
    let art = catalog.artwork_in(&store).await.unwrap();
    assert_eq!(art.catalog_sha256, catalog.index_digest);
    assert_eq!(art.pixels["example"].len(), 128 * 128 * 4);
    assert_eq!(&art.pixels["example"][..4], &[32, 64, 128, 128]);
    let staged = store.stage(&catalog.entries[0]).await.unwrap();
    assert_eq!(
        fs::read(staged.path().join("provider.toml")).unwrap(),
        MANIFEST
    );
    server.join().unwrap();
    // The origin is now offline. A second install must verify the cached
    // bytes, even if a corrupted file has exactly the expected length.
    assert_eq!(catalog.artwork_in(&store).await.unwrap().pixels, art.pixels);
    let cache = store.online.as_ref().unwrap().state.join("icons.pack");
    let mut invalid = fs::read(&cache).unwrap();
    invalid[0] ^= 1;
    fs::write(cache, invalid).unwrap();
    assert!(catalog.artwork_in(&store).await.is_none());
    let cached = store.stage(&catalog.entries[0]).await.unwrap();
    assert_eq!(
        fs::read(cached.path().join("provider.toml")).unwrap(),
        MANIFEST
    );
    let object = tmp
        .path()
        .join("discover")
        .join(sha256(key.public_key().as_ref()))
        .join("objects")
        .join(sha256(MANIFEST));
    assert_eq!(fs::read(&object).unwrap(), MANIFEST);
    fs::write(object, vec![b'x'; MANIFEST.len()]).unwrap();
    assert!(store.stage(&catalog.entries[0]).await.is_err());
}

// The listener stays bound for the entire transfer. Any extra request or
// missing retry stalls one side of the join and fails the test.
async fn download_with_replies(replies: &[&[u8]]) -> Result<Vec<u8>, String> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let tmp = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let registry = Registry::new(&base, [1; 32], tmp.path()).unwrap();
    let hash = sha256(b"abc");
    let serve = async {
        for reply in replies {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut stream).lines();
            let request = lines.next_line().await.unwrap().unwrap();
            assert_eq!(request, format!("GET /objects/{hash} HTTP/1.1"));
            while !lines.next_line().await.unwrap().unwrap().is_empty() {}
            stream.write_all(reply).await.unwrap();
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let ((), result) = tokio::join!(serve, registry.object(&hash, 3));
        result
    })
    .await
    .expect("unexpected registry GET count")
}

#[tokio::test]
async fn registry_get_retries_disconnections_once_and_discards_partial_bytes() {
    let partial = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nx";
    let complete = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc";
    for interrupted in [b"".as_slice(), partial] {
        assert_eq!(
            download_with_replies(&[interrupted, complete])
                .await
                .unwrap(),
            b"abc"
        );
    }
    assert!(download_with_replies(&[partial, partial]).await.is_err());
}

#[tokio::test]
async fn registry_get_never_retries_status_size_or_digest_errors() {
    for rejected in [
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".as_slice(),
        b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabcd",
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nab",
        b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nxyz",
    ] {
        assert!(download_with_replies(&[rejected]).await.is_err());
    }
}

#[tokio::test]
#[ignore = "requires the reviewed distribution from scripts/build_catalog.py --require-pin"]
async fn reviewed_bundle_stages_every_package() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store {
        cache: tmp.path().join("cache"),
        bundle: PathBuf::from(std::env::var("NUO_TEST_CATALOG_DIR").unwrap()),
        pin: std::env::var("NUO_TEST_CATALOG_SHA256").unwrap(),
        online: None,
    };
    let catalog = store.load(false).await.unwrap();
    for entry in &catalog.entries {
        let snapshot = store
            .stage(entry)
            .await
            .unwrap_or_else(|e| panic!("{}: {e}", entry.id));
        assert!(snapshot.path().join(entry.kind.manifest()).is_file());
    }
    assert!(
        catalog
            .entries
            .iter()
            .any(|entry| entry.id == "commandcode-goat" && entry.static_key)
    );
    assert!(catalog.entries.iter().any(
        |entry| entry.id == "developer" && entry.dependencies == ["filesystem", "shell", "web"]
    ));
}

#[tokio::test]
async fn declared_agent_dependency_cannot_disappear_from_review() {
    let agent = br#"schema_version = 5
id = "example"
name = "Example"
version = "1"
[dependencies]
tools = ["shell"]
"#;
    let mut index = index(1, 0);
    let entry = &mut index["entries"][0];
    entry["kind"] = json!("agent");
    entry["provides"] = json!({"agents":["example"]});
    entry["static_key"] = json!(false);
    entry["endpoint"] = json!("");
    entry["files"] = json!([{"path": "agent.toml", "sha256": sha256(agent), "size": agent.len()}]);
    entry["digest"] = json!(sha256(&[&b"agent.toml\0"[..], agent, &[0]].concat()));
    let bytes = serde_json::to_vec(&index).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        cache: temp.path().join("cache"),
        bundle: temp.path().into(),
        pin: sha256(&bytes),
        online: None,
    };
    fs::write(temp.path().join("catalog.json"), bytes).unwrap();
    let objects = temp.path().join("objects");
    fs::create_dir(&objects).unwrap();
    fs::write(objects.join(sha256(agent)), agent).unwrap();
    let catalog = store.load(false).await.unwrap();
    assert!(
        store
            .stage(&catalog.entries[0])
            .await
            .is_err_and(|e| e.contains("required tools"))
    );
}

#[tokio::test]
async fn registry_refuses_even_local_redirects() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0; 4096];
        assert!(stream.read(&mut buffer).unwrap() > 0);
        stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /another\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        listener
    });
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::new(&base, [1; 32], dir.path()).unwrap();
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        registry.get("catalog.json", MAX_INDEX),
    )
    .await
    .unwrap();
    assert!(result.is_err());
    let listener = server.join().unwrap();
    listener.set_nonblocking(true).unwrap();
    assert!(
        listener
            .accept()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn only_the_official_registry_gets_the_hub_label() {
    let raw = serde_json::to_vec(&index(4, expiry())).unwrap();
    let official = Catalog::parse(&raw, online::OFFICIAL_URL).unwrap();
    assert_eq!(
        official.source_label(),
        "Nuo Hub · Signed catalog · Revision 4"
    );
    for label in ["Bundled", "https://other.example/"] {
        assert_eq!(Catalog::parse(&raw, label).unwrap().source_label(), label);
    }
}

#[test]
fn bundles_are_typed_references_and_share_dependencies_once() {
    let mut catalog = index(1, 0);
    let target = catalog["target"].clone();
    let entries = catalog["entries"].as_array_mut().unwrap();
    for (id, kind, manifest) in [
        ("web", "tool", "tool.toml"),
        ("reporter", "agent", "agent.toml"),
        ("audit", "workflow", "plugin.toml"),
        ("suite", "bundle", "bundle.toml"),
    ] {
        let mut e = entries[0].clone();
        e["id"] = json!(id);
        e["kind"] = json!(kind);
        e["provides"] = json!({format!("{kind}s"):[id]});
        e["endpoint"] = json!("");
        e["static_key"] = json!(false);
        e["files"][0]["path"] = json!(manifest);
        e["target"] = target.clone();
        match kind {
            "tool" => {
                e["exports"] = json!(["read_url", "search_web"]);
                let mut bin = e["files"][0].clone();
                bin["path"] = json!("bin/nuo-tool-web");
                e["files"].as_array_mut().unwrap().push(bin);
            }
            "agent" => e["dependencies"] = json!(["web"]),
            "workflow" => e["required_agents"] = json!(["reporter", "explore"]),
            _ => {
                e["provides"] = json!({"tools":["web"],"agents":["reporter"],"workflows":["audit"]})
            }
        }
        entries.push(e);
    }
    let parse = |v: &Value| Catalog::parse(&serde_json::to_vec(v).unwrap(), "test");
    let c = parse(&catalog).unwrap();
    let ids: Vec<_> = c
        .resolve("suite")
        .unwrap()
        .into_iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(ids, ["web", "reporter", "audit", "suite"]);
    catalog["entries"][4]["provides"] = json!({"providers":["example"]});
    assert_eq!(parse(&catalog).unwrap().resolve("suite").unwrap().len(), 2);
    for invalid in [
        json!({"tools":["reporter"]}),
        json!({"tools":["read_url"]}),
        json!({"tools":["web","web"]}),
        json!({}),
    ] {
        catalog["entries"][4]["provides"] = invalid;
        assert!(parse(&catalog).is_err());
    }
}

#[tokio::test]
async fn changed_review_or_failed_staging_cannot_mutate_a_profile() {
    use nuo_protocol::{ControlRequest, PluginInventory, SkillInstallTarget};
    let tmp = tempfile::tempdir().unwrap();
    let bytes = serde_json::to_vec(&index(1, 0)).unwrap();
    fs::write(tmp.path().join("catalog.json"), &bytes).unwrap();
    let store = Store::new(
        tmp.path(),
        tmp.path().join("cache"),
        Some((tmp.path().into(), sha256(&bytes))),
        false,
    )
    .unwrap();
    let catalog = store.load(false).await.unwrap();
    let read_only = |request| async move {
        assert!(matches!(request, ControlRequest::QueryPluginInventory));
        Ok(serde_json::to_string(&PluginInventory::default()).unwrap())
    };
    let plan = install::preview(
        &store,
        &catalog,
        "example",
        SkillInstallTarget::User,
        read_only,
    )
    .await
    .unwrap();
    let token = plan.expected_plan.clone();
    assert!(
        install::apply(&store, &plan, "invalid", read_only)
            .await
            .is_err()
    );
    assert!(
        install::apply(&store, &plan, &token, read_only)
            .await
            .is_err()
    );
    let objects = tmp.path().join("objects");
    fs::create_dir_all(&objects).unwrap();
    fs::write(objects.join(sha256(MANIFEST)), MANIFEST).unwrap();
    let mut altered = plan;
    altered.items[0].permissions.push("write".into());
    assert!(
        install::apply(&store, &altered, &token, read_only)
            .await
            .is_err()
    );
}
