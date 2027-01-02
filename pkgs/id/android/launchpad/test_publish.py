"""Offline release oracles. No network, Android SDK or secrets required."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import publish as pub
import verify_offline

SHA = "a" * 40
HERE = Path(__file__).resolve().parent


class AtlasReleaseTests(unittest.TestCase):
    def test_workflow_only_selects_the_reader(self):
        workflow = (HERE.parents[3] / ".github/workflows/id-explorer-deploy.yml").read_text()
        self.assertIn("LAUNCHPAD_ATLAS_SEARCH_ENABLED: ${{ vars.LAUNCHPAD_ATLAS_SEARCH_ENABLED || 'false' }}", workflow)
        self.assertNotIn("LAUNCHPAD_ATLAS_DOOR", workflow)
        self.assertNotIn("secrets.LAUNCHPAD_ATLAS_", workflow)

    def test_release_passes_one_boolean_and_drops_legacy_door_inputs(self):
        # Exercise the real wrapper on a private PATH. No SDK, network or Gradle.
        bash = shutil.which("bash")
        self.assertIsNotNone(bash)
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            launchpad = root / "launchpad"
            launchpad.mkdir()
            wrapper = launchpad / "build-release.sh"
            shutil.copyfile(HERE / wrapper.name, wrapper)
            gradle = re.search(r'\$stage/(gradle-[\d.]+/bin/gradle)"', wrapper.read_text()).group(1)

            def stub(name, body=":"):
                target = root / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(f"#!{bash}\n{body}\n")
                target.chmod(0o755)

            for tool in ("java", "git", "curl", "unzip", "tar", "python3", "rm"):
                stub(tool)
            stub("dirname", 'echo "$ANDROID_HOME/launchpad"')
            stub("mktemp", 'echo "$ANDROID_HOME"')
            stub("sha256sum", 'read -r checksum')
            retired = ("LAUNCHPAD_ATLAS_DOOR_TOKEN", "LAUNCHPAD_ATLAS_DOOR_URL",
                       "ORG_GRADLE_PROJECT_launchpadAtlasDoorToken", "ORG_GRADLE_PROJECT_launchpadAtlasDoorUrl")
            # Stop before any packaging. Only synthetic values enter this process.
            stub(gradle, "for name in " + " ".join(retired) + '; do [[ ! -v $name ]] || exit 72; done\n'
                 + 'printf "%s\\n" "$@"\nexit 73')
            for value in (None, "", "true", "false", "TRUE", "1", "true -Pextra=true"):
                with self.subTest(value=value):
                    env = dict.fromkeys(retired, "retired-fixture")
                    env.update(PATH=temp, ANDROID_HOME=temp)
                    if value is not None:
                        env["LAUNCHPAD_ATLAS_SEARCH_ENABLED"] = value
                    result = subprocess.run([bash, wrapper], cwd=temp, env=env, capture_output=True, text=True)
                    self.assertEqual(result.returncode, 73, result.stderr)
                    args = result.stdout.splitlines()
                    expected = "true" if value == "true" else "false"
                    self.assertEqual([arg for arg in args if arg.startswith("-PlaunchpadAtlas")],
                                     ["-PlaunchpadAtlasSearchEnabled=" + expected])
                    self.assertIn("-PlaunchpadUnsignedInputs=true", args)
                    self.assertNotIn("retired-fixture", result.stdout)


class ArtifactPaginationTests(unittest.TestCase):
    def test_pending_artifact_after_first_page_is_not_hidden_by_receipts(self):
        # Oracle: a completed newest page cannot hide an older unprocessed item.
        first_page = [dict(id=200 - index, expired=False) for index in range(100)]
        pending = dict(id=99, expired=False)
        with patch.object(pub, "api", side_effect=[
            {"artifacts": first_page}, {"artifacts": [pending]},
        ]) as api:
            artifacts = pub.list_artifacts()

        done = {str(item["id"]) for item in first_page}
        self.assertEqual([item["id"] for item in pub.pending_artifacts(artifacts, done)], [99])
        self.assertEqual(api.call_args_list[0].args[0],
                         f"actions/artifacts?name={pub.ARTIFACT}&per_page=100&page=1")
        self.assertEqual(api.call_args_list[1].args[0],
                         f"actions/artifacts?name={pub.ARTIFACT}&per_page=100&page=2")


class OptionalAPITests(unittest.TestCase):
    def call(self, returncode, stdout=b"", stderr=b"", optional=True):
        result = subprocess.CompletedProcess([], returncode, stdout, stderr)
        with patch.object(pub.subprocess, "run", return_value=result):
            return pub.api("releases/tags/tag", optional=optional)

    def test_only_a_parsed_404_is_an_optional_miss(self):
        # Oracle: absent releases return None; every other gh failure stays fatal.
        self.assertIsNone(self.call(1, b'{"message": "Not Found", "status": "404"}'))
        self.assertIsNone(self.call(1, b'{"status": 404}', optional=True))
        with self.assertRaises(ValueError):
            self.call(1, b'{"status": "404"}', optional=False)
        for stdout in (b'{"message": "Bad credentials", "status": "401"}',
                       b'{"message": "Server Error", "status": "500"}',
                       b"[1, 2]", b'"oops"'):
            with self.assertRaises(ValueError):
                self.call(1, stdout)
            with self.assertRaises(ValueError):
                self.call(1, stdout, optional=False)

    def test_empty_or_malformed_failure_reports_the_command(self):
        # Oracle: a transport/auth failure is the error, not a decode crash.
        for stdout in (b"", b"boom", b'{"truncated":'):
            with self.assertRaises(ValueError) as caught:
                self.call(1, stdout, b"error: boom")
            self.assertIn("failed with exit 1", str(caught.exception))
            self.assertIn("error: boom", str(caught.exception))
        with self.assertRaises(ValueError):
            self.call(1, b"", b"")

    def test_success_parses_the_json_body(self):
        self.assertEqual(self.call(0, b'{"tag_name": "v1"}'), {"tag_name": "v1"})


class SigningTests(unittest.TestCase):
    def test_trust_requires_our_successful_main_workflow_and_origin(self):
        # Oracle: any one origin, branch or status mismatch is fatal.
        repo = {"full_name": pub.REPO}
        run = dict(path=pub.WORKFLOW, status="completed", conclusion="success",
                   repository=repo, head_repository=repo, id=123, head_sha=SHA,
                   event="push", head_branch="main")
        item = dict(name=pub.ARTIFACT, expired=False, size_in_bytes=100,
                    workflow_run=dict(id=123, head_sha=SHA))
        self.assertTrue(pub.trusted(run, item))
        self.assertTrue(pub.trusted(dict(run, event="workflow_dispatch"), item))
        self.assertTrue(pub.trusted(dict(run, event="release", head_branch="id-launchpad-v0.7.0"), item))
        for k, v in dict(path="other.yml", repository={"full_name": "other/code"},
                         head_repository={"full_name": "someone/fork"}, id=13, head_sha="e" * 40,
                         head_branch="test", status="in_progress", event="pull_request",
                         conclusion="failure").items():
            self.assertFalse(pub.trusted(dict(run, **{k: v}), item), k)
        for k, v in dict(expired=True, name="fake", size_in_bytes=1 << 31).items():
            self.assertFalse(pub.trusted(run, dict(item, **{k: v})), k)

    def test_channel_is_strictly_monotonic(self):
        # Model: versionCode is the install order, versionName uniquely identifies a release.
        for old in range(1, 51):
            before = {"versionCode": old, "versionName": f"0.{old}.0"}
            for code in range(1, 51):
                self.assertEqual(code > old, pub.advances(before, code, f"0.{code}.0"))
            for code, name in [(old, "1.0.0"), (old + 1, "0.0.1"), (old + 1, before["versionName"])]:
                with self.assertRaises(ValueError):
                    pub.advances(before, code, name)

    def test_only_the_bounded_files_of_the_exact_run_are_unpacked(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            z = work / "bundle"
            with zipfile.ZipFile(z, "w") as f:
                for name in pub.LIMITS:
                    f.writestr(name, SHA + "\n" if name == "REVISION" else "fixture")
            expected = "sha256:" + hashlib.sha256(z.read_bytes()).hexdigest()
            pub.unpack(z, work, expected, SHA)
            with self.assertRaises(ValueError):
                pub.unpack(z, work, expected, "e" * 40)
            with self.assertRaises(ValueError):
                pub.unpack(z, work, "sha256:" + "a" * 64, SHA)
            with zipfile.ZipFile(z, "a") as f:
                f.writestr("../unexpected", "extra")
            with self.assertRaises(ValueError):
                pub.unpack(z, work, "sha256:" + pub.digest(z), SHA)

    def test_retry_is_append_only_and_channel_follows_digest_check(self):
        with tempfile.TemporaryDirectory() as temp:
            names = ["ID-Launchpad-0.7.0.apk", "web.tar.gz", "SHA256SUMS", "latest.json"]
            files = [Path(temp) / n for n in names]
            for f in files:
                f.write_text(f.name)
            # Oracle: no clobber of numbered assets, no pointer after a failed verification.
            info = dict(assets=[], prerelease=False, draft=False)
            self.assertEqual(pub.missing_assets(info, files), list(map(str, files)))
            for i, f in enumerate(files):
                info["assets"].append(dict(name=f.name, size=f.stat().st_size,
                                           digest="sha256:" + pub.digest(f)))
                self.assertEqual(pub.missing_assets(info, files), list(map(str, files[i + 1:])))
            info["assets"][0]["digest"] = "sha256:" + "0" * 64
            with patch.object(pub, "api", return_value=info), patch.object(pub, "check_tag"), \
                    patch.object(pub, "release") as release:
                with self.assertRaises(ValueError):
                    pub.publish(files, "0.7.0", SHA, 123)
                release.assert_not_called()

    def test_interrupted_publish_recovers_only_with_verified_previous_version(self):
        # Oracle: losing the pointer cannot turn a rollback into a fresh install.
        value = dict(schema=1, package=pub.PACKAGE, versionCode=8, versionName="0.8.0", commit=SHA)
        raw = json.dumps(value).encode()
        assets = []
        info = dict(draft=False, prerelease=False, assets=assets)
        with self.assertRaises(ValueError):
            pub.read_channel(info)
        assets.append(dict(name="previous.json", size=len(raw), id=1,
                           digest="sha256:" + hashlib.sha256(raw).hexdigest()))
        with patch.object(pub.subprocess, "check_output", return_value=raw):
            current = pub.read_channel(info)
            self.assertEqual(value, current)
            self.assertFalse(pub.advances(current, 7, "0.7.0"))
            self.assertTrue(pub.advances(current, 9, "0.9.0"))
        with patch.object(pub.subprocess, "check_output", return_value=b"bad"):
            with self.assertRaises(ValueError):
                pub.read_channel(info)

    def test_automatic_and_explicit_release_planning(self):
        # Run the real gate against a fake HTTP response. The current version
        # will change, so derive the expected tag from the checked-in file.
        props = dict(line.split("=") for line in (HERE / "release.properties").read_text().splitlines())
        tag = "refs/tags/id-launchpad-v" + props["versionName"]
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            curl = root / "curl"
            curl.write_text('#!/usr/bin/env bash\nwhile [[ $1 != -o ]];do shift;done\n'
                            'printf "%s" "$BODY" >"$2"\necho "$STATUS"\n')
            curl.chmod(0o755)
            output = root / "output"

            def plan(status, body, ref="refs/heads/main", event="push"):
                output.write_text("")
                env = dict(os.environ, PATH=temp + ":" + os.environ["PATH"], GITHUB_OUTPUT=str(output),
                           GITHUB_EVENT_NAME=event, GITHUB_REF=ref, GITHUB_REPOSITORY=pub.REPO,
                           STATUS=str(status), BODY=json.dumps(body))
                p = subprocess.run(["bash", HERE / "release-plan.sh"], env=env, capture_output=True)
                return (p.returncode == 0, output.read_text().strip())

            current = dict(schema=1, package=pub.PACKAGE, versionCode=int(props["versionCode"]),
                           versionName=props["versionName"])
            self.assertEqual(plan(404, {}), (True, "android=true"))
            self.assertEqual(plan(200, current), (True, "android=false"))
            self.assertEqual(plan(200, dict(current, versionCode=1), tag, "release"), (True, "android=true"))
            self.assertEqual(plan(200, current, tag + "x", "release"), (False, ""))
            self.assertEqual(plan(404, {}, "refs/heads/dev", "workflow_dispatch"), (True, "android=false"))
            self.assertEqual(plan(503, {}), (False, ""))
            self.assertEqual(plan(200, {}), (False, ""))


class LatestPointerRepairTests(unittest.TestCase):
    """#30577: a missing latest.json is repaired, never silently skipped."""

    def channel(self, value, *, latest=False):
        raw = json.dumps(value).encode()
        assets = [dict(name="previous.json", size=len(raw), id=1,
                       digest="sha256:" + hashlib.sha256(raw).hexdigest())]
        if latest:
            assets.append(dict(name="latest.json", size=len(raw), id=2,
                               digest="sha256:" + hashlib.sha256(raw).hexdigest()))
        return dict(draft=False, prerelease=False, assets=assets), raw

    def test_missing_pointer_restored_from_verified_previous(self):
        value = dict(schema=1, package=pub.PACKAGE, versionCode=8,
                     versionName="0.8.0", commit=SHA)
        info, raw = self.channel(value)
        self.assertTrue(pub.latest_pointer_missing(info))
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            with patch.object(pub.subprocess, "check_output", return_value=raw), \
                    patch.object(pub, "release") as release, \
                    patch.object(pub, "api", return_value=info):
                pub.repair_latest_pointer(info, value, work)
            release.assert_called_once_with(
                "upload", pub.CHANNEL, str(work / "latest.json"), "--clobber")
            self.assertEqual(json.loads((work / "latest.json").read_text()), value)

    def test_healthy_channel_is_not_repaired(self):
        value = dict(schema=1, package=pub.PACKAGE, versionCode=8,
                     versionName="0.8.0", commit=SHA)
        info, _ = self.channel(value, latest=True)
        self.assertFalse(pub.latest_pointer_missing(info))
        self.assertFalse(pub.latest_pointer_missing(None))
        with tempfile.TemporaryDirectory() as temp, \
                patch.object(pub, "release") as release:
            with self.assertRaises(ValueError):
                pub.repair_latest_pointer(info, value, Path(temp))
            release.assert_not_called()

    def test_publish_same_version_repairs_only_on_commit_match(self):
        # Oracle: same version + missing pointer + same commit repairs;
        # a different commit (rebuilt/reused version) never overwrites.
        with tempfile.TemporaryDirectory() as temp:
            names = ["ID-Launchpad-0.8.0.apk", "web.tar.gz", "SHA256SUMS", "latest.json"]
            files = [Path(temp) / n for n in names]
            for f in files:
                f.write_text(f.name)
            meta_value = dict(schema=1, package=pub.PACKAGE, versionCode=8,
                              versionName="0.8.0", commit=SHA)
            files[-1].write_text(json.dumps(meta_value))
            for commit, repairs in [(SHA, 1), ("b" * 40, 0)]:
                files[-1].write_text(json.dumps(meta_value))
                versioned = dict(draft=False, prerelease=False, assets=[
                    dict(name=f.name, size=f.stat().st_size,
                         digest="sha256:" + pub.digest(f)) for f in files])
                current = dict(meta_value, commit=commit)
                channel, raw = self.channel(current)
                with patch.object(pub, "api",
                                  side_effect=[versioned, versioned, channel, channel]), \
                        patch.object(pub, "check_tag"), \
                        patch.object(pub.subprocess, "check_output", return_value=raw), \
                        patch.object(pub, "release") as release:
                    pub.publish(files, "0.8.0", SHA, 123)
                uploads = [c for c in release.call_args_list
                           if c.args[:2] == ("upload", pub.CHANNEL)]
                self.assertEqual(len(uploads), repairs, commit)


class OfflineBundleTests(unittest.TestCase):
    """Oracle: the full manifest plus a digest of each exact Worker binary."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.player = Path(tmp.name)
        self.apk = self.player / "candidate.apk"
        self.roster = [{"id": "demo", "title": "Demo"}, {"id": "api", "service": True}]
        self.module = b"\0asm\1\0\0\0"
        (self.player / "apps").mkdir()
        (self.player / "apps/demo-web.wasm").write_bytes(self.module)
        self.entry = dict(self.roster[0], wasmSha256=hashlib.sha256(self.module).hexdigest())

    def stage(self, entries, *, apk_catalog=None, apk_module=None):
        (self.player / "catalog.json").write_text(json.dumps(entries))
        with zipfile.ZipFile(self.apk, "w") as apk:
            apk.write(verify_offline.MACHINE_INDEX, "assets/cartridge-assets.txt")
            for path in verify_offline.machine_assets():
                apk.write(verify_offline.EXPLORER / path, "assets/try/" + path)
            apk.writestr("assets/packaged.json", json.dumps(self.roster))
            catalog = entries if apk_catalog is None else apk_catalog
            apk.writestr("assets/try/player/catalog.json", json.dumps(catalog))
            if apk_module is not None:
                apk.writestr("assets/try/player/apps/demo-web.wasm", apk_module)

    def test_exact_digest_augmented_catalog_excludes_services(self):
        self.stage([self.entry])
        self.assertEqual(verify_offline.verify(self.apk, self.player), 1)

    def test_absent_or_incorrect_digest_and_manifest_drift_fail(self):
        for bad in [self.roster[0], dict(self.entry, wasmSha256="0" * 64),
                    dict(self.entry, title="Other"), dict(self.entry, extra=True)]:
            with self.subTest(entry=bad):
                self.stage([bad])
                with self.assertRaisesRegex(ValueError, "metadata or module digest"):
                    verify_offline.verify(self.apk, self.player)

    def test_empty_incomplete_or_extra_catalog_fails(self):
        for entries in [[], [self.entry, self.entry]]:
            with self.subTest(entries=entries):
                self.stage(entries)
                with self.assertRaisesRegex(ValueError, "catalog sizes"):
                    verify_offline.verify(self.apk, self.player)

    def test_different_apk_catalog_or_binary_fails(self):
        self.stage([self.entry], apk_catalog=[])
        with self.assertRaisesRegex(ValueError, "Worker catalog"):
            verify_offline.verify(self.apk, self.player)
        for module in (self.module, self.module + b"!"):
            with self.subTest(module=module):
                self.stage([self.entry], apk_module=module)
                with self.assertRaisesRegex(ValueError, "must not bundle offline modules"):
                    verify_offline.verify(self.apk, self.player)

class InputValidationTests(unittest.TestCase):
    def test_version_at_validates_strict_properties_and_bounds(self):
        import base64

        def b64(text: bytes) -> dict:
            return {"content": base64.b64encode(text).decode("ascii")}

        with patch.object(pub, "api", return_value=b64(b"versionCode=42\nversionName=1.2.3\n")):
            self.assertEqual(pub.version_at(SHA), (42, "1.2.3"))

        for bad in (
            b"versionCode=0\nversionName=1.0.0\n",
            b"versionCode=2100000001\nversionName=1.0.0\n",
            b"versionCode=42\nversionName=01.2.3\n",
            b"versionCode=42\n",
            b"\xff\xfe",
        ):
            with patch.object(pub, "api", return_value=b64(bad)):
                with self.assertRaisesRegex(ValueError, "Invalid release.properties"):
                    pub.version_at(SHA)

        with patch.object(pub, "api", return_value={}):
            with self.assertRaisesRegex(ValueError, "Invalid release.properties"):
                pub.version_at(SHA)

    def test_read_channel_rejects_malformed_json_shapes_and_non_stable(self):
        for bad_raw in (b"{}", b"[]", b"not-json", b'{"schema":1,"package":"today.developing.id.launchpad","versionCode":1,"versionName":123,"commit":"' + SHA.encode() + b'"}'):
            info = dict(
                draft=False,
                prerelease=False,
                assets=[dict(name="latest.json", size=len(bad_raw), id=9,
                             digest="sha256:" + hashlib.sha256(bad_raw).hexdigest())],
            )
            with patch.object(pub.subprocess, "check_output", return_value=bad_raw):
                with self.assertRaisesRegex(ValueError, "Invalid channel"):
                    pub.read_channel(info)

        with self.assertRaisesRegex(ValueError, "Unexpected channel type"):
            pub.read_channel(dict(draft=True, prerelease=False, assets=[]))
        with self.assertRaisesRegex(ValueError, "Unexpected channel type"):
            pub.read_channel(dict(draft=False, prerelease=True, assets=[]))

    def test_missing_assets_rejects_extra_apk_and_non_stable_releases(self):
        with tempfile.TemporaryDirectory() as temp:
            files = [Path(temp) / "ID-Launchpad-1.0.0.apk", Path(temp) / "latest.json"]
            for f in files:
                f.write_text(f.name)
            with self.assertRaisesRegex(ValueError, "Extra APK"):
                pub.missing_assets(
                    dict(draft=False, prerelease=False, assets=[dict(name="ID-Launchpad-0.9.0.apk", size=1, digest="sha256:" + "0" * 64)]),
                    files,
                )
            with self.assertRaisesRegex(ValueError, "Only stable releases"):
                pub.missing_assets(dict(draft=True, prerelease=False, assets=[]), files)

    def test_api_success_rejects_malformed_json_with_diagnostic(self):
        result = subprocess.CompletedProcess([], 0, b"{not-json", b"")
        with patch.object(pub.subprocess, "run", return_value=result):
            with self.assertRaisesRegex(ValueError, "returned invalid JSON"):
                pub.api("releases/tags/tag")

    def test_trusted_returns_false_for_deleted_fork_or_malformed_records(self):
        repo = {"full_name": pub.REPO}
        base_run = dict(path=pub.WORKFLOW, status="completed", conclusion="success",
                        repository=repo, head_repository=repo, id=123, head_sha=SHA,
                        event="push", head_branch="main")
        base_item = dict(name=pub.ARTIFACT, expired=False, size_in_bytes=100,
                         workflow_run=dict(id=123, head_sha=SHA))
        self.assertFalse(pub.trusted(dict(base_run, head_repository=None), base_item))
        self.assertFalse(pub.trusted(dict(base_run, repository=None), base_item))
        self.assertFalse(pub.trusted(dict(base_run, head_sha=None), base_item))
        self.assertFalse(pub.trusted(base_run, dict(base_item, workflow_run=None)))
        self.assertFalse(pub.trusted(base_run, dict(base_item, size_in_bytes=True)))
        self.assertFalse(pub.trusted(None, base_item))

    def test_unpack_rejects_non_string_digest_and_oversize_member(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            z = work / "bundle"
            with zipfile.ZipFile(z, "w") as f:
                f.writestr("REVISION", SHA + "\n" + "x")
                f.writestr("release-unsigned.apk", "apk")
                f.writestr("id-launchpad-web.tar.gz", "web")
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                pub.unpack(z, work, None, SHA)
            with self.assertRaisesRegex(ValueError, "Bad input size"):
                pub.unpack(z, work, "sha256:" + pub.digest(z), SHA)


class ActionsPublishTests(unittest.TestCase):
    def test_actions_artifact_requires_the_exact_run_input(self):
        # Oracle: only this run's unexpired unsigned input, exactly once.
        item = dict(id=7, name=pub.ARTIFACT, expired=False, size_in_bytes=100,
                    workflow_run=dict(id=123, head_sha=SHA))
        other = dict(item, id=8, name="id-browser-apps")
        self.assertEqual(pub.actions_artifact([other, item], 123, SHA), item)
        for bad in ([], [other], [item, dict(item, id=9)],
                    [dict(item, expired=True)],
                    [dict(item, workflow_run=dict(id=124, head_sha=SHA))],
                    [dict(item, workflow_run=dict(id=123, head_sha="e" * 40))],
                    [dict(item, size_in_bytes=1 << 31)]):
            with self.assertRaises(ValueError):
                pub.actions_artifact(bad, 123, SHA)

    def test_actions_main_noops_when_channel_already_at_version(self):
        # Oracle: the laptop fallback publishing first turns the
        # Actions publish into a verified no-op, never a re-sign.
        before = dict(schema=1, package=pub.PACKAGE, versionCode=19,
                      versionName="0.11.7", commit=SHA)
        channel = dict(draft=False, prerelease=False,
                       assets=[dict(name="latest.json", size=10, id=1, digest="sha256:" + "0" * 64)])
        with patch.object(pub, "api", side_effect=[{"status": "identical"}, channel]), \
                patch.object(pub, "version_at", return_value=(19, "0.11.7")), \
                patch.object(pub, "read_channel", return_value=before), \
                patch.object(pub, "prepare") as prepare, \
                patch.object(pub, "publish") as publish:
            pub.actions_main(123, SHA)
        prepare.assert_not_called()
        publish.assert_not_called()

    def test_actions_mode_arguments_are_strict(self):
        for argv in (["publish.py", "--actions-run"],
                     ["publish.py", "--actions-run", "12x", "--sha", SHA],
                     ["publish.py", "--actions-run", "123", "--sha", "xyz"],
                     ["publish.py", "--sha", SHA, "--actions-run", "123"],
                     ["publish.py", "extra"]):
            with patch.object(pub.sys, "argv", argv):
                with self.assertRaises(SystemExit):
                    pub.main()

    def test_workflow_signs_in_actions_without_github_secrets(self):
        workflow = (HERE.parents[3] / ".github/workflows/id-explorer-deploy.yml").read_text()
        self.assertIn("android-publish:", workflow)
        self.assertIn("id-token: write", workflow)
        self.assertIn("contents: write", workflow)
        self.assertIn("fetch_signing_secrets.py", workflow)
        self.assertIn("--actions-run", workflow)
        # The signing key must never be staged as a GitHub secret.
        self.assertNotIn("secrets.ANDROID_SIGNING", workflow)
        self.assertNotIn("android-signing.keystore", workflow)


class FetchSigningSecretsTests(unittest.TestCase):
    def test_parse_entries_requires_exactly_the_granted_four(self):
        import fetch_signing_secrets as fetch
        payload = {"entries": [dict(name=name, found=True, value="v-" + name)
                               for name in fetch.NAMES]}
        self.assertEqual(fetch.parse_entries(payload),
                         {name: "v-" + name for name in fetch.NAMES})
        for bad in ({}, {"entries": []},
                    {"entries": payload["entries"][:3]},
                    {"entries": payload["entries"] + [dict(name="other", found=True, value="x")]},
                    {"entries": [dict(e, found=False) for e in payload["entries"]]},
                    {"entries": [dict(e, value="") for e in payload["entries"]]}):
            with self.assertRaises(ValueError):
                fetch.parse_entries(bad)

    def test_write_entries_masks_and_locks_down_files(self):
        import fetch_signing_secrets as fetch
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp) / "signing"
            entries = {name: "fixture-" + name for name in fetch.NAMES}
            with patch("builtins.print") as printed:
                fetch.write_entries(out, entries)
            masked = [call.args[0] for call in printed.call_args_list]
            for value in entries.values():
                self.assertIn(f"::add-mask::{value}", masked)
            self.assertEqual(os.stat(out).st_mode & 0o777, 0o700)
            for name, value in entries.items():
                path = out / name
                self.assertEqual(path.read_text(), value)
                self.assertEqual(os.stat(path).st_mode & 0o777, 0o600)


class FetchSigningSecretsTransportTests(unittest.TestCase):
    def test_get_json_sends_explicit_user_agent_and_surfaces_door_error(self):
        # Oracle: run 52898386829's bare edge 403 must not recur, and a
        # door denial must name its error code without leaking values.
        import io
        import urllib.error
        import fetch_signing_secrets as fetch
        seen = {}

        def ok(request, timeout):
            seen["ua"] = request.get_header("User-agent")
            return io.BytesIO(b'{"value": "token"}')

        with patch.object(fetch.urllib.request, "urlopen", ok):
            self.assertEqual(fetch.get_json("https://example.invalid", "t"), {"value": "token"})
        self.assertIn("id-launchpad-publish", seen["ua"])

        def denied(request, timeout):
            raise urllib.error.HTTPError(
                request.full_url, 403, "Forbidden", {},
                io.BytesIO(b'{"error": "secret_name_denied"}'))

        with patch.object(fetch.urllib.request, "urlopen", denied):
            with self.assertRaisesRegex(ValueError, "HTTP 403: secret_name_denied"):
                fetch.get_json("https://example.invalid", "t")


class SbomAndReceiptTests(unittest.TestCase):
    def test_generate_sbom_fallback_and_receipt_bind_digests(self):
        # Oracle: without syft on PATH, publish.py emits a valid CycloneDX 1.5
        # manifest SBOM and a receipt binding signed APK, web bundle, and SBOM SHA-256.
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            signed = work / "ID-Launchpad-0.9.0.apk"
            web = work / "ID-Launchpad-web-0.9.0.tar.gz"
            signed.write_bytes(b"signed-apk-fixture")
            web.write_bytes(b"web-bundle-fixture")
            with patch("shutil.which", return_value=None):
                sbom_path = pub.generate_sbom(
                    signed, web, 9, "0.9.0", SHA, work / "ID-Launchpad-0.9.0.apk.cdx.json"
                )
            receipt_path = pub.generate_receipt(
                signed, web, sbom_path, 9, "0.9.0", SHA, work / "ID-Launchpad-0.9.0.receipt.json"
            )
            sbom = json.loads(sbom_path.read_text(encoding="utf-8"))
            self.assertEqual(sbom["bomFormat"], "CycloneDX")
            self.assertEqual(sbom["specVersion"], "1.5")
            self.assertEqual(sbom["metadata"]["component"]["name"], pub.PACKAGE)
            self.assertEqual(
                sbom["components"][0]["hashes"][0]["content"],
                pub.digest(signed),
            )
            self.assertEqual(
                sbom["components"][1]["hashes"][0]["content"],
                pub.digest(web),
            )
            receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
            self.assertEqual(receipt["schema"], "id.launchpad.apk.receipt/v1")
            self.assertEqual(receipt["apk"]["sha256"], pub.digest(signed))
            self.assertEqual(receipt["web"]["sha256"], pub.digest(web))
            self.assertEqual(receipt["sbom"]["sha256"], pub.digest(sbom_path))


class ExportDirTests(unittest.TestCase):
    def test_export_dir_cli_parsing_and_3352_rejection(self):
        # Oracle: #3352 strict CLI contract accepts --actions-run RUN_ID --sha SHA [--export-dir DIR]
        # and rejects unknown flags, duplicate --export-dir, empty paths, or flag-like values.
        with patch.object(pub, "actions_main") as actions_main:
            with patch.object(pub.sys, "argv", [
                "publish.py", "--actions-run", "456", "--sha", SHA, "--export-dir", "/tmp/launchpad-out",
            ]):
                pub.main()
        actions_main.assert_called_once_with(456, SHA, export_dir=Path("/tmp/launchpad-out"))

        for bad_argv in (
            ["publish.py", "--export-dir", "/tmp/out"],
            ["publish.py", "--actions-run", "456", "--sha", SHA, "--export-dir"],
            ["publish.py", "--actions-run", "456", "--sha", SHA, "--export-dir", ""],
            ["publish.py", "--actions-run", "456", "--sha", SHA, "--export-dir", "   "],
            ["publish.py", "--actions-run", "456", "--sha", SHA, "--export-dir", "--other"],
            ["publish.py", "--actions-run", "456", "--sha", SHA, "--unknown", "/tmp/out"],
            ["publish.py", "--actions-run", "456", "--sha", SHA, "--export-dir", "/tmp/a", "--export-dir", "/tmp/b"],
        ):
            with self.subTest(argv=bad_argv), patch.object(pub.sys, "argv", bad_argv):
                with self.assertRaises(SystemExit):
                    pub.main()

    def test_actions_main_exports_six_prepared_artifacts_past_tempdir_exit(self):
        # Oracle: when export_dir is given, all 6 prepared files are copied into export_dir
        # before TemporaryDirectory exits and remain readable with exact bytes afterwards.
        name = "0.12.0"
        expected_names = [
            f"ID-Launchpad-{name}.apk",
            f"ID-Launchpad-web-{name}.tar.gz",
            f"ID-Launchpad-{name}.apk.cdx.json",
            f"ID-Launchpad-{name}.receipt.json",
            "SHA256SUMS",
            "latest.json",
        ]
        item = dict(
            id=77,
            name=pub.ARTIFACT,
            expired=False,
            size_in_bytes=128,
            digest="sha256:" + "0" * 64,
            workflow_run=dict(id=999, head_sha=SHA),
        )
        captured_work = {}

        def fake_prepare(work, code, ver_name, sha):
            captured_work["dir"] = work
            files = []
            for fname in expected_names:
                p = work / fname
                p.write_bytes(f"fixture:{fname}:{sha}".encode("utf-8"))
                files.append(p)
            return files

        with tempfile.TemporaryDirectory() as outer:
            export_dir = Path(outer) / "nested" / "launchpad-published"
            with patch.object(pub, "api", side_effect=[
                    {"status": "identical"},
                    None,
                    {"artifacts": [item]},
                ]), \
                    patch.object(pub, "version_at", return_value=(20, name)), \
                    patch.object(pub, "read_channel", return_value=None), \
                    patch.object(pub.subprocess, "run"), \
                    patch.object(pub, "unpack"), \
                    patch.object(pub, "prepare", side_effect=fake_prepare), \
                    patch.object(pub, "publish") as publish_mock:
                pub.actions_main(999, SHA, export_dir=export_dir)
            publish_mock.assert_called_once()
            # TemporaryDirectory must already be cleaned up while exported files persist.
            self.assertFalse(captured_work["dir"].exists())
            self.assertTrue(export_dir.is_dir())
            self.assertEqual(sorted(p.name for p in export_dir.iterdir()), sorted(expected_names))
            for fname in expected_names:
                self.assertEqual(
                    (export_dir / fname).read_bytes(),
                    f"fixture:{fname}:{SHA}".encode("utf-8"),
                )


