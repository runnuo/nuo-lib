use nuo_host::knowledge::KnowledgeIndex;
use nuo_protocol::knowledge::{
    Principal,
    retrieval::{DocumentInput, Timestamp},
};
use std::fs;

const OWNER: Principal = Principal::Owner;
fn analyst() -> Principal {
    Principal::Role("analyst".into())
}

fn doc(id: &str, text: &str) -> DocumentInput {
    DocumentInput {
        id: id.into(),
        source: format!("handbook/{id}.md"),
        text: text.into(),
        readers: vec![analyst()],
        expires_at: None,
    }
}

#[test]
fn bilingual_hit_at_three_and_top_one_precision() {
    // Exactly one gold document per query. Each language must separately
    // achieve Hit@3 = 1.0 and P@1 >= 0.8, with a distractor sharing key terms.
    let documents = [
        (
            "refund",
            "A late train refund is issued to your original payment card within 7 working days.",
        ),
        (
            "tickets",
            "Train tickets can be exchanged before the scheduled departure.",
        ),
        (
            "cards",
            "Replace your lost payment card through the mobile app.",
        ),
        (
            "delivery",
            "Late parcel delivery qualifies for a shipping refund.",
        ),
        (
            "travel",
            "Attach a train ticket or an airline receipt when submitting a travel expense.",
        ),
        ("假期", "病假申请需要医院证明，提交给直属主管审核。"),
        ("报销", "出差报销需上传车票和住宿发票，主管审核后打款。"),
        ("年假", "年假申请请在出发前七个工作日提交。"),
        ("住宿", "住宿预订前先联系主管，确认酒店房价上限。"),
        ("培训", "新员工培训包括信息安全与报销流程。"),
    ];
    let root = tempfile::tempdir().unwrap();
    let db = KnowledgeIndex::new(root.path());
    for (id, text) in documents {
        db.put("policy", &OWNER, doc(id, text)).unwrap();
    }
    let mut private = doc(
        "private",
        "late train refund late train refund 病假申请需要医院证明",
    );
    private.readers.clear();
    db.put("policy", &OWNER, private).unwrap();
    let english = [
        ("late TRAIN refund", "refund"),
        ("exchanged train tickets", "tickets"),
        ("lost card", "cards"),
        ("late shipping parcel", "delivery"),
        ("travel expense receipt", "travel"),
    ];
    let chinese = [
        ("申请病假要什么证明", "假期"),
        ("出差报销发票", "报销"),
        ("年假申请时间", "年假"),
        ("酒店住宿预订", "住宿"),
        ("新员工信息安全培训", "培训"),
    ];
    for cases in [english, chinese] {
        let mut top_one = 0;
        for (query, gold) in cases {
            let hits = db.search("policy", &[analyst()], query, 3, 8192).unwrap();
            assert!(hits.iter().all(|h| h.id != "private"));
            assert!(
                hits.len() <= 3 && hits.iter().any(|h| h.id == gold),
                "{query} -> {hits:?}"
            );
            top_one += usize::from(hits[0].id == gold);
        }
        assert!(top_one >= 4, "top-one hits {top_one}/5");
    }
    assert!(
        db.search("policy", &[analyst()], "unrelatedword", 3, 8192)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn access_and_revision_changes_survive_reopen() {
    let root = tempfile::tempdir().unwrap();
    let open = || KnowledgeIndex::new(root.path());
    let db = open();
    let first = db
        .put("scope", &OWNER, doc("handbook", "fulfillment version one"))
        .unwrap();
    let other = Principal::Session("analyst".into());
    let hits = |scope: &str, actor: &Principal, text: &str| {
        open()
            .search(scope, std::slice::from_ref(actor), text, 3, 8192)
            .unwrap()
    };
    assert!(hits("scope", &other, "one").is_empty());
    assert!(hits("elsewhere", &analyst(), "one").is_empty());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    assert!(db.search("scope", &[], "one", 1, 100).is_err());
    assert!(db.list("scope", &analyst()).is_err());
    assert!(db.delete("scope", &analyst(), "handbook").is_err());
    assert!(
        db.put("scope", &analyst(), doc("handbook", "fake"))
            .is_err()
    );
    assert!(
        db.set_readers("scope", &analyst(), "handbook", vec![])
            .is_err()
    );
    let initial = hits("scope", &analyst(), "one");
    assert_eq!(initial[0].revision, first.revision);
    assert!(initial[0].citation().contains("handbook/handbook.md"));
    db.set_readers("scope", &OWNER, "handbook", vec![other.clone()])
        .unwrap();
    assert!(hits("scope", &analyst(), "one").is_empty());
    assert_eq!(hits("scope", &other, "one").len(), 1);
    assert_eq!(
        db.search("scope", &[analyst(), other.clone()], "one", 3, 8192)
            .unwrap()
            .len(),
        1
    );
    let updated = db
        .put("scope", &OWNER, doc("handbook", "fulfillment version two"))
        .unwrap();
    assert_ne!(updated.revision, first.revision);
    assert!(hits("scope", &other, "two").is_empty());
    assert!(hits("scope", &analyst(), "one").is_empty());
    assert_eq!(
        hits("scope", &analyst(), "two")[0].revision,
        updated.revision
    );
    assert_eq!(open().list("scope", &OWNER).unwrap(), vec![updated]);
    db.delete("scope", &OWNER, "handbook").unwrap();
    assert!(hits("scope", &OWNER, "two").is_empty());
    assert!(hits("scope", &analyst(), "two").is_empty());
}

#[test]
fn concurrent_writers_preserve_all_grants() {
    let root = tempfile::tempdir().unwrap();
    let db = KnowledgeIndex::new(root.path());
    std::thread::scope(|threads| {
        for id in ["one", "two", "three", "four"] {
            let db = db.clone();
            threads.spawn(move || db.put("scope", &OWNER, doc(id, "handbook")).unwrap());
        }
    });
    let hits = db
        .search("scope", &[analyst()], "handbook", 4, 4096)
        .unwrap();
    assert_eq!(
        hits.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
        ["four", "one", "three", "two"]
    );
}

#[cfg(unix)]
#[test]
fn refuses_symlinked_collections_and_locks() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let db = KnowledgeIndex::new(root.path());
    let store = || db.put("scope", &OWNER, doc("one", "handbook"));
    store().unwrap();
    let dir = fs::read_dir(root.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let lock = dir.join("catalog.json.lock");
    fs::remove_file(&lock).unwrap();
    symlink(target.path().join("missing"), lock).unwrap();
    assert!(store().is_err());
    fs::remove_dir_all(&dir).unwrap();
    symlink(target.path(), &dir).unwrap();
    assert!(store().is_err());
    assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
}

#[test]
fn expired_deleted_or_damaged_records_cannot_be_recalled() {
    let root = tempfile::tempdir().unwrap();
    let db = KnowledgeIndex::new(root.path());
    let mut input = doc("temporary", "disposable note");
    let expires = Timestamp::now()
        .checked_add(std::time::Duration::from_secs(1))
        .unwrap();
    input.expires_at = Some(expires);
    let info = db.put("scope", &OWNER, input).unwrap();
    let dir = fs::read_dir(root.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let path = dir.join(format!("{}.txt", info.revision));
    assert!(path.is_file());
    if let Ok(wait) = std::time::Duration::try_from(expires.duration_since(Timestamp::now())) {
        std::thread::sleep(wait);
    }
    assert!(
        db.search("scope", &[analyst()], "note", 1, 1024)
            .unwrap()
            .is_empty()
    );
    assert_eq!(db.purge_expired("scope", &OWNER).unwrap(), 1);
    assert!(!path.exists());
    let info = db
        .put("scope", &OWNER, doc("manual", "a public reference"))
        .unwrap();
    let body = dir.join(format!("{}.txt", info.revision));
    fs::write(&body, "a forged reference").unwrap();
    assert!(
        db.search("scope", &[analyst()], "reference", 1, 1024)
            .is_err()
    );
    db.delete("scope", &OWNER, "manual").unwrap();
    assert!(!body.exists());
    let manifest = dir.join("catalog.json");
    fs::write(&manifest, b"{}").unwrap();
    assert!(db.search("scope", &[OWNER], "reference", 1, 1024).is_err());
    assert!(db.put("scope", &OWNER, doc("manual", "restored")).is_err());
}
