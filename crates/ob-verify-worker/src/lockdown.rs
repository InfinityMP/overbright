//! The worker's own lockdown, applied before it reads a byte of the run. On Linux, with no root needed:
//!
//! 1. `no_new_privs` (also set by the server before the program starts): nothing it runs can gain privileges.
//! 2. **Landlock** (kernel 5.13+; network 6.7+; scopes 6.12+): files only readable, and only beneath the operator's
//!    data folder (`--data`); no TCP bind or connect; no abstract Unix socket or signal reaching outside.
//! 3. **seccomp**, an allowlist of system calls ([`allowlist`]): what reading files, memory, threads, clocks and the
//!    stdin/stdout pipes need. `socket`, `connect`, `execve`, `fork`, `ptrace`, `kill`, `ioctl` and every other call
//!    are refused with ENOSYS; `openat` only for reading; no new executable memory; `clone` only for threads.
//!
//! Elsewhere (macOS, the BSDs) only the server's resource limits hold; on Windows the job-object worker is #691.
//! The report says in words which layers were applied, so an operator sees a missing one in the log.
use std::path::PathBuf;

/// The layers applied, in words, and whether one was missing.
pub struct Applied {
    words: Vec<String>,
    missing: bool,
}

impl Applied {
    pub fn words(&self) -> Vec<String> {
        self.words.clone()
    }

    /// Every layer this system should have was applied.
    pub fn complete(&self) -> bool {
        !self.missing
    }
}

#[cfg(not(target_os = "linux"))]
pub fn lock_down(_read: &[PathBuf]) -> Applied {
    Applied { words: vec!["no kernel sandbox on this system: the server's resource limits only".into()], missing: true }
}

#[cfg(target_os = "linux")]
pub fn lock_down(read: &[PathBuf]) -> Applied {
    let mut words = Vec::new();
    let mut missing = false;
    // SAFETY: prctl with integer arguments only.
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        words.push(format!("no_new_privs: failed ({})", std::io::Error::last_os_error()));
        missing = true;
    }
    match landlock(read) {
        Ok(w) => words.push(w),
        Err(w) => {
            words.push(w);
            missing = true;
        }
    }
    match seccomp() {
        Ok(()) => words.push("seccomp: system-call allowlist".into()),
        Err(e) => {
            words.push(format!("seccomp: not applied ({e})"));
            missing = true;
        }
    }
    Applied { words, missing }
}

#[cfg(target_os = "linux")]
fn landlock(read: &[PathBuf]) -> Result<String, String> {
    use landlock::{
        ABI, Access, AccessFs, AccessNet, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus, Scope,
        path_beneath_rules,
    };
    let abi = ABI::V6;
    let status = Ruleset::default()
        .handle_access(AccessFs::from_all(abi))
        .and_then(|r| r.handle_access(AccessNet::from_all(abi)))
        .and_then(|r| r.scope(Scope::from_all(abi)))
        .and_then(|r| r.create())
        .and_then(|r| r.add_rules(path_beneath_rules(read, AccessFs::from_read(abi))))
        .and_then(|r| r.restrict_self())
        .map_err(|e| format!("landlock: not applied ({e})"))?;
    match status.ruleset {
        RulesetStatus::FullyEnforced => Ok("landlock: files read-only beneath the data folder, no network".into()),
        RulesetStatus::PartiallyEnforced => {
            Err("landlock: only partly enforced (an older kernel: network or scope rules missing)".into())
        }
        RulesetStatus::NotEnforced => Err("landlock: not available on this kernel".into()),
    }
}

/// The system calls the worker may make after its lockdown: everything else answers ENOSYS (so the C library's own
/// fallbacks, e.g. clone3 → clone, still work). Argument checks: `openat`/`open` only without a write mode, create,
/// truncate or append; `mmap`/`mprotect` never executable; `clone` only with CLONE_THREAD (threads, never a new
/// process); `tgkill` only on this process (abort); `prlimit64` only to read a limit.
#[cfg(target_os = "linux")]
fn allowlist() -> Result<std::collections::BTreeMap<i64, Vec<seccompiler::SeccompRule>>, String> {
    use seccompiler::{SeccompCmpArgLen as Len, SeccompCmpOp as Op, SeccompCondition as Cond, SeccompRule as Rule};
    let e = |e: seccompiler::BackendError| e.to_string();
    let masked_zero = |arg: u8, mask: u64| -> Result<Vec<Rule>, String> {
        Ok(vec![Rule::new(vec![Cond::new(arg, Len::Dword, Op::MaskedEq(mask), 0).map_err(e)?]).map_err(e)?])
    };
    let write_flags = (libc::O_ACCMODE | libc::O_CREAT | libc::O_TRUNC | libc::O_APPEND) as u64;
    let exec = libc::PROT_EXEC as u64;
    let thread = libc::CLONE_THREAD as u64;
    // SAFETY: getpid has no arguments and cannot fail.
    let pid = unsafe { libc::getpid() } as u64;

    let mut rules = std::collections::BTreeMap::new();
    for nr in [
        libc::SYS_read,
        libc::SYS_readv,
        libc::SYS_pread64,
        libc::SYS_write,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_lseek,
        libc::SYS_fstat,
        libc::SYS_newfstatat,
        libc::SYS_statx,
        libc::SYS_getdents64,
        libc::SYS_readlinkat,
        libc::SYS_faccessat,
        libc::SYS_faccessat2,
        libc::SYS_getcwd,
        libc::SYS_fcntl,
        libc::SYS_brk,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_futex,
        libc::SYS_set_robust_list,
        libc::SYS_rseq,
        libc::SYS_sigaltstack,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sched_yield,
        libc::SYS_sched_getaffinity,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_clock_gettime,
        libc::SYS_clock_getres,
        libc::SYS_gettimeofday,
        libc::SYS_clock_nanosleep,
        libc::SYS_nanosleep,
        libc::SYS_getrandom,
    ] {
        rules.insert(nr, vec![]);
    }
    #[cfg(target_arch = "x86_64")]
    for nr in [libc::SYS_stat, libc::SYS_lstat, libc::SYS_access, libc::SYS_readlink, libc::SYS_getrlimit] {
        rules.insert(nr, vec![]);
    }
    rules.insert(libc::SYS_openat, masked_zero(2, write_flags)?);
    #[cfg(target_arch = "x86_64")]
    rules.insert(libc::SYS_open, masked_zero(1, write_flags)?);
    rules.insert(libc::SYS_mmap, masked_zero(2, exec)?);
    rules.insert(libc::SYS_mprotect, masked_zero(2, exec)?);
    rules.insert(
        libc::SYS_clone,
        vec![Rule::new(vec![Cond::new(0, Len::Qword, Op::MaskedEq(thread), thread).map_err(e)?]).map_err(e)?],
    );
    rules
        .insert(libc::SYS_tgkill, vec![Rule::new(vec![Cond::new(0, Len::Dword, Op::Eq, pid).map_err(e)?]).map_err(e)?]);
    rules.insert(
        libc::SYS_prlimit64,
        vec![Rule::new(vec![Cond::new(2, Len::Qword, Op::Eq, 0).map_err(e)?]).map_err(e)?],
    );
    Ok(rules)
}

#[cfg(target_os = "linux")]
fn seccomp() -> Result<(), String> {
    use seccompiler::{BpfProgram, SeccompAction, SeccompFilter, TargetArch};
    let arch = TargetArch::try_from(std::env::consts::ARCH).map_err(|e| e.to_string())?;
    let filter =
        SeccompFilter::new(allowlist()?, SeccompAction::Errno(libc::ENOSYS as u32), SeccompAction::Allow, arch)
            .map_err(|e| e.to_string())?;
    let prog: BpfProgram = filter.try_into().map_err(|e: seccompiler::BackendError| e.to_string())?;
    seccompiler::apply_filter_all_threads(&prog).map_err(|e| e.to_string())
}
