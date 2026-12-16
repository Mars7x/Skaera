//! How a decode worker locks itself down before it reads any picture.
//! `docs/sandboxing.md` explains each step and the threat model.
//!
//! In order: check it's the only thread (every step below applies only to
//! the thread that takes it), close every file descriptor but its socket,
//! set `no_new_privs`, take away all filesystem access with Landlock (best
//! effort: older kernels lack it), cap its memory and file sizes with
//! rlimits, then install a seccomp allowlist. The allowlist is last, as the
//! steps before it need system calls it forbids.

use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule,
};
use std::collections::BTreeMap;

/// How far the worker got with Landlock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Landlock {
    /// Restricted, with this ABI version's rights.
    Applied(u32),
    /// Not available (the errno: `ENOSYS` without Landlock in the kernel,
    /// `EOPNOTSUPP` with it turned off).
    Unavailable(i32),
}

/// Locks the calling process down. `memory` is how many bytes the decoders
/// may map on top of what's mapped now (the program, its libraries and the
/// fonts loaded for SVG text).
pub(super) fn confine(memory: u64) -> Result<Landlock, String> {
    only_thread()?;
    let mapped = mapped_bytes().ok_or("can't read /proc/self/statm")?;
    close_all_but_socket()?;
    no_new_privs()?;
    let landlock = landlock();
    limit_resources(mapped.saturating_add(memory), memory)?;
    seccomp()?;
    Ok(landlock)
}

/// Fails unless this is the process's only thread: no_new_privs, Landlock
/// and seccomp all apply to the calling thread alone.
fn only_thread() -> Result<(), String> {
    let threads = std::fs::read_dir("/proc/self/task")
        .map_err(|error| format!("can't count threads: {error}"))?
        .count();
    if threads == 1 {
        Ok(())
    } else {
        Err(format!(
            "{threads} threads before sandboxing (something started one before `dispatch()`)"
        ))
    }
}

/// The bytes mapped into the process now.
fn mapped_bytes() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().next()?.parse().ok()?;
    // SAFETY: sysconf has no preconditions.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    Some(pages * page.max(4096) as u64)
}

/// Closes every file descriptor but 0, the socket to the app.
fn close_all_but_socket() -> Result<(), String> {
    // SAFETY: closes descriptors 1 and up. Nothing in the worker owns one
    // at this point (it has only just started, single-threaded), so no
    // Rust value is left holding a closed descriptor.
    let closed = unsafe { libc::syscall(libc::SYS_close_range, 1u32, u32::MAX, 0u32) };
    if closed == 0 {
        Ok(())
    } else {
        Err(format!("close_range: {}", std::io::Error::last_os_error()))
    }
}

fn no_new_privs() -> Result<(), String> {
    // SAFETY: prctl with integer arguments only.
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } == 0 {
        Ok(())
    } else {
        Err(format!("no_new_privs: {}", std::io::Error::last_os_error()))
    }
}

/// Landlock's ruleset attributes (`struct landlock_ruleset_attr`).
#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

const LANDLOCK_CREATE_RULESET_VERSION: libc::c_uint = 1;

/// Every filesystem right Landlock's ABI `abi` knows, handled and given to
/// nothing: no file can be opened, made, removed or run.
fn landlock_fs_rights(abi: u32) -> u64 {
    // ABI 1: execute, write, read, read a folder, remove a folder or file,
    // make a character device, folder, file, socket, FIFO, block device or
    // symbolic link.
    let mut rights = (1u64 << 13) - 1;
    if abi >= 2 {
        rights |= 1 << 13; // REFER: link or rename across folders
    }
    if abi >= 3 {
        rights |= 1 << 14; // TRUNCATE
    }
    if abi >= 5 {
        rights |= 1 << 15; // IOCTL_DEV
    }
    rights
}

/// Applies Landlock with no access to anything, as far as the kernel's
/// version allows: the filesystem from ABI 1, TCP binding and connecting
/// from 4, abstract Unix sockets and signals to processes outside the
/// sandbox from 6. Best effort: a kernel without Landlock still has
/// seccomp's allowlist, which forbids opening files at all.
pub(super) fn landlock() -> Landlock {
    // SAFETY: the version query takes no attributes.
    let abi = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<RulesetAttr>(),
            0usize,
            LANDLOCK_CREATE_RULESET_VERSION,
        )
    };
    if abi < 1 {
        return Landlock::Unavailable(errno());
    }
    let abi = abi as u32;
    let attr = RulesetAttr {
        handled_access_fs: landlock_fs_rights(abi),
        handled_access_net: if abi >= 4 { 0b11 } else { 0 },
        scoped: if abi >= 6 { 0b11 } else { 0 },
    };
    // Older kernels refuse fields they don't know, so only those of this
    // ABI are passed.
    let size = match abi {
        1..=3 => 8,
        4..=5 => 16,
        _ => std::mem::size_of::<RulesetAttr>(),
    };
    // SAFETY: `attr` outlives the call, and `size` is at most its size.
    let ruleset = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &attr as *const RulesetAttr,
            size,
            0u32,
        )
    };
    if ruleset < 0 {
        return Landlock::Unavailable(errno());
    }
    let ruleset = ruleset as libc::c_int;
    // SAFETY: `ruleset` is the descriptor just made; it's closed once
    // applied, as the restriction outlives it.
    let restricted = unsafe { libc::syscall(libc::SYS_landlock_restrict_self, ruleset, 0u32) };
    let result = if restricted == 0 {
        Landlock::Applied(abi)
    } else {
        Landlock::Unavailable(errno())
    };
    // SAFETY: closing the descriptor made above, once.
    unsafe { libc::close(ruleset) };
    result
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// The most descriptors a worker may hold (`RLIMIT_NOFILE`), or its hard
/// limit if that's lower. It needs three at once (its socket, a picture's
/// memfd, the pixels' memfd), but the limit is also what Linux holds a
/// sender to in descriptors in flight over Unix sockets, counted across
/// all of its user's processes (`too_many_unix_fds`). A desktop always has
/// some in flight (about 280 on the machine this was found on), and at 4
/// every reply's `sendmsg` failed with `ETOOMANYREFS`. 4096 is four times
/// the usual soft limit an app itself sends descriptors under. The
/// allowlist forbids every call that makes a descriptor but
/// `memfd_create`, so the higher limit opens nothing new.
const MAX_DESCRIPTORS: u64 = 4096;

/// [`MAX_DESCRIPTORS`], or the hard limit the worker was started with if
/// that's lower (it can't be raised).
fn descriptor_limit() -> u64 {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid rlimit to write for the call's duration.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return MAX_DESCRIPTORS;
    }
    MAX_DESCRIPTORS.min(limit.rlim_max)
}

/// Caps what the worker can take: `address_space` bytes mapped in all,
/// no file (or memfd) bigger than `file_size`, no core dumps, and at most
/// [`MAX_DESCRIPTORS`] descriptors.
///
/// Memfds aren't counted in `RLIMIT_AS`, only each held to `file_size`,
/// so a worker taken over could hold that many times the memory limit in
/// them: memory it can only waste, not use to reach anything.
///
/// There's no CPU-time limit: a worker lives for many pictures, so its
/// total would only grow. The app instead kills a worker that takes too
/// long over one picture.
fn limit_resources(address_space: u64, file_size: u64) -> Result<(), String> {
    for (resource, limit) in [
        (libc::RLIMIT_AS, address_space),
        (libc::RLIMIT_FSIZE, file_size),
        (libc::RLIMIT_CORE, 0),
        (libc::RLIMIT_NOFILE, descriptor_limit()),
        (libc::RLIMIT_MEMLOCK, 0),
    ] {
        let limit = libc::rlimit {
            rlim_cur: limit,
            rlim_max: limit,
        };
        // SAFETY: `limit` is a valid rlimit for the call's duration.
        if unsafe { libc::setrlimit(resource, &limit) } != 0 {
            return Err(format!(
                "setrlimit({resource}): {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

/// The system calls a worker may make. Everything else fails with `EPERM`
/// (rather than killing the worker), so a decoder that probes for
/// something optional (the CPU count, say) carries on without it; a
/// worker that has been taken over gains nothing from the error.
fn allowed() -> Result<BTreeMap<i64, Vec<SeccompRule>>, seccompiler::BackendError> {
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = [
        // Reading and writing the descriptors it has: its socket and
        // memfds. It has no others, and can't open any.
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_close,
        // Making the memfd pixels go back in, and sizing it.
        libc::SYS_memfd_create,
        libc::SYS_ftruncate,
        // Memory.
        libc::SYS_brk,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        // Waiting a while for the next request, before giving freed memory
        // back to the system.
        libc::SYS_ppoll,
        // Locks, time and randomness (for hash maps).
        libc::SYS_futex,
        libc::SYS_clock_gettime,
        libc::SYS_clock_nanosleep,
        libc::SYS_sched_yield,
        libc::SYS_getrandom,
        // Returning from a signal handler (Rust's stack overflow handler
        // runs on an alternate stack), and stopping.
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_restart_syscall,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ]
    .into_iter()
    .map(|call| (call, Vec::new()))
    .collect();

    let condition = |arg, op, value| SeccompCondition::new(arg, SeccompCmpArgLen::Dword, op, value);
    // Messages only on its socket, descriptor 0.
    for call in [libc::SYS_recvmsg, libc::SYS_sendmsg] {
        rules.insert(
            call,
            vec![SeccompRule::new(vec![condition(0, SeccompCmpOp::Eq, 0)?])?],
        );
    }
    // Memory that can be read and written, never run: nothing a decoder
    // is tricked into writing can become code.
    let not_executable = SeccompCmpOp::MaskedEq(libc::PROT_EXEC as u64);
    for call in [libc::SYS_mmap, libc::SYS_mprotect] {
        rules.insert(
            call,
            vec![SeccompRule::new(vec![condition(
                2,
                not_executable.clone(),
                0,
            )?])?],
        );
    }
    // fcntl only to seal a memfd and read its seals, and to read a
    // descriptor's flags (F_GETFD: whether it's close-on-exec), which
    // libraries use to check a descriptor is open (Rust's own, built with
    // debug assertions, before closing one). Nothing that changes one.
    rules.insert(
        libc::SYS_fcntl,
        [libc::F_ADD_SEALS, libc::F_GET_SEALS, libc::F_GETFD]
            .into_iter()
            .map(|command| {
                SeccompRule::new(vec![condition(1, SeccompCmpOp::Eq, command as u64)?])
            })
            .collect::<Result<_, _>>()?,
    );
    Ok(rules)
}

fn seccomp() -> Result<(), String> {
    let error = |error: &dyn std::fmt::Display| format!("seccomp: {error}");
    let arch = std::env::consts::ARCH
        .try_into()
        .map_err(|e: seccompiler::BackendError| error(&e))?;
    let filter = SeccompFilter::new(
        allowed().map_err(|e| error(&e))?,
        SeccompAction::Errno(libc::EPERM as u32),
        SeccompAction::Allow,
        arch,
    )
    .map_err(|e| error(&e))?;
    let program: BpfProgram = filter
        .try_into()
        .map_err(|e: seccompiler::BackendError| error(&e))?;
    // All threads, though there's only one (checked above).
    seccompiler::apply_filter_all_threads(&program).map_err(|e| error(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_compiles_for_this_machine() {
        let arch = std::env::consts::ARCH.try_into().unwrap();
        let filter = SeccompFilter::new(
            allowed().unwrap(),
            SeccompAction::Errno(libc::EPERM as u32),
            SeccompAction::Allow,
            arch,
        )
        .unwrap();
        let program: BpfProgram = filter.try_into().unwrap();
        assert!(!program.is_empty());
    }

    #[test]
    fn landlock_rights_grow_with_its_abi() {
        assert_eq!(landlock_fs_rights(1), 0x1fff);
        assert_eq!(landlock_fs_rights(2), 0x3fff);
        assert_eq!(landlock_fs_rights(4), 0x7fff);
        assert_eq!(landlock_fs_rights(7), 0xffff);
    }
}
