//! Cross-platform effect adapter exercised against an independent file target.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod artifact;
mod data;

use nuo_host::workflow::EffectJournal;
use nuo_protocol::workflow::{
    Timestamp,
    effect::{Approval, Intent, Observation, State},
};
use sha2::{Digest, Sha256};
use std::{fs, sync::Barrier};
use uuid::Uuid;

fn issue(journal: &EffectJournal, intent: &Intent, expected: [u8; 32]) {
    let now = Timestamp::now();
    let end = Timestamp::from_second(now.as_second() + 600).unwrap();
    journal
        .issue(&Approval::issue(intent.clone(), expected, now, end).unwrap())
        .unwrap();
}

#[test]
fn lost_acknowledgement_requires_target_evidence_without_redelivery() {
    let root = tempfile::tempdir().unwrap();
    let open = || EffectJournal::new(root.path().join("state"));
    let destination = root.path().join("external");
    let id = Uuid::new_v4();
    let payload = "private order details";
    let plan =
        |body: &str, version: u32| Intent::new(id, "alice", "publish", body, version).unwrap();
    let intent = plan(payload, 1);
    let expected: [u8; 32] = Sha256::digest(payload).into();
    issue(&open(), &intent, expected);
    let invalid = |_: Uuid| panic!("unexpected dispatch");
    assert!(
        open()
            .dispatch(&plan("different", 1), expected, invalid)
            .is_err()
    );
    assert!(
        open()
            .dispatch(&plan(payload, 2), expected, invalid)
            .is_err()
    );
    let failed = open().dispatch(&intent, expected, |key| {
        assert_eq!(key, id);
        assert_eq!(
            open().inspect(key).unwrap().state(),
            State::Uncertain { expected }
        );
        fs::write(&destination, payload).unwrap();
        Err("connection lost after acceptance".into())
    });
    assert!(failed.is_err());
    assert!(open().dispatch(&intent, expected, invalid).is_err());
    assert!(
        open()
            .reconcile(&plan("different", 1), |_| panic!())
            .is_err()
    );
    assert!(
        open()
            .reconcile(&intent, |_| Ok(Observation::Applied([0; 32])))
            .is_err()
    );
    let state = open()
        .reconcile(&intent, |_| {
            let stored = fs::read(&destination).unwrap();
            Ok(Observation::Applied(Sha256::digest(stored).into()))
        })
        .unwrap();
    assert_eq!(state, State::Applied { expected });
    assert!(open().dispatch(&intent, expected, invalid).is_err());
    assert_eq!(open().reconcile(&intent, |_| panic!()).unwrap(), state);
    let stored = fs::read_to_string(root.path().join("state").join(format!("{id}.json"))).unwrap();
    assert!(!stored.contains(payload));
}

#[test]
fn concurrent_dispatch_has_one_winner_and_revocation_is_final() {
    let dir = tempfile::tempdir().unwrap();
    let journal = EffectJournal::new(dir.path());
    let make = || Intent::new(Uuid::new_v4(), "owner", "post", "order", "v4").unwrap();
    let intent = make();
    issue(&journal, &intent, [7; 32]);
    let gate = Barrier::new(2);
    let call = || {
        gate.wait();
        journal.dispatch(&intent, [7; 32], |_| Ok([7; 32])).is_ok()
    };
    std::thread::scope(|s| {
        let first = s.spawn(call);
        let second = s.spawn(call);
        assert_ne!(first.join().unwrap(), second.join().unwrap());
    });
    let revoked = make();
    issue(&journal, &revoked, [7; 32]);
    journal.revoke(revoked.id()).unwrap();
    assert!(journal.dispatch(&revoked, [7; 32], |_| panic!()).is_err());
    let approval = Approval::issue(
        revoked.clone(),
        [7; 32],
        Timestamp::UNIX_EPOCH,
        Timestamp::from_second(1).unwrap(),
    )
    .unwrap();
    assert!(journal.issue(&approval).is_err());
    let path = dir.path().join(format!("{}.json", revoked.id()));
    fs::write(&path, "{}").unwrap();
    assert!(journal.dispatch(&revoked, [7; 32], |_| panic!()).is_err());
    assert!(journal.issue(&approval).is_err());
}

#[test]
fn remote_order_is_reconciled_by_key_after_the_peer_drops_its_reply() {
    use std::{
        io::{Read, Write},
        net::{Shutdown, TcpListener, TcpStream},
        time::Duration,
    };

    let directory = tempfile::tempdir().unwrap();
    let open = || EffectJournal::new(directory.path());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = listener.local_addr().unwrap();
    let id = Uuid::new_v4();
    let body = serde_json::json!({"item": "A1", "quantity": 7});
    let request = |target, policy| {
        Intent::new(id, "tenant/owner", "submit-order", (target, &body), policy).unwrap()
    };
    let intent = request(endpoint, "v1");
    let receipt = serde_json::json!({"id":id,"order":body});
    let expected: [u8; 32] = Sha256::digest(receipt.to_string()).into();
    issue(&open(), &intent, expected);

    // A loopback peer accepts one write, then only a read of that exact key.
    // It closes the first connection without acknowledging the committed order.
    let peer = std::thread::spawn(move || {
        let receive = || {
            let (mut conn, _) = listener.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let request: serde_json::Value = serde_json::from_reader(&mut conn).unwrap();
            (conn, request)
        };
        let (first, write) = receive();
        assert_eq!(write["submit"], id.to_string());
        let stored = serde_json::json!({"id":write["submit"],"order":write["order"]});
        drop(first);
        let (mut next, read) = receive();
        assert_eq!(read, serde_json::json!({"lookup": id}));
        next.write_all(stored.to_string().as_bytes()).unwrap();
    });
    let send = |message: serde_json::Value| -> Result<Vec<u8>, String> {
        let mut connection = TcpStream::connect_timeout(&endpoint, Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        connection
            .set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut connection, &message).map_err(|e| e.to_string())?;
        connection
            .shutdown(Shutdown::Write)
            .map_err(|e| e.to_string())?;
        let mut reply = Vec::new();
        connection
            .read_to_end(&mut reply)
            .map_err(|e| e.to_string())?;
        if reply.is_empty() {
            return Err("missing acknowledgement".into());
        }
        Ok(reply)
    };
    let failed = open().dispatch(&intent, expected, |key| {
        let result = send(serde_json::json!({"submit":key, "order":body}))?;
        Ok(Sha256::digest(result).into())
    });
    assert!(failed.unwrap_err().contains("missing acknowledgement"));
    assert!(open().dispatch(&intent, expected, |_| panic!()).is_err());
    let mut wrong = endpoint;
    wrong.set_port(0);
    assert!(
        open()
            .reconcile(&request(wrong, "v1"), |_| panic!())
            .is_err()
    );
    let state = open()
        .reconcile(&request(endpoint, "v2"), |key| {
            let receipt = send(serde_json::json!({"lookup":key}))?;
            Ok(Observation::Applied(Sha256::digest(receipt).into()))
        })
        .unwrap();
    assert_eq!(state, State::Applied { expected });
    peer.join().unwrap();
}

mod knowledge;
