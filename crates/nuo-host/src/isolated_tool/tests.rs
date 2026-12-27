use super::*;

fn executable() -> Vec<u8> {
    // One RX load segment covering the ELF and two program headers.
    let mut image = vec![0; 192];
    image[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    image[16] = 2;
    image[18] = 62;
    image[20] = 1;
    image[24] = 176;
    image[32] = 64;
    image[52] = 64;
    image[54] = 56;
    image[56] = 2;
    image[64] = 1;
    image[68] = 5;
    image[96] = 192;
    image[104] = 192;
    image
}

#[test]
fn only_static_x86_64_elf_is_accepted() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("tool");
    let original = executable();
    let check = |data: &[u8]| {
        std::fs::write(&path, data).unwrap();
        validate(&path)
    };
    assert_eq!(
        check(&original).is_ok(),
        cfg!(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_pointer_width = "64"
        ))
    );
    assert!(check(b"#!/bin/sh\n").is_err());
    for n in [0, 18, 63, 64, 120, 191] {
        assert!(check(&original[..n]).is_err());
    }
    for (index, value) in [
        (4, 1),
        (5, 2),
        (16, 1),
        (18, 3),
        (39, 255),
        (56, 0),
        (68, 4),
        (96, 193),
        (120, 3),
    ] {
        let mut image = original.clone();
        image[index] = value;
        assert!(check(&image).is_err(), "changed at {index}");
    }
    let mut dynamic = original;
    dynamic[120] = 2;
    dynamic[128] = 176;
    dynamic[152] = 16;
    dynamic[176] = 1;
    assert!(check(&dynamic).is_err());
}

#[tokio::test]
async fn missing_isolation_never_runs_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("tool");
    std::fs::write(&file, executable()).unwrap();
    #[cfg(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    {
        let unavailable = dir.path().join("missing-bwrap");
        assert!(linux::launch(&linux::image(&file).unwrap(), &unavailable).is_err());
        std::os::unix::fs::symlink(file, &unavailable).unwrap();
        assert!(spawn(&unavailable).is_err());
    }
    #[cfg(not(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    )))]
    assert_eq!(spawn(&file).unwrap_err(), UNAVAILABLE);
}

#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
#[test]
fn policy_denies_ambient_authority() {
    // Interpret the emitted classic BPF instructions themselves, including
    // both branch offsets. The process suite exercises the kernel separately.
    let policy = linux::filter();
    let verdict = |arch: u32, nr: libc::c_long| {
        let mut value = 0;
        let mut pc = 0;
        loop {
            let instruction = &policy[pc..pc + 8];
            let k = u32::from_le_bytes(instruction[4..].try_into().unwrap());
            match u16::from_le_bytes(instruction[..2].try_into().unwrap()) {
                0x20 => {
                    value = match k {
                        4 => arch,
                        0 => nr as u32,
                        _ => panic!("unexpected seccomp load"),
                    }
                }
                0x15 => pc += usize::from(instruction[if value == k { 2 } else { 3 }]) * 8,
                0x06 => return k,
                _ => panic!("unexpected filter instruction"),
            }
            pc += 8;
        }
    };
    let native = 0xc000_003e;
    assert_eq!(
        verdict(0x4000_0003, libc::SYS_write),
        libc::SECCOMP_RET_KILL_PROCESS
    );
    for nr in [
        libc::SYS_write,
        libc::SYS_read,
        libc::SYS_execve,
        libc::SYS_exit_group,
    ] {
        assert_eq!(verdict(native, nr), libc::SECCOMP_RET_ALLOW);
    }
    for nr in [
        libc::SYS_open,
        libc::SYS_openat,
        libc::SYS_openat2,
        libc::SYS_creat,
        libc::SYS_unlink,
        libc::SYS_clone,
        libc::SYS_clone3,
        libc::SYS_fork,
        libc::SYS_vfork,
        libc::SYS_execveat,
        libc::SYS_socket,
        libc::SYS_connect,
        libc::SYS_kill,
        libc::SYS_ptrace,
        libc::SYS_unshare,
        libc::SYS_mount,
        libc::SYS_io_uring_setup,
        libc::SYS_bpf,
        libc::SYS_read | 0x4000_0000,
        9999,
    ] {
        assert_eq!(
            verdict(native, nr),
            libc::SECCOMP_RET_ERRNO | libc::EPERM as u32
        );
    }
}
