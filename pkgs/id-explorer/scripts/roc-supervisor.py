#!/usr/bin/env python3
"""One internal build. Usage: python3 -I roc-supervisor.py --compiler /absolute/roc

stdin is {recipe, files: {relativePath: base64}} from the trusted service.
stdout is {wasm: base64, used} or {error}. No shell, wrapper or signing key.
Linux x86-64 only. Requires chroot, privilege drop and libseccomp.so.2.
"""

import base64
import ctypes as c
import errno
import hashlib
import json
import math
import os
from pathlib import Path
import re
import resource
import signal
import stat
import sys
import tempfile
import time

MIB = 1 << 20
PLATFORM = "examples/roc-web-wasm/platform.roc"
HOST = "examples/roc-web-wasm/targets/wasm32/host.wasm"
MODULE = re.compile(r"(?:apps|packages)/(?:[a-zA-Z0-9_-]+/){1,12}[a-zA-Z0-9_-]+\.roc")
WORLD = re.compile(r"examples/roc-world/(?:package|[A-Z][a-zA-Z0-9_]*)\.roc")
PROFILE = Path(__file__).resolve()
ROC_ENV = {"HOME": "/scratch", "XDG_CACHE_HOME": "/scratch"}


class Refusal(Exception):
    pass


def check(ok, reason="builder-input"):
    if not ok:
        raise Refusal(reason)


def unique(pairs):
    obj = dict(pairs)
    check(len(obj) == len(pairs))
    return obj


def inputs(plan):
    # Authorization, graph IDs and privileged pins come from prepareRocBuild.
    # Recheck paths and SHA-256 against those exact decisions before staging.
    check(set(plan) == {"recipe", "files"})
    recipe, files = plan["recipe"], plan["files"]
    check(
        recipe["schema"] == "id.roc.recipe/v1" and recipe["abi"] == "id.roc-web-wasm/v1"
    )
    check(re.fullmatch("[a-zA-Z0-9_-]{1,128}", recipe["app"]))
    source_root = recipe.get("sourceRoot", recipe["app"])
    check(
        isinstance(source_root, str)
        and re.fullmatch("[a-zA-Z0-9_-]{1,128}", source_root)
    )
    entry = "apps/" + source_root + "/web/main.roc"
    check(
        recipe["options"]
        == [
            "build",
            "--no-cache",
            "--jobs=1",
            entry,
            "--target=wasm32",
            "--wasm-memory=8454144",
            "--output=/scratch/result.wasm",
        ],
        "builder-options",
    )
    profile = recipe["isolation"]
    check(
        profile["network"] is False
        and profile["hostAccess"] is False
        and profile["isolate"] == hashlib.sha256(PROFILE.read_bytes()).hexdigest(),
        "isolate-pin",
    )
    limits = profile["budget"]
    bounds = {
        "work": 120000,
        "timeMs": 120000,
        "memoryBytes": 64 << 30,
        "outputBytes": 8 * MIB,
    }
    check(
        set(limits) == set(bounds)
        and all(
            type(limits[k]) is int and 0 < limits[k] <= v for k, v in bounds.items()
        ),
        "build-budget",
    )
    check(isinstance(files, dict) and 3 <= len(recipe["inputs"]) == len(files) <= 128)
    data, ids = {}, {}
    remaining = 6 * MIB
    for item in recipe["inputs"]:
        path = item["path"]
        check(
            path not in data
            and len(path) <= 1024
            and (
                path in (HOST, PLATFORM)
                or MODULE.fullmatch(path)
                or WORLD.fullmatch(path)
            )
        )
        raw = base64.b64decode(files[path], validate=True)
        check(
            0 < len(raw) <= remaining
            and hashlib.sha256(raw).hexdigest() == item["sha256"]
        )
        remaining -= len(raw)
        data[path], ids[path] = raw, item["id"]
    check(
        ids[entry] == recipe["source"]
        and ids[HOST] == recipe["host"]
        and ids[PLATFORM] == recipe["platform"]
        and len(set(ids.values())) == len(ids)
    )
    return recipe, data


def stage(root, compiler, recipe, files):
    root.mkdir()
    binary = root / "roc"
    # Hash the private copy. No subsequent path lookup can swap the tool.
    sha = hashlib.sha256()
    with compiler.open("rb") as source, binary.open("xb") as target:
        meta = os.fstat(source.fileno())
        check(
            stat.S_ISREG(meta.st_mode) and 0 < meta.st_size <= 512 * MIB, "compiler-pin"
        )
        while block := source.read(MIB):
            check(target.tell() + len(block) <= meta.st_size, "compiler-pin")
            sha.update(block)
            target.write(block)
    with binary.open("rb") as source:
        check(
            source.read(6) == b"\x7fELF\x02\x01"
            and sha.hexdigest() == recipe["compiler"],
            "compiler-pin",
        )
    binary.chmod(0o555)
    for path, raw in files.items():
        dest = root / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        with dest.open("xb") as stream:
            stream.write(raw)
        dest.chmod(0o444)
    for parent, _, _ in os.walk(root):
        os.chmod(parent, 0o555)
    # Even with --no-cache Roc stages a relocatable object under its
    # per-version scratch directory. It is never reused or exported.
    scratch = root / "scratch"
    scratch.mkdir()
    os.chown(scratch, 65534, 65534)
    scratch.chmod(0o700)
    # wasm-ld writes a sibling temporary file and renames it atomically.
    # Only this fixed path is consumed, and only after the child exits.
    return scratch / "result.wasm"


class Compare(c.Structure):
    _fields_ = [
        ("index", c.c_uint),
        ("op", c.c_int),
        ("mask", c.c_uint64),
        ("value", c.c_uint64),
    ]


def filter_for_roc():
    lib = c.CDLL("libseccomp.so.2")
    lib.seccomp_init.argtypes = [c.c_uint32]
    lib.seccomp_init.restype = c.c_void_p
    lib.seccomp_load.argtypes = [c.c_void_p]
    lib.seccomp_syscall_resolve_name.argtypes = [c.c_char_p]
    lib.seccomp_rule_add_array.argtypes = [
        c.c_void_p,
        c.c_uint32,
        c.c_int,
        c.c_uint,
        c.POINTER(Compare),
    ]
    allow, deny = 0x7FFF0000, 0x00050000
    ctx = lib.seccomp_init(deny | errno.EPERM)
    check(ctx, "seccomp")

    def rule(name, *conditions, action=allow):
        number = lib.seccomp_syscall_resolve_name(name.encode("ascii"))
        args = (Compare * len(conditions))(*conditions)
        check(
            number >= 0
            and lib.seccomp_rule_add_array(ctx, action, number, len(args), args) == 0,
            "seccomp",
        )

    # No networking, process creation, signals to other tasks, credential
    # changes, mount/namespace operations, ptrace, BPF, or asynchronous I/O.
    for name in """
        read readv pread64 preadv write writev pwrite64 pwritev close close_range
        dup dup2 dup3 open openat lseek ftruncate truncate fsync fdatasync flock
        mkdir mkdirat unlink unlinkat rmdir rename renameat renameat2
        fstat stat lstat newfstatat statx access faccessat faccessat2 getdents64
        getcwd chdir fchdir readlink readlinkat brk mmap mprotect munmap mremap
        madvise msync arch_prctl set_tid_address set_robust_list rseq futex
        getpid getppid gettid getuid geteuid getgid getegid getrlimit getrusage
        getrandom clock_gettime clock_getres gettimeofday time sched_yield
        nanosleep clock_nanosleep poll ppoll pipe2 eventfd2 epoll_create1 epoll_ctl
        epoll_wait epoll_pwait rt_sigaction rt_sigprocmask rt_sigreturn sigaltstack
        restart_syscall execve exit exit_group
    """.split():
        rule(name)
    eq = 4  # SCMP_CMP_EQ
    for cmd in (0, 1, 2, 3, 4, 1030):  # duplicate fd, get/set descriptor flags
        rule("fcntl", Compare(1, eq, cmd))
    rule("prlimit64", Compare(0, eq, 0), Compare(2, eq, 0))  # read own limits only
    rule("sched_getaffinity", Compare(0, eq, 0))
    # clone3 hides flags behind a pointer. Use legacy thread-only clone
    # with shared memory and signal handlers, no new namespaces or CSIGNAL.
    rule("clone3", action=deny | errno.ENOSYS)
    rule("clone", Compare(0, 7, 0x7E0309FF, 0x10900))  # SCMP_CMP_MASKED_EQ
    rule("ioctl", action=deny | errno.ENOTTY)
    return lib, ctx


def confine(root, limits, log_fd, parent):
    libc = c.CDLL(None, use_errno=True)
    seccomp, context = filter_for_roc()
    os.setsid()
    os.sched_setaffinity(0, {min(os.sched_getaffinity(0))})
    os.environ.clear()
    os.dup2(os.open("/dev/null", os.O_RDONLY | os.O_NOFOLLOW), 0)
    os.dup2(log_fd, 1)
    os.dup2(log_fd, 2)
    # No inherited directory, socket, session or private service pipe.
    check(libc.syscall(436, 3, -1, 0) == 0, "close-range")  # close_range
    os.chroot(root)
    os.chdir("/")
    os.setgroups([])
    os.setresgid(65534, 65534, 65534)
    os.setresuid(65534, 65534, 65534)
    check(
        os.getresuid() == (65534,) * 3
        and os.getresgid() == (65534,) * 3
        and not os.getgroups(),
        "privileges",
    )
    # Explicitly clear capability sets even on a host with unusual securebits.
    caps = (c.c_uint * 2)(0x20080522, 0)  # _LINUX_CAPABILITY_VERSION_3
    check(libc.syscall(126, caps, (c.c_uint * 6)()) == 0, "privileges")  # capset
    check(libc.prctl(38, 1, 0, 0, 0) == 0, "privileges")  # PR_SET_NO_NEW_PRIVS
    check(
        libc.prctl(1, signal.SIGKILL, 0, 0, 0) == 0 and os.getppid() == parent, "parent"
    )
    for key, value in [
        (resource.RLIMIT_CORE, 0),
        (resource.RLIMIT_NOFILE, 256),
        (resource.RLIMIT_NPROC, 64),
        (resource.RLIMIT_FSIZE, limits["outputBytes"]),
        (resource.RLIMIT_AS, limits["memoryBytes"]),
        (resource.RLIMIT_CPU, math.ceil(limits["work"] / 1000)),
    ]:
        resource.setrlimit(key, (value, value))
    signal.signal(signal.SIGXFSZ, signal.SIG_DFL)
    check(seccomp.seccomp_load(context) == 0, "seccomp")
    # Verify denial before executing the compiler.
    check(libc.socket(2, 1, 0) == -1 and c.get_errno() == errno.EPERM, "seccomp")


def bounded_scratch(directory):
    # Only regular files and directories are permitted. Neither links nor
    # mounts can be created under this filter. A concurrent rename can
    # remove an entry between enumeration and stat.
    size = entries = 0
    pending = [(directory, 0)]
    while pending:
        root, depth = pending.pop()
        if depth > 16:
            return False
        try:
            with os.scandir(root) as children:
                for item in children:
                    entries += 1
                    if entries > 256:
                        return False
                    try:
                        info = item.stat(follow_symlinks=False)
                    except FileNotFoundError:
                        continue
                    if stat.S_ISDIR(info.st_mode):
                        pending.append((item.path, depth + 1))
                    elif not stat.S_ISREG(info.st_mode):
                        return False
                    size += info.st_size
                    if size > 64 * MIB:
                        return False
        except FileNotFoundError:
            continue
    return True


def monitor(pid, start, output, fd, limits):
    status = usage = None
    refused = None
    diagnostics = 0
    try:
        while True:
            if not bounded_scratch(output.parent):
                refused = "scratch"
                break
            # Drain at most one bounded block per tick so a noisy child
            # cannot starve the watchdog. All diagnostic bytes are discarded.
            try:
                block = os.read(fd, 65536)
            except BlockingIOError:
                block = None
            diagnostics += len(block or b"")
            try:
                info = output.lstat()
                check(stat.S_ISREG(info.st_mode), "build-output")
                output_size = info.st_size
            except FileNotFoundError:
                output_size = 0
            if diagnostics + output_size > limits["outputBytes"]:
                refused = "output-bytes"
                break
            if status is not None:
                if not block:
                    break
                continue
            done, code, counters = os.wait4(pid, os.WNOHANG)
            if done:
                status, usage = code, counters
                continue
            if time.monotonic_ns() - start > limits["timeMs"] * 1000000:
                refused = "time-ms"
                break
            # Linux CPUCLOCK_SCHED for the complete thread group.
            try:
                cpu_ns = time.clock_gettime_ns((~pid << 3) | 2)
            except OSError:
                # The process clock disappears on exit. Only accept a
                # matching wait4, never an unavailable live CPU meter.
                done, status, usage = os.wait4(pid, os.WNOHANG)
                if not done:
                    status = None
                    raise Refusal("cpu-meter")
                continue
            if cpu_ns > limits["work"] * 1000000:
                refused = "work"
                break
            if not block:
                time.sleep(0.001)
    finally:
        if status is None:
            os.kill(pid, signal.SIGKILL)
            os.wait4(pid, 0)
    check(not refused, refused)
    code = os.waitstatus_to_exitcode(status)
    elapsed = math.ceil((time.monotonic_ns() - start) / 1000000)
    work = max(1, math.ceil((usage.ru_utime + usage.ru_stime) * 1000))
    check(elapsed <= limits["timeMs"], "time-ms")
    check(work <= limits["work"], "work")
    check(0 < usage.ru_maxrss * 1024 <= limits["memoryBytes"], "memory-bytes")
    check(code != -signal.SIGXFSZ, "output-bytes")
    check(code != 125, "isolation")
    check(code == 0, "compile")
    check(0 < output_size <= limits["outputBytes"], "build-output")
    with os.fdopen(os.open(output, os.O_RDONLY | os.O_NOFOLLOW), "rb") as stream:
        data = stream.read(limits["outputBytes"] + 1)
    check(
        data.startswith(b"\0asm\1\0\0\0")
        and len(data) + diagnostics <= limits["outputBytes"],
        "build-output",
    )
    return {
        "wasm": base64.b64encode(data).decode("ascii"),
        "used": {
            "timeMs": max(1, elapsed),
            "memoryBytes": usage.ru_maxrss * 1024,
            "work": work,
            "outputBytes": len(data) + diagnostics,
        },
    }


def build(plan, compiler):
    check(
        sys.platform == "linux"
        and os.uname().machine == "x86_64"
        and os.geteuid() == 0,
        "isolation",
    )
    recipe, files = inputs(plan)
    limits = recipe["isolation"]["budget"]
    with tempfile.TemporaryDirectory(prefix="id-roc-", dir="/tmp") as private:
        root = Path(private) / "root"
        output = stage(root, compiler, recipe, files)
        read_fd, log_fd = os.pipe()
        os.set_blocking(read_fd, False)
        parent = os.getpid()
        start = time.monotonic_ns()
        pid = os.fork()
        if pid == 0:
            try:
                confine(root, limits, log_fd, parent)
                os.execve("/roc", ["/roc", *recipe["options"]], ROC_ENV)
            except BaseException:
                os._exit(125)
        os.close(log_fd)
        try:
            return monitor(pid, start, output, read_fd, limits)
        finally:
            os.close(read_fd)


def main():
    args = sys.argv[1:]
    if len(args) != 2 or args[0] != "--compiler" or not args[1].startswith("/"):
        print(
            "usage: roc-supervisor.py --compiler /absolute/roc",
            repr(args)[:512],
            file=sys.stderr,
        )
        return 2
    try:
        raw = sys.stdin.buffer.read(10 * MIB + 1)
        check(len(raw) <= 10 * MIB)
        plan = json.loads(raw, object_pairs_hook=unique)
        answer = build(plan, Path(args[1]))
    except Refusal as error:
        answer = {"error": str(error)}
    except (ValueError, TypeError, KeyError, RecursionError):
        answer = {"error": "builder-input"}
    except Exception:
        answer = {"error": "isolation"}
    print(json.dumps(answer, separators=(",", ":")))
    return int("error" in answer)


if __name__ == "__main__":
    sys.exit(main())
