//! Cross-process storage for one-shot effect approvals. Use a dedicated,
//! host-owned directory. A lock is held per operation, never across unrelated
//! effects. Call on a blocking worker with a bounded target adapter.
use crate::{fsutil, secure_file};
use nuo_protocol::workflow::{
    Timestamp,
    effect::{Approval, Fingerprint, Intent, Observation, State},
};
use std::path::PathBuf;
use uuid::Uuid;

pub struct EffectJournal {
    directory: PathBuf,
}

impl EffectJournal {
    /// Keep operation IDs in a durable namespace, outside guest control.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    fn path(&self, id: Uuid) -> PathBuf {
        self.directory.join(format!("{id}.json"))
    }

    fn lock(&self, id: Uuid) -> Result<fsutil::FileLock, String> {
        let path = self.path(id);
        secure_file::create_private_parent(&path).map_err(|e| e.to_string())?;
        fsutil::FileLock::acquire(&path).map_err(|e| e.to_string())
    }

    fn save(&self, record: &Approval) -> Result<(), String> {
        let path = self.path(record.id());
        fsutil::atomic_write_json(&path, record)?;
        fsutil::sync_parent(&path).map_err(|e| e.to_string())
    }

    /// Never replace a previous claim, even when its approval has expired.
    pub fn issue(&self, record: &Approval) -> Result<(), String> {
        let id = record.id();
        record.validate(id)?;
        let _lock = self.lock(id)?;
        // Include the newly created journal directory in the durability boundary.
        fsutil::sync_parent(&self.directory).map_err(|e| e.to_string())?;
        if !matches!(record.state(), State::Pending { .. }) {
            return Err("effect approval is not pending".into());
        }
        match std::fs::symlink_metadata(self.path(id)) {
            Ok(_) => return Err("effect ID already used".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        self.save(record)
    }

    /// Atomic replacement provides a snapshot without waiting for dispatch.
    pub fn inspect(&self, id: Uuid) -> Result<Approval, String> {
        let bytes = secure_file::read_private(&self.path(id))
            .map_err(|e| format!("cannot read effect approval: {e}"))?;
        let record: Approval = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        record.validate(id)?;
        Ok(record)
    }

    pub fn revoke(&self, id: Uuid) -> Result<(), String> {
        let _lock = self.lock(id)?;
        let mut record = self.inspect(id)?;
        record.revoke()?;
        self.save(&record)
    }

    /// The adapter must use the supplied idempotency key, perform no automatic
    /// retries, and return evidence of the actual outcome. Failure leaves the
    /// durable claim uncertain, including a crash after the target accepted it.
    pub fn dispatch(
        &self,
        intent: &Intent,
        expected: Fingerprint,
        apply: impl FnOnce(Uuid) -> Result<Fingerprint, String>,
    ) -> Result<(), String> {
        let id = intent.id();
        let _lock = self.lock(id)?;
        let mut record = self.inspect(id)?;
        record.claim(intent, Timestamp::now(), expected)?;
        self.save(&record)?;
        let complete = || {
            record.reconcile(Observation::Applied(apply(id)?))?;
            self.save(&record)
        };
        complete().map_err(|e| format!("effect {id} requires reconciliation: {e}"))
    }

    /// Only trusted target observations settle a previous dispatch. Reconciliation
    /// never invokes the write adapter or returns the operation to pending.
    pub fn reconcile(
        &self,
        intent: &Intent,
        observe: impl FnOnce(Uuid) -> Result<Observation, String>,
    ) -> Result<State, String> {
        let id = intent.id();
        let _lock = self.lock(id)?;
        let mut record = self.inspect(id)?;
        if !record.same_request(intent) {
            return Err("effect request does not match the original approval".into());
        }
        if matches!(record.state(), State::Uncertain { .. }) {
            record.reconcile(observe(id)?)?;
            self.save(&record)?;
        }
        Ok(record.state())
    }
}
