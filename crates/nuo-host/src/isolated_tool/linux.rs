use super::{Child, Path, UNAVAILABLE};
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::OpenOptionsExt,
    },
    process::Stdio,
};
use tokio::process::Command;

const MAX_IMAGE: u64 = 32 * 1024 * 1024;
const INVALID: &str = "expected a static Linux x86_64 ELF tool up to 32 MiB";

pub(super) fn image(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| INVALID)?;
    let metadata = file.metadata().map_err(|_| INVALID)?;
    if !metadata.is_file() || metadata.len() > MAX_IMAGE {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 != metadata.len() || static_elf(&bytes) != Some(true) {
        return Err(INVALID.into());
    }
    Ok(bytes)
}

// Read ELF64 fields without casting unaligned or attacker-controlled memory.
// Only program headers matter to the loader. Static PIE can have PT_DYNAMIC
// for its own relocations, but never a DT_NEEDED shared library.
fn static_elf(bytes: &[u8]) -> Option<bool> {
    let word = |offset| Some(u16::from_le_bytes(*bytes.get(offset..)?.first_chunk()?));
    let quad = |data: &[u8], offset| Some(u64::from_le_bytes(*data.get(offset..)?.first_chunk()?));
    if bytes.get(..7)? != b"\x7fELF\x02\x01\x01"
        || !matches!(word(16)?, libc::ET_EXEC | libc::ET_DYN)
        || word(18)? != libc::EM_X86_64
        || bytes.get(20..24)? != 1u32.to_le_bytes()
        || word(52)? != 64
        || word(54)? != 56
    {
        return None;
    }
    let entry = quad(bytes, 24)?;
    let table = quad(bytes, 32)? as usize;
    let size = usize::from(word(56)?) * 56;
    if table < 64 || size > 65536 {
        return None;
    }
    let mut runnable = false;
    for ph in bytes.get(table..)?.get(..size)?.as_chunks::<56>().0 {
        let kind = u32::from_le_bytes(*ph.first_chunk()?);
        let offset = quad(ph, 8)? as usize;
        let file_size = quad(ph, 32)?;
        let data = bytes.get(offset..)?.get(..file_size as usize)?;
        match kind {
            libc::PT_INTERP => return None,
            libc::PT_DYNAMIC => {
                let (tags, trailing) = data.as_chunks::<16>();
                if !trailing.is_empty() || tags.iter().any(|d| quad(d, 0) == Some(1)) {
                    return None;
                }
            }
            libc::PT_LOAD => {
                if file_size > quad(ph, 40)? {
                    return None;
                }
                let address = quad(ph, 16)?;
                runnable |= ph[4] & libc::PF_X as u8 != 0
                    && (address..address.checked_add(file_size)?).contains(&entry);
            }
            _ => {}
        }
    }
    Some(runnable)
}

pub(super) fn run(bytes: Vec<u8>) -> Result<Child, String> {
    let driver = ["/usr/bin/bwrap", "/bin/bwrap"]
        .into_iter()
        .map(Path::new)
        .find(|p| p.is_file());
    launch(&bytes, driver.ok_or(UNAVAILABLE)?).map_err(|_| UNAVAILABLE.into())
}

fn sealed(bytes: &[u8]) -> io::Result<File> {
    // SAFETY: fixed NUL-terminated name and valid memfd flags. Successful calls
    // produce a new descriptor, exclusively owned by the File below.
    let fd = unsafe {
        libc::memfd_create(
            c"nuo-tool".as_ptr(),
            libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fd is a fresh owned descriptor.
    let mut file = unsafe { File::from_raw_fd(fd) };
    if fd < 3 {
        return Err(io::Error::other(UNAVAILABLE));
    }
    file.write_all(bytes)?;
    file.rewind()?;
    let seals = libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
    // SAFETY: file still owns fd, F_ADD_SEALS takes an integer mask.
    if unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, seals) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

pub(super) fn launch(bytes: &[u8], driver: &Path) -> io::Result<Child> {
    let program = sealed(bytes)?;
    let rules = sealed(&filter())?;
    let fds = [program.as_raw_fd(), rules.as_raw_fd()];
    let mut command = Command::new(driver);
    command
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .args([
            "--die-with-parent",
            "--new-session",
            "--unshare-user",
            "--disable-userns",
            "--unshare-pid",
            "--as-pid-1",
            "--unshare-ipc",
            "--unshare-uts",
            "--unshare-net",
            "--cap-drop",
            "ALL",
            "--clearenv",
            "--perms",
            "0555",
            "--ro-bind-data",
            &fds[0].to_string(),
            "/tool",
            "--remount-ro",
            "/",
            "--seccomp",
            &fds[1].to_string(),
            "--chdir",
            "/",
            "--",
            "/tool",
        ]);
    // SAFETY: pre_exec runs only constant-time OS calls without heap allocation.
    // CLOEXEC keeps Rust's internal spawn-error pipe usable until the first exec.
    // Only bubblewrap receives the two sealed inputs. It consumes both before
    // starting the tool. No inherited non-stdio descriptor reaches the guest.
    unsafe {
        command.pre_exec(move || {
            if libc::syscall(
                libc::SYS_close_range,
                3u32,
                u32::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            ) < 0
                || libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0
            {
                return Err(io::Error::last_os_error());
            }
            for fd in fds {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            for (resource, max) in [
                (libc::RLIMIT_CORE, 0),
                (libc::RLIMIT_AS, 256 * 1024 * 1024),
                (libc::RLIMIT_CPU, 30),
            ] {
                let limit = libc::rlimit {
                    rlim_cur: max,
                    rlim_max: max,
                };
                if libc::setrlimit(resource, &limit) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    command.spawn()
}

// Linux classic BPF. Check seccomp_data.arch first. The x32 ABI shares this
// audit architecture but has distinct syscall numbers that never match below.
// execve is needed to enter the guest. The immutable root contains just /tool.
pub(super) fn filter() -> Vec<u8> {
    const LOAD: u32 = libc::BPF_LD | libc::BPF_W | libc::BPF_ABS;
    const EQUAL: u32 = libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K;
    const RETURN: u32 = libc::BPF_RET | libc::BPF_K;
    const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;
    let mut code = Vec::new();
    let mut instruction = |op: u32, yes: u8, no: u8, k: u32| {
        code.extend((op as u16).to_le_bytes());
        code.extend([yes, no]);
        code.extend(k.to_le_bytes());
    };
    instruction(LOAD, 0, 0, 4);
    instruction(EQUAL, 1, 0, AUDIT_ARCH_X86_64);
    instruction(RETURN, 0, 0, libc::SECCOMP_RET_KILL_PROCESS);
    instruction(LOAD, 0, 0, 0);
    for syscall in [
        libc::SYS_execve,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_read,
        libc::SYS_readv,
        libc::SYS_write,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_fstat,
        libc::SYS_poll,
        libc::SYS_ppoll,
        libc::SYS_brk,
        libc::SYS_mmap,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_mprotect,
        libc::SYS_madvise,
        libc::SYS_arch_prctl,
        libc::SYS_set_tid_address,
        libc::SYS_set_robust_list,
        libc::SYS_rseq,
        libc::SYS_futex,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_clock_gettime,
        libc::SYS_clock_nanosleep,
        libc::SYS_nanosleep,
        libc::SYS_getrandom,
    ] {
        instruction(EQUAL, 0, 1, syscall as u32);
        instruction(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW);
    }
    instruction(RETURN, 0, 0, libc::SECCOMP_RET_ERRNO | libc::EPERM as u32);
    code
}
