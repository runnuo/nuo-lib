use nuo_host::artifact::ArtifactStore;
use nuo_protocol::knowledge::{
    Principal,
    artifact::{ArtifactPage, MAX_PAGE_BYTES},
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    sync::Barrier,
    thread,
};

const TYPE: &str = "application/octet-stream";

#[test]
fn large_artifact_round_trips_across_blocks_and_reopen() {
    let root = tempfile::tempdir().unwrap();
    let owner = Principal::Owner;
    let data = (0..1_111_777).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    let reference = ArtifactStore::new(root.path())
        .put(&owner, TYPE, 3600, data.as_slice())
        .unwrap();
    assert_eq!(reference.bytes, data.len() as u64);
    assert_eq!(reference.sha256, format!("{:x}", Sha256::digest(&data)));
    let wire = serde_json::to_string(&reference).unwrap();
    assert!(wire.len() < 512 && !wire.contains("path"));
    let reopened = ArtifactStore::new(root.path());
    let mut received = Vec::new();
    loop {
        let page = reopened
            .read(
                &owner,
                &reference.id,
                received.len() as u64,
                MAX_PAGE_BYTES - 13,
            )
            .unwrap();
        let page: ArtifactPage =
            serde_json::from_slice(&serde_json::to_vec(&page).unwrap()).unwrap();
        assert_eq!(page.artifact, reference);
        received.extend(page.decode().unwrap());
        let Some(next) = page.next_offset else {
            break;
        };
        assert_eq!(next, received.len() as u64);
    }
    assert_eq!(received, data);
    let empty = reopened.put(&owner, TYPE, 3600, io::empty()).unwrap();
    let page = reopened.read(&owner, &empty.id, 0, 1).unwrap();
    assert!(page.decode().unwrap().is_empty());
    assert!(page.next_offset.is_none());
}

#[test]
fn grants_and_deletion_are_checked_on_every_page() {
    let root = tempfile::tempdir().unwrap();
    let open = || ArtifactStore::new(root.path());
    let (owner, reader, other) = (
        Principal::Owner,
        Principal::Role("audit".into()),
        Principal::Session("audit".into()),
    );
    let object = open().put(&owner, TYPE, 3600, &b"report"[..]).unwrap();
    let id = &object.id;
    assert!(open().inspect(&reader, id).is_err());
    assert!(open().read(&owner, "../malicious", 0, 1).is_err());
    assert!(open().read(&owner, &object.sha256, 0, 1).is_err());
    assert!(open().list(&reader).unwrap().is_empty());
    open().grant(&owner, id, &reader).unwrap();
    assert_eq!(open().list(&reader).unwrap(), std::slice::from_ref(&object));
    assert!(open().read(&other, id, 0, 1).is_err());
    assert!(open().grant(&reader, id, &other).is_err());
    assert!(open().revoke(&reader, id, &owner).is_err());
    assert!(open().delete(&reader, id).is_err());
    let next = open().read(&reader, id, 0, 3).unwrap().next_offset.unwrap();
    open().revoke(&owner, id, &reader).unwrap();
    assert!(open().read(&reader, id, next, 3).is_err());
    assert!(open().list(&reader).unwrap().is_empty());
    open().delete(&owner, id).unwrap();
    assert!(open().inspect(&owner, id).is_err());
    assert!(!root.path().join(id).exists());
}

#[test]
fn concurrent_grants_are_not_lost() {
    let root = tempfile::tempdir().unwrap();
    let owner = Principal::Owner;
    let store = ArtifactStore::new(root.path());
    let object = store.put(&owner, TYPE, 3600, &b"hello"[..]).unwrap();
    let gate = Barrier::new(2);
    let grant = |name: &str| {
        let peer = ArtifactStore::new(root.path());
        gate.wait();
        peer.grant(&owner, &object.id, &Principal::Role(name.into()))
            .unwrap();
    };
    thread::scope(|scope| {
        scope.spawn(|| grant("one"));
        scope.spawn(|| grant("two"));
    });
    for name in ["one", "two"] {
        let reader = Principal::Role(name.into());
        assert_eq!(store.inspect(&reader, &object.id).unwrap(), object);
    }
}

#[test]
fn failed_uploads_and_corruption_never_release_partial_data() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }
    let root = tempfile::tempdir().unwrap();
    let owner = Principal::Owner;
    let store = ArtifactStore::new(root.path());
    let broken = io::repeat(0).take(1024 * 1024).chain(Broken);
    assert!(store.put(&owner, TYPE, 3600, broken).is_err());
    assert!(store.list(&owner).unwrap().is_empty());
    assert_eq!(store.purge_expired().unwrap(), 0);
    let object = store.put(&owner, TYPE, 3600, &b"hello"[..]).unwrap();
    let container = root.path().join(&object.id);
    fs::write(container.join("0"), b"jello").unwrap();
    assert!(store.read(&owner, &object.id, 1, 1).is_err());
    fs::write(container.join("manifest"), b"{}").unwrap();
    assert!(store.inspect(&owner, &object.id).is_err());
    assert!(store.read(&owner, &object.id, 0, 1).is_err());
}
