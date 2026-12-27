"""Fleet only, Linux x86-64 root. Run python3 -I test/roc-supervisor.py.

The controlled child probes the actual OS boundary immediately before
execve. A separate owned-app integration test exercises the real compiler.
"""

import base64
import errno
import hashlib
import importlib.util
import json
import mmap
import os
from pathlib import Path
import resource
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/roc-supervisor.py"
loader = importlib.util.spec_from_file_location("roc_supervisor", SCRIPT)
worker = importlib.util.module_from_spec(loader)
loader.loader.exec_module(worker)
ELF = Path(sys.executable).resolve()
ENTRY = "apps/checklist/web/main.roc"
HEADER = b"\0asm\1\0\0\0"


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def fixture(**limits):
    # No fixture is executed. Only the service's fixed path and digest
    # contract are needed for a pre-exec isolation probe.
    payloads = {
        ENTRY: (ROOT.parent / "id" / ENTRY).read_bytes(),
        worker.PLATFORM: (ROOT.parent / "id" / worker.PLATFORM).read_bytes(),
        worker.HOST: HEADER,
    }
    plan = {
        "app": "checklist",
        "schema": "id.roc.recipe/v1",
        "abi": "id.roc-web-wasm/v1",
        "compiler": sha(ELF.read_bytes()),
        "source": "source",
        "platform": "platform",
        "host": "host",
        "inputs": [
            {"path": path, "id": role, "sha256": sha(payloads[path])}
            for path, role in zip(payloads, ("source", "platform", "host"))
        ],
        "options": [
            "build",
            "--no-cache",
            "--jobs=1",
            ENTRY,
            "--target=wasm32",
            "--wasm-memory=8454144",
            "--output=/scratch/result.wasm",
        ],
        "isolation": {
            "network": False,
            "hostAccess": False,
            "isolate": sha(SCRIPT.read_bytes()),
            "budget": dict(
                {
                    "timeMs": 5000,
                    "work": 2000,
                    "memoryBytes": 1 << 30,
                    "outputBytes": 4096,
                },
                **limits,
            ),
        },
    }
    return {
        "recipe": plan,
        "files": {
            path: base64.b64encode(raw).decode() for path, raw in payloads.items()
        },
    }


def probe(fn, **limits):
    # Forking, descriptor closure, chroot, UID/GID drop, seccomp,
    # rlimits, watchdog and result collection are all production code.
    # The trusted probe replaces only the final execve call.
    def inspect(path, argv, env):
        fn(path, argv, env)
        os._exit(0)

    with patch.object(os, "execve", inspect):
        return worker.build(fixture(**limits), ELF)


def denied(call, expected):
    try:
        call()
    except OSError as error:
        if error.errno == expected:
            return
    os._exit(99)


class Supervisor(unittest.TestCase):
    def test_strict_arguments_and_duplicate_fields(self):
        # Oracle: no staging or extraction on malformed invocation.
        for args in [
            [],
            ["--compiler"],
            ["--compiler", "relative"],
            ["--compiler", "/roc", "--extra"],
        ]:
            result = subprocess.run(
                [sys.executable, "-I", SCRIPT, *args], input=b"", capture_output=True
            )
            self.assertEqual(result.returncode, 2)
            self.assertEqual(result.stdout, b"")
        result = subprocess.run(
            [sys.executable, "-I", SCRIPT, "--compiler", ELF],
            input=b'{"recipe":1,"recipe":1}',
            capture_output=True,
        )
        self.assertEqual(result.returncode, 1)
        self.assertEqual(json.loads(result.stdout), {"error": "builder-input"})

    def test_source_directory_is_bound_separately_from_listing_identity(self):
        plan = fixture()
        recipe = plan["recipe"]
        recipe["app"] = "a33cfa7b-6e04-488a-95af-bf251a13db3d"
        recipe["sourceRoot"] = "checklist"
        self.assertIn(ENTRY, worker.inputs(plan)[1])
        for bad in ("other", "checklist/..", "/tmp", "", None, "." * 129):
            recipe["sourceRoot"] = bad
            with self.assertRaises(worker.Refusal):
                worker.inputs(plan)
        recipe["sourceRoot"] = "checklist"
        recipe["source"] = recipe["platform"]
        with self.assertRaises(worker.Refusal):
            worker.inputs(plan)

    def test_recipe_substitution_is_refused_before_launch(self):
        # Oracle: the authority pins the profile, arguments, tool and
        # bytes. A malformed path must fail before creating a staging tree.
        with patch.object(os, "fork", side_effect=AssertionError("unexpected fork")):
            for key in ("network", "hostAccess", "isolate"):
                plan = fixture()
                plan["recipe"]["isolation"][key] = True
                with self.assertRaisesRegex(worker.Refusal, "isolate-pin"):
                    worker.build(plan, ELF)
            for path in (
                "../main.roc",
                "/main.roc",
                "apps/x/../main.roc",
                "result.wasm",
            ):
                plan = fixture()
                plan["recipe"]["inputs"][0]["path"] = path
                plan["files"][path] = plan["files"].pop(ENTRY)
                with self.assertRaisesRegex(worker.Refusal, "builder-input"):
                    worker.build(plan, ELF)
            plan = fixture()
            plan["recipe"]["options"].append("--output=/tmp/other")
            with self.assertRaisesRegex(worker.Refusal, "builder-options"):
                worker.build(plan, ELF)
            plan = fixture()
            plan["files"][ENTRY] = "YmFk"
            with self.assertRaisesRegex(worker.Refusal, "builder-input"):
                worker.build(plan, ELF)
            plan = fixture()
            plan["recipe"]["compiler"] = "0" * 64
            with self.assertRaisesRegex(worker.Refusal, "compiler-pin"):
                worker.build(plan, ELF)
            with self.assertRaisesRegex(worker.Refusal, "build-budget"):
                worker.build(fixture(outputBytes=9 << 20), ELF)

    def test_child_has_only_approved_files_and_one_output(self):
        # Oracle: probe the kernel, including an intentionally inheritable
        # host FD and environment sentinel. No data or diagnostics escape.
        with (
            tempfile.NamedTemporaryFile() as marker,
            patch.dict(os.environ, {"UNRELATED_TEST_KEY": "fixture"}),
        ):
            host_fd = marker.fileno()
            os.set_inheritable(host_fd, True)

            def inspect(path, argv, env):
                if (
                    path != "/roc"
                    or argv[0] != path
                    or os.getcwd() != "/"
                    or os.environ
                    or env != {"HOME": "/scratch", "XDG_CACHE_HOME": "/scratch"}
                    or os.getuid() != 65534
                    or os.geteuid() != 65534
                    or os.getgid() != 65534
                    or os.getegid() != 65534
                ):
                    os._exit(98)
                denied(lambda: os.fstat(host_fd), errno.EBADF)
                denied(lambda: os.open(marker.name, os.O_RDONLY), errno.ENOENT)
                denied(lambda: os.open("/proc/self/environ", os.O_RDONLY), errno.ENOENT)
                denied(lambda: os.open(ENTRY, os.O_WRONLY), errno.EACCES)
                denied(
                    lambda: os.open("/extra", os.O_WRONLY | os.O_CREAT), errno.EACCES
                )
                os.mkdir("/scratch/temporary")
                denied(lambda: os.rename(ENTRY, "/scratch/swapped"), errno.EACCES)
                self.assertIn("temporary", os.listdir("/scratch"))
                denied(lambda: os.symlink("/roc", "/scratch/tool"), errno.EPERM)
                denied(lambda: os.kill(os.getpid(), 0), errno.EPERM)
                denied(
                    lambda: socket.socket(socket.AF_INET, socket.SOCK_STREAM),
                    errno.EPERM,
                )
                denied(
                    lambda: socket.socket(socket.AF_UNIX, socket.SOCK_STREAM),
                    errno.EPERM,
                )
                denied(lambda: mmap.mmap(-1, (1 << 30) + 1), errno.ENOMEM)
                if resource.getrlimit(resource.RLIMIT_FSIZE) != (4096, 4096) or os.read(
                    0, 1
                ):
                    os._exit(97)
                os.write(2, b"diagnostic")
                os.write(os.open("/scratch/link.tmp", os.O_WRONLY | os.O_CREAT), HEADER)
                os.rename("/scratch/link.tmp", "/scratch/result.wasm")

            result = probe(inspect)
        self.assertEqual(base64.b64decode(result["wasm"]), HEADER)
        self.assertEqual(
            result["used"]["outputBytes"], len(HEADER) + len(b"diagnostic")
        )

    def test_independent_watchdog_and_output_limits(self):
        # Oracle: each resource fails even when other limits are generous.
        def spin(*_):
            while True:
                pass

        def oversized(*_):
            fd = os.open("/scratch/result.wasm", os.O_WRONLY | os.O_CREAT)
            os.write(fd, HEADER)
            os.write(1, b"x" * 4090)

        with self.assertRaisesRegex(worker.Refusal, "time-ms"):
            probe(lambda *_: time.sleep(1), timeMs=100)
        with self.assertRaisesRegex(worker.Refusal, "work"):
            probe(spin, work=100)
        with self.assertRaisesRegex(worker.Refusal, "output-bytes"):
            probe(oversized)
        with self.assertRaisesRegex(worker.Refusal, "build-output"):
            probe(lambda *_: None)
        with self.assertRaisesRegex(worker.Refusal, "build-output"):
            probe(lambda *_: os.mkdir("/scratch/result.wasm"))

    def test_excessive_scratch_is_refused(self):
        def many_files(*_):
            for index in range(260):
                os.close(os.open("/scratch/" + str(index), os.O_CREAT | os.O_WRONLY))
            os.write(os.open("/scratch/result.wasm", os.O_WRONLY | os.O_CREAT), HEADER)

        with self.assertRaisesRegex(worker.Refusal, "scratch"):
            probe(many_files)


if __name__ == "__main__":
    unittest.main()
