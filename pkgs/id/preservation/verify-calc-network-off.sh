#!/usr/bin/env bash
# Reopen verified archived Calculator bytes with Linux-enforced socket denial.
# Fetching the artifact and provisioning Python, Node and libseccomp happen
# before the offline replay. This is not a general-purpose filesystem sandbox.
set -euo pipefail
if [[ $# != 2 || ! $2 =~ ^[a-f0-9]{64}$ ]]; then
    printf 'usage: %s VERIFIED_CALC.wasm EXPECTED_SHA256\n' "$0" >&2
    exit 2
fi

artifact=$(realpath -e -- "$1")
digest=$2
harness=$(realpath -e -- pkgs/id/scripts/test-preservation-calc-plaza.py)
seccomp_lib=$(realpath -e -- "${ID_LIBSECCOMP:?set ID_LIBSECCOMP to the trusted libseccomp.so.2}")
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
chmod 0711 -- "$scratch"
mkdir -m 0755 -- "$scratch/bin"
mkdir -m 0700 -- "$scratch/home"
ln -s -- "$(command -v python3)" "$scratch/bin/python3"
ln -s -- "$(command -v node)" "$scratch/bin/node"
install -m 0444 -- "$artifact" "$scratch/verified.wasm"
printf '%s  %s\n' "$digest" "$scratch/verified.wasm" | sha256sum --check --strict

env -i PATH="$scratch/bin" HOME="$scratch/home" TMPDIR="$scratch/home" ROC="$scratch/no-roc" LC_ALL=C \
    "$scratch/bin/python3" -I - "$seccomp_lib" "$harness" "$scratch/verified.wasm" "$digest" <<'PY'
import ctypes
import errno
import os
import pwd
import runpy
import shutil
import socket
import stat
import sys

library, harness, artifact, digest = sys.argv[1:]
# Fleet's Linux container launches as root. The actual replay and filter
# installation run without root or supplemental groups.
if os.geteuid() == 0:
    account = pwd.getpwnam("nobody")
    if account.pw_uid == 0 or account.pw_gid == 0:
        raise SystemExit("the replay account must be unprivileged")
    os.chown(os.environ["HOME"], account.pw_uid, account.pw_gid)
    os.setgroups([])
    os.setgid(account.pw_gid)
    os.setuid(account.pw_uid)
if os.getuid() == 0 or os.geteuid() == 0 or os.getegid() == 0:
    raise SystemExit("replay must run without root or the root group")
for entry in os.listdir("/proc/self/fd"):
    fd = int(entry)
    if fd <= 2:
        if stat.S_ISSOCK(os.fstat(fd).st_mode):
            raise SystemExit("stdio must not be an inherited socket")
    else:
        try:
            os.close(fd)
        except OSError as error:
            if error.errno != errno.EBADF:
                raise

libc = ctypes.CDLL(None, use_errno=True)
libc.prctl.argtypes = [ctypes.c_int] + [ctypes.c_ulong] * 4
libc.prctl.restype = ctypes.c_int
if libc.prctl(38, 1, 0, 0, 0) != 0:  # PR_SET_NO_NEW_PRIVS
    raise OSError(ctypes.get_errno(), "could not prohibit new privileges")
seccomp = ctypes.CDLL(library)
seccomp.seccomp_init.argtypes = [ctypes.c_uint32]
seccomp.seccomp_init.restype = ctypes.c_void_p
seccomp.seccomp_syscall_resolve_name.argtypes = [ctypes.c_char_p]
seccomp.seccomp_syscall_resolve_name.restype = ctypes.c_int
seccomp.seccomp_rule_add.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_int, ctypes.c_uint]
seccomp.seccomp_rule_add.restype = ctypes.c_int
seccomp.seccomp_load.argtypes = [ctypes.c_void_p]
seccomp.seccomp_load.restype = ctypes.c_int
seccomp.seccomp_release.argtypes = [ctypes.c_void_p]
seccomp.seccomp_release.restype = None
ctx = seccomp.seccomp_init(0x7FFF0000)  # SCMP_ACT_ALLOW
if not ctx:
    raise SystemExit("could not allocate the syscall filter")
try:
    deny = 0x00050000 | errno.EPERM  # SCMP_ACT_ERRNO(EPERM)
    for call in (
        b"socket", b"connect", b"bind", b"listen", b"accept", b"accept4",
        b"sendto", b"sendmsg", b"sendmmsg", b"recvfrom", b"recvmsg", b"recvmmsg",
        b"io_uring_setup", b"pidfd_getfd",
    ):
        number = seccomp.seccomp_syscall_resolve_name(call)
        if number < 0 or seccomp.seccomp_rule_add(ctx, deny, number, 0) != 0:
            raise SystemExit(f"cannot deny syscall: {call.decode('ascii')}")
    if seccomp.seccomp_load(ctx) != 0:
        raise SystemExit("could not install the kernel socket filter")
finally:
    seccomp.seccomp_release(ctx)

for family, kind in ((socket.AF_INET, socket.SOCK_STREAM),
                     (socket.AF_INET6, socket.SOCK_DGRAM),
                     (socket.AF_UNIX, socket.SOCK_STREAM)):
    try:
        with socket.socket(family, kind):
            raise SystemExit("the replay process can still open a socket")
    except PermissionError as error:
        if error.errno != errno.EPERM:
            raise
if shutil.which("roc") is not None:
    raise SystemExit("the replay process has access to Roc on its tool path")
print("CALC_REPLAY_KERNEL_SOCKET_DENIAL_OK", flush=True)
sys.argv = [harness, "--staged-wasm", artifact, "--sha256", digest]
runpy.run_path(harness, run_name="__main__")
PY
