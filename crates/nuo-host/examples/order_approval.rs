//! Trusted local-owner example. Build with examples/business/stage.py and
//! run separately from the workflow. The only destination is the demo DB.
use nuo_host::{fsutil, secure_file, workflow::EffectJournal};
use nuo_protocol::workflow::{
    Timestamp,
    effect::{Approval, Fingerprint, Intent, Observation, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};
use uuid::Uuid;

#[path = "order_approval/source.rs"]
mod source;
#[path = "order_approval/target.rs"]
mod target;
use source::{Draft, Order};

type Error = Box<dyn std::error::Error>;
type Result<T> = std::result::Result<T, Error>;

// Owner IPC and target lookups run while the order reference can be locked.
// Bound both the wait and the output, including children that never send EOF.
fn read_reply<T: serde::de::DeserializeOwned>(
    cmd: &mut Command,
    payload: Option<Value>,
    limit: u64,
) -> Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let stdin = if payload.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            };
            cmd.stdin(stdin).stdout(Stdio::piped()).kill_on_drop(true);
            let (mut child, _tree) = nuo_host::process::spawn_owned(cmd)?;
            let exchange = async {
                // Keep the request pipe open until the peer exits. In hold-ack
                // mode it uses EOF to detect an adapter crash after commit.
                let mut input = child.stdin.take();
                if let Some(request) = payload {
                    let pipe = input.as_mut().ok_or("missing order request pipe")?;
                    pipe.write_all(format!("{request}\n").as_bytes()).await?;
                }
                let mut bytes = Vec::new();
                child
                    .stdout
                    .take()
                    .ok_or("missing order reply pipe")?
                    .take(limit + 1)
                    .read_to_end(&mut bytes)
                    .await?;
                if bytes.len() as u64 > limit {
                    return Err("oversized order reply".into());
                }
                if !child.wait().await?.success() {
                    return Err("order subprocess failed".into());
                }
                Ok(serde_json::from_slice(&bytes)?)
            };
            tokio::time::timeout(Duration::from_secs(10), exchange)
                .await
                .map_err(|_| "order subprocess timed out")?
        })
}

struct Desk {
    root: PathBuf,
    db: PathBuf,
    journal: EffectJournal,
}

fn load<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&secure_file::read_private(path)?)?)
}

fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    fsutil::atomic_write_json(path, value)?;
    fsutil::sync_parent(path)?;
    Ok(())
}

impl Desk {
    fn open() -> Result<Self> {
        let root = nuo_host::paths::get().data_dir.join("order-demo");
        secure_file::create_private_parent(&root.join("orders.sqlite3"))?;
        fsutil::sync_parent(&root)?;
        let root = root.canonicalize()?;
        Ok(Self {
            db: root.join("orders.sqlite3"),
            journal: EffectJournal::new(root.join("approvals")),
            root,
        })
    }

    fn intent(&self, id: Uuid, draft: &Draft, policy: &str) -> std::result::Result<Intent, String> {
        // Reconciliation checks the stable request even after a policy change.
        // Keep the original destination and revision in that request.
        Intent::new(
            id,
            "local-owner",
            "submit-demo-order-v1",
            (&self.db, draft),
            policy,
        )
    }

    fn draft_path(&self, id: Uuid) -> PathBuf {
        self.root.join(format!("draft-{id}.json"))
    }

    fn index(&self, order: &Order) -> Result<(PathBuf, fsutil::FileLock)> {
        order.validate()?;
        let path = self.root.join(format!("{}.json", order.reference));
        let lock = fsutil::FileLock::acquire(&path)?;
        Ok((path, lock))
    }

    fn preview(&self, plan: &str, pin: &str) -> Result<Value> {
        let (draft, policy) = source::current(plan, pin)?;
        let (index, _lock) = self.index(&draft.order)?;
        // One open decision per business reference, even across processes.
        // Repeated previews cannot bypass an uncertain claim with a new UUID.
        if index.try_exists()? {
            let id: Uuid = load(&index)?;
            let prior = self.journal.inspect(id)?;
            match prior.state() {
                State::Pending { .. } => {
                    let intent = self.intent(id, &draft, &policy)?;
                    prior
                        .check_claim(
                            &intent,
                            Timestamp::now(),
                            target::fingerprint(id, &draft.order)?,
                        )
                        .map_err(|error| format!("review existing approval {id}: {error}"))?;
                    return self.status(id, &draft);
                }
                State::Uncertain { .. } => return Err(format!("reconcile {id} first").into()),
                State::Applied { .. } => return Err(format!("already applied as {id}").into()),
                State::Revoked | State::NotApplied => {}
            }
        }
        let id = Uuid::new_v4();
        let now = Timestamp::now();
        let approval = Approval::issue(
            self.intent(id, &draft, &policy)?,
            target::fingerprint(id, &draft.order)?,
            now,
            Timestamp::from_second(now.as_second() + 900)?,
        )?;
        self.journal.issue(&approval)?;
        // Publish the reference last. Unpublished UUIDs cannot dispatch.
        save(&self.draft_path(id), &draft)?;
        save(&index, &id)?;
        self.status(id, &draft)
    }

    fn status(&self, id: Uuid, draft: &Draft) -> Result<Value> {
        let approval = self.journal.inspect(id)?;
        if !approval.same_request(&self.intent(id, draft, "")?) {
            return Err("draft does not match the original approval".into());
        }
        let state = match approval.state() {
            State::Pending { .. } => "pending",
            State::Revoked => "revoked",
            State::Uncertain { .. } => "uncertain",
            State::Applied { .. } => "applied",
            State::NotApplied => "not_applied",
        };
        Ok(
            json!({"id":id,"state":state,"expires_at":approval.expires_at(),
            "operation":"submit-demo-order-v1","target":self.db,"order":draft.order,
            "plan":draft.plan,"session":draft.session,"revision":draft.revision,
            "attempt":draft.attempt,"finished":draft.finished}),
        )
    }

    fn operate(&self, op: &str, token: &str) -> Result<Value> {
        let id = Uuid::parse_str(token)?;
        if id.is_nil() || id.to_string() != token {
            return Err("invalid approval ID".into());
        }
        let draft: Draft = load(&self.draft_path(id))?;
        let (index, _lock) = self.index(&draft.order)?;
        let status = self.status(id, &draft)?;
        if op == "status" {
            return Ok(status);
        }
        if load::<Uuid>(&index)? != id {
            return Err("superseded order approval".into());
        }
        match op {
            "apply" => {
                if status["state"] != "pending" {
                    return Err("only a pending order can be submitted".into());
                }
                let (live, policy) = source::current(&draft.plan, &draft.revision)?;
                if live != draft {
                    return Err("order draft changed after preview".into());
                }
                let intent = self.intent(id, &live, &policy)?;
                let expected = target::fingerprint(id, &live.order)?;
                self.journal.dispatch(&intent, expected, |key| {
                    target::submit(&self.db, key, &live.order).map_err(|e| e.to_string())
                })?;
            }
            "reconcile" => {
                self.journal
                    .reconcile(&self.intent(id, &draft, "")?, |key| {
                        target::lookup(&self.db, key, &draft.order).map_err(|e| e.to_string())
                    })?;
            }
            "revoke" => self.journal.revoke(id)?,
            _ => return Err("unknown operation".into()),
        }
        self.status(id, &draft)
    }
}

fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [op, plan, digest] if op == "preview" => Desk::open()?.preview(plan, digest)?,
        [op, id] if matches!(op.as_str(), "status" | "revoke" | "apply" | "reconcile") => {
            Desk::open()?.operate(op, id)?
        }
        _ => {
            return Err(
                "expected preview PLAN DIGEST or (status|revoke|apply|reconcile) ID".into(),
            );
        }
    };
    println!("{result}");
    Ok(())
}
