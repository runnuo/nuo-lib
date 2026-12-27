//! A separate SQLite process represents the order system. It can lose
//! acknowledgements independently of the owner's journal.
use super::*;

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Reply {
    Applied { id: Uuid, order: Order },
    NotApplied { id: Uuid, order: Order },
    Unknown,
}

fn request(db: &Path, payload: Value) -> Result<Reply> {
    let script = std::env::current_exe()?.with_file_name("order_target.py");
    let mut cmd = Command::new("python3");
    read_reply(cmd.arg("-I").arg(script).arg(db), Some(payload), 4096)
}

pub fn fingerprint(id: Uuid, order: &Order) -> Result<Fingerprint> {
    Ok(Sha256::digest(serde_json::to_vec(&(id, order))?).into())
}

pub fn submit(db: &Path, id: Uuid, order: &Order) -> Result<Fingerprint> {
    match request(db, json!({"op":"submit","id":id,"order":order}))? {
        Reply::Applied {
            id: key,
            order: actual,
        } if key == id => fingerprint(key, &actual),
        _ => Err("unexpected order receipt".into()),
    }
}

pub fn lookup(db: &Path, id: Uuid, order: &Order) -> Result<Observation> {
    match request(db, json!({"op":"lookup","id":id}))? {
        Reply::Applied {
            id: key,
            order: actual,
        } if key == id => Ok(Observation::Applied(fingerprint(key, &actual)?)),
        Reply::NotApplied {
            id: key,
            order: actual,
        } if key == id && actual == *order => Ok(Observation::ConfirmedAbsent),
        Reply::Unknown => Ok(Observation::Unknown),
        _ => Err("unrelated order receipt".into()),
    }
}
