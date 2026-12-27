//! Exercise the same edit and WebAssembly verifier used by the stdio example.
#![allow(clippy::unwrap_used)]

#[path = "../examples/checked_edit/change.rs"]
mod change;
#[path = "../examples/checked_edit/verify.rs"]
mod verify;

use change::{Outcome, apply, digest, target};
use std::{fs, path::Path};
use verify::{MAX_SOURCE_BYTES, verify};

const SOURCE: &str = include_str!("../../../examples/coding/math.wat");

#[test]
fn verified_edits_restore_failures_and_preserve_conflicts() {
    let workspace = tempfile::tempdir().unwrap();
    let path = target(workspace.path(), "math.wat").unwrap();
    let original = format!("{SOURCE};; local edits must survive rollback\r\n");
    fs::write(&path, &original).unwrap();
    let version = digest(&original);
    let failed = apply(&path, &version, "i32.sub", "i32.mul", |written| {
        assert_eq!(written, original.replace("i32.sub", "i32.mul"));
        assert_eq!(fs::read(&path).unwrap(), written.as_bytes());
        verify(written)
    });
    assert_eq!(
        failed,
        Ok(Outcome::RolledBack(
            "add(2, 3) returned 6, expected 5".into()
        ))
    );
    assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
    assert_eq!(
        apply(&path, &version, "i32.sub", "(", verify),
        Ok(Outcome::RolledBack("invalid WebAssembly text".into()))
    );
    assert_eq!(fs::read(&path).unwrap(), original.as_bytes());

    let fixed = original.replace("i32.sub", "i32.add");
    let passed = apply(&path, &version, "i32.sub", "i32.add", verify);
    assert_eq!(passed, Ok(Outcome::Applied(digest(&fixed))));
    assert_eq!(fs::read(&path).unwrap(), fixed.as_bytes());
    assert_eq!(verify(&change::read(&path).unwrap()), Ok(()));

    // Another writer can win during either a failing or a passing test run.
    for (replacement, reason) in [
        ("i32.mul", "rollback not completed"),
        ("i32.add", "file changed during tests"),
    ] {
        fs::write(&path, &original).unwrap();
        let conflict = apply(&path, &version, "i32.sub", replacement, |written| {
            let result = verify(written);
            fs::write(&path, ";; another writer\n").unwrap();
            result
        });
        assert!(conflict.unwrap_err().contains(reason));
        assert_eq!(fs::read(&path).unwrap(), b";; another writer\n");
    }
    assert_eq!(fs::read_dir(workspace.path()).unwrap().count(), 1);
}

fn rejected_before_tests(path: &Path, version: &str, old: &str, new: &str) {
    let mut ran = false;
    let result = apply(path, version, old, new, |_| {
        ran = true;
        Ok(())
    });
    assert!(result.is_err(), "unexpectedly accepted {path:?}");
    assert!(!ran);
}

#[test]
fn edits_require_one_existing_versioned_workspace_source() {
    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path();
    let path = target(root, "math.wat").unwrap();
    assert_eq!(path, root.join("math.wat"));
    assert!(target(Path::new("."), "math.wat").is_err());
    for name in [
        "../other.wat",
        "nested/math.wat",
        r"..\other.wat",
        "/tmp/math.wat",
        "C:math.wat",
        ".hidden.wat",
        "math.rs",
        "math.wat\0.wat",
    ] {
        assert!(target(root, name).is_err(), "{name:?}");
    }

    let version = digest(SOURCE);
    rejected_before_tests(&path, &version, "i32.sub", "i32.add");
    assert!(!path.exists());
    fs::write(&path, SOURCE).unwrap();
    rejected_before_tests(&path, &digest("previous version"), "i32.sub", "i32.add");
    rejected_before_tests(&path, "invalid digest", "i32.sub", "i32.add");
    for old in ["", "i32.div_s", "i32"] {
        rejected_before_tests(&path, &version, old, "i32.add");
    }
    rejected_before_tests(&path, &version, "i32.sub", "i32.sub");
    rejected_before_tests(&path, &version, "i32.sub", &"x".repeat(MAX_SOURCE_BYTES));
    assert_eq!(fs::read(&path).unwrap(), SOURCE.as_bytes());

    let at_limit = format!("{SOURCE}{}", " ".repeat(MAX_SOURCE_BYTES - SOURCE.len()));
    fs::write(&path, &at_limit).unwrap();
    assert_eq!(change::read(&path).unwrap(), at_limit);
    let oversized = at_limit + " ";
    fs::write(&path, &oversized).unwrap();
    rejected_before_tests(&path, &digest(&oversized), "i32.sub", "i32.add");
    assert_eq!(fs::read(&path).unwrap(), oversized.as_bytes());
    fs::write(&path, [0xff]).unwrap();
    assert!(change::read(&path).is_err());
    assert!(change::read(root).is_err());

    #[cfg(unix)]
    {
        let other = tempfile::tempdir().unwrap();
        let outside = other.path().join("other.wat");
        fs::write(&outside, SOURCE).unwrap();
        let symlink = root.join("symlink.wat");
        std::os::unix::fs::symlink(&outside, &symlink).unwrap();
        assert!(change::read(&symlink).is_err());
        rejected_before_tests(&symlink, &version, "i32.sub", "i32.add");
        let hardlink = root.join("hardlink.wat");
        fs::hard_link(&outside, &hardlink).unwrap();
        assert!(change::read(&hardlink).is_err());
        rejected_before_tests(&hardlink, &version, "i32.sub", "i32.add");
        assert_eq!(fs::read(outside).unwrap(), SOURCE.as_bytes());
    }
}
