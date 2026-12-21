#!/usr/bin/env python3
"""Coverage for the deploy slice-2 invariants (issue #5766).

Oracle: doc/2026-11-04_deployment-architecture-services-layer.md §4.1,
§4.2 and §4.6, plus the issue text. The invariants under test:

- A rendered systemd unit (or launchd plist) points at the target's
  per-service nix profile `current` link, never at a bare package
  path, so a generation flip is a profile repoint and the rendered
  file is identical for every generation of the same definition.
- The generation log is append-only; current/previous generations are
  the fold of its activation events, and rollback selects the
  previous DISTINCT generation — repointing, never rebuilding — and
  is refused when fewer than two distinct generations were current.
- `deploy <target> --dry-run` prints the §4.1 plan in order (build,
  profile install, unit write, reload, restart only that unit,
  health check, flip-back, log append) and creates no state.
- Status reports the folded current/previous generations and the
  health verdict for the target's healthCheck URL (or that no check
  is defined).

Stdlib-only, deterministic. CLI cases run deploy.py as a subprocess
against a fixture registry in a temp state dir.

Usage: test_deploy_slice2.py [path-to-deploy.py]
"""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest

DEPLOY_PATH = (
    sys.argv[1]
    if len(sys.argv) > 1
    else os.path.join(os.path.dirname(os.path.abspath(__file__)), "deploy.py")
)

spec = importlib.util.spec_from_file_location("deploy", DEPLOY_PATH)
deploy = importlib.util.module_from_spec(spec)
spec.loader.exec_module(deploy)

DEFN = {
    "package": "/nix/store/aaa-svc-1.0",
    "entryPoint": "bin/svc",
    "args": ["--port", "8080", "--greeting", "hello world"],
    "environment": {"MODE": "prod", "PCT": "100%"},
    "secrets": ["svc.api-key"],
    "user": "svcuser",
    "ports": [8080],
    "restart": "on-failure",
    "healthCheck": "http://127.0.0.1:8080/health",
    "targets": ["laptop"],
    "class": "systemd",
}
BASE = "/profiles"


def record(state, gen, artifact, action="deploy", result="activated"):
    return deploy.record_generation(
        "svc",
        artifact=artifact,
        source_rev=f"rev{gen}",
        actor="tester",
        action=action,
        generation=gen,
        result=result,
        at=f"2026-11-08T00:0{gen}:00Z",
        explicit_state=state,
    )


class RenderTests(unittest.TestCase):
    def test_systemd_renders_best_effort_prestart_and_wrapper_prefix(self):
        # Oracle: M4 must preserve the live pm-aggregator unit's
        # ExecStartPre refresh (ignore failure) and sigterm-witness wrapper
        # when deploy points the final program at its per-service profile.
        # The active source is nixos/services/pm-stack/default.nix.
        defn = dict(
            DEFN,
            execStartPre=[
                {
                    "argv": ["/home/user/.local/bin/fleet-feed-oc-password.sh"],
                    "ignoreFailure": True,
                }
            ],
            execStartPrefix=[
                "/nix/store/witness/bin/sigterm-witness",
                "--log",
                "/home/user/.local/state/pm-aggregator/sigterm-witness.log",
                "/nix/store/coreutils/bin/env",
                "PM_AGG_HOSTS=127.0.0.1",
                "PM_AGG_PORT=14870",
                "PM_AGG_FRESHNESS_PORT=14871",
            ],
        )

        unit = deploy.render_unit("pm-aggregator", defn, base=BASE)

        self.assertIn(
            "ExecStartPre=-/home/user/.local/bin/fleet-feed-oc-password.sh", unit
        )
        self.assertIn(
            "ExecStart=/nix/store/witness/bin/sigterm-witness --log "
            "/home/user/.local/state/pm-aggregator/sigterm-witness.log "
            "/nix/store/coreutils/bin/env PM_AGG_HOSTS=127.0.0.1 "
            "PM_AGG_PORT=14870 PM_AGG_FRESHNESS_PORT=14871 "
            "/profiles/pm-aggregator/current/bin/svc --port 8080 "
            '--greeting "hello world"',
            unit,
        )
        self.assertEqual(deploy.validate({"pm-aggregator": defn}), [])

    def test_systemd_renders_backend_readiness_poststart(self):
        # Oracle: the active socket-proxied pm-aggregator unit waits for
        # its private backend port before systemd considers it ready.
        defn = dict(
            DEFN,
            execStartPost=[
                {
                    "argv": ["/bin/bash", "/nix/store/backend-ready.sh", "14870", "30"],
                    "ignoreFailure": False,
                }
            ],
        )
        unit = deploy.render_unit("pm-aggregator", defn, base=BASE)
        self.assertIn(
            "ExecStartPost=/bin/bash /nix/store/backend-ready.sh 14870 30", unit
        )
        self.assertEqual(deploy.validate({"pm-aggregator": defn}), [])

    def test_unit_renders_working_directory_and_environment_files(self):
        # Oracle: the existing NixOS pm-aggregator unit's systemd
        # WorkingDirectory and EnvironmentFile inputs must survive the
        # deploy-generation renderer without putting file contents in
        # the registry.
        defn = dict(
            DEFN,
            workingDirectory="/home/user/pm stack",
            environmentFiles=[
                "/home/user/.local/state/pm-aggregator/.env",
                "-/home/user/.local/state/opencode/mistral-api-key.env",
            ],
        )
        unit = deploy.render_unit("svc", defn, base=BASE)
        self.assertIn('WorkingDirectory="/home/user/pm stack"', unit)
        self.assertIn(
            "EnvironmentFile=/home/user/.local/state/pm-aggregator/.env", unit
        )
        self.assertIn(
            "EnvironmentFile=-/home/user/.local/state/opencode/mistral-api-key.env",
            unit,
        )
        self.assertEqual(deploy.validate({"svc": defn}), [])

    def test_unit_location_fields_reject_relative_or_multiline_paths(self):
        # Oracle: each path must remain one absolute systemd directive;
        # invalid paths cannot inject another unit setting.
        for field, value in (
            ("workingDirectory", "relative/path"),
            ("workingDirectory", "/tmp/run\nEnvironment=EVIL=1"),
            ("environmentFiles", ["relative.env"]),
            ("environmentFiles", ["/tmp/run\nEnvironment=EVIL=1"]),
        ):
            with self.subTest(field=field, value=value):
                errors = deploy.validate({"svc": dict(DEFN, **{field: value})})
                self.assertTrue(
                    any(field in error for error in errors),
                    f"expected {field} validation error, got {errors!r}",
                )

    def test_unit_location_fields_are_systemd_only(self):
        # Oracle: launchd and Cloudflare renderers cannot silently ignore
        # systemd-only working-directory or EnvironmentFile settings.
        defn = dict(
            DEFN,
            **{
                "class": "launchd",
                "workingDirectory": "/home/user/state",
                "environmentFiles": ["/home/user/state/.env"],
            },
        )
        errors = deploy.validate({"svc": defn})
        self.assertTrue(
            any("require a systemd or sandbox class" in error for error in errors),
            errors,
        )

    def test_unit_points_at_profile_current_link(self):
        unit = deploy.render_unit("svc", DEFN, base=BASE)
        self.assertIn(
            "ExecStart=/profiles/svc/current/bin/svc --port 8080 "
            '--greeting "hello world"',
            unit,
        )
        self.assertNotIn("/nix/store/aaa-svc-1.0/bin/svc", unit)
        self.assertIn("User=svcuser", unit)
        self.assertIn("Restart=on-failure", unit)

    def test_unit_environment_quoting_escapes_percent(self):
        unit = deploy.render_unit("svc", DEFN, base=BASE)
        self.assertIn('Environment="PCT=100%%"', unit)
        self.assertIn("Environment=MODE=prod", unit)
        self.assertIn(
            "# secrets resolved by name at activation time: svc.api-key", unit
        )

    def test_unit_start_limit_fields_render_in_their_sections(self):
        # Oracle: systemd.unit(5) / systemd.service(5) directive
        # placement — StartLimitIntervalSec belongs to [Unit],
        # RestartSec to [Service] — and issue #15533: the broker-class
        # daemons must not be able to die permanently to systemd's
        # default start limit (5 starts per 10s, 100ms restart delay)
        # during a boot-window failure cascade.
        unit = deploy.render_unit(
            "svc",
            dict(DEFN, restartDelaySec=5, startLimitIntervalSec=0),
            base=BASE,
        )
        unit_section, _, service_section = unit.partition("[Service]")
        self.assertIn("StartLimitIntervalSec=0", unit_section)
        self.assertIn("RestartSec=5", service_section)

    def test_unit_without_start_limit_fields_keeps_manager_defaults(self):
        # Oracle: #15533 acceptance — no behavior change for a
        # definition that does not opt in; the rendered unit carries
        # neither directive, so systemd's defaults apply exactly as
        # before this field existed.
        unit = deploy.render_unit("svc", DEFN, base=BASE)
        self.assertNotIn("StartLimitIntervalSec", unit)
        self.assertNotIn("RestartSec", unit)

    def test_unit_render_is_generation_independent(self):
        # The flip-is-a-repoint invariant: the rendered unit cannot
        # depend on which generation is current.
        self.assertEqual(
            deploy.render_unit("svc", DEFN, base=BASE),
            deploy.render_unit(
                "svc", dict(DEFN, package="/nix/store/zzz-svc-2.0"), base=BASE
            ),
        )

    def test_unit_kill_signal_renders_in_service_section(self):
        # Oracle: the relay kit's unit (pkgs/id/tests/fixtures/relay/
        # iroh-relay.service) — the relay ignores SIGTERM and exits
        # cleanly on SIGINT, so a registry entry that deploys the
        # relay must be able to carry the kit unit's KillSignal.
        # Issue #14719, slice 2: KillSignal=SIGINT is a [Service]
        # directive, alongside RestartSec.
        unit = deploy.render_unit("svc", dict(DEFN, killSignal="SIGINT"), base=BASE)
        _, _, service_section = unit.partition("[Service]")
        self.assertIn("KillSignal=SIGINT", service_section)
        self.assertIn("Restart=on-failure", service_section)

    def test_unit_without_kill_signal_carries_no_kill_signal(self):
        # No behavior change for a definition that does not opt in.
        unit = deploy.render_unit("svc", DEFN, base=BASE)
        self.assertNotIn("KillSignal", unit)

    def test_plist_stub_points_at_profile_current_link(self):
        plist = deploy.render_plist("svc", DEFN, base=BASE)
        self.assertIn("<string>com.developing-today.deploy.svc</string>", plist)
        self.assertIn("<string>/profiles/svc/current/bin/svc</string>", plist)
        self.assertIn("<true/>", plist)  # KeepAlive for restart != "no"
        no_restart = deploy.render_plist("svc", dict(DEFN, restart="no"), base=BASE)
        self.assertIn("<false/>", no_restart)


class StartLimitValidationTests(unittest.TestCase):
    # Oracle: deploy.py's validation contract — the two #15533 fields
    # are optional integers in range (0 is a real value for
    # startLimitIntervalSec: systemd's "disable rate limiting"), and
    # anything else is reported by field name.

    def errors(self, **overrides):
        return deploy.validate({"svc": dict(DEFN, **overrides)})

    def test_valid_values_pass(self):
        self.assertEqual(self.errors(restartDelaySec=5, startLimitIntervalSec=0), [])
        self.assertEqual(self.errors(restartDelaySec=0), [])
        self.assertEqual(self.errors(startLimitIntervalSec=86400), [])

    def test_out_of_range_and_wrong_type_fail_by_field(self):
        for field, bad in [
            ("restartDelaySec", -1),
            ("restartDelaySec", 3601),
            ("restartDelaySec", "5"),
            ("restartDelaySec", True),
            ("startLimitIntervalSec", -1),
            ("startLimitIntervalSec", 86401),
            ("startLimitIntervalSec", "0"),
            ("startLimitIntervalSec", False),
        ]:
            errors = self.errors(**{field: bad})
            self.assertTrue(errors, f"{field}={bad!r} must be rejected")
            self.assertIn(field, errors[0])


class KillSignalValidationTests(unittest.TestCase):
    # Oracle: deploy.py's validation contract — killSignal (#14719
    # slice 2) is an optional systemd signal name ("SIG" + capitals),
    # rendered verbatim into the unit file, so anything that is not
    # exactly a signal name (lowercase, blank, smuggled directives,
    # wrong type) is reported by field name.

    def errors(self, **overrides):
        return deploy.validate({"svc": dict(DEFN, **overrides)})

    def test_valid_values_pass(self):
        self.assertEqual(self.errors(killSignal="SIGINT"), [])
        self.assertEqual(self.errors(killSignal="SIGTERM"), [])

    def test_bad_values_fail_by_field(self):
        for bad in [
            "sigint",
            "SIGINT\nExecStart=/bin/evil",
            "SIGINT; rm -rf /",
            "",
            "TERM",
            5,
            True,
            None,
        ]:
            errors = self.errors(killSignal=bad)
            self.assertTrue(errors, f"killSignal={bad!r} must be rejected")
            self.assertIn("killSignal", errors[0])


class ProcessWrapperValidationTests(unittest.TestCase):
    # Oracle: systemd ExecStartPre and ExecStart argv are directives,
    # not shell snippets. The deploy registry must accept explicit argv
    # only, preserve the optional-failure bit, and reject multiline input.

    def errors(self, **overrides):
        return deploy.validate({"svc": dict(DEFN, **overrides)})

    def test_valid_prestart_and_wrapper_prefix_pass(self):
        self.assertEqual(
            self.errors(
                execStartPre=[{"argv": ["/bin/refresh"], "ignoreFailure": True}],
                execStartPrefix=["/bin/witness", "--log", "/var/log/witness.log"],
            ),
            [],
        )

    def test_prestart_and_prefix_reject_invalid_shapes(self):
        cases = [
            (
                "execStartPre",
                [
                    {
                        "argv": ["/bin/refresh\nExecStart=/bin/evil"],
                        "ignoreFailure": True,
                    }
                ],
            ),
            ("execStartPre", [{"argv": ["/bin/refresh"], "ignoreFailure": "yes"}]),
            (
                "execStartPost",
                [{"argv": ["/bin/ready"], "ignoreFailure": True, "extra": "bad"}],
            ),
            (
                "execStartPre",
                [{"argv": ["/bin/refresh"], "ignoreFailure": True, "shell": True}],
            ),
            ("execStartPrefix", ["/bin/witness\nExecStart=/bin/evil"]),
        ]
        for field, value in cases:
            with self.subTest(field=field, value=value):
                errors = self.errors(**{field: value})
                self.assertTrue(errors, f"{field}={value!r} must be rejected")
                self.assertTrue(any(field in error for error in errors), errors)

    def test_prestart_and_prefix_are_systemd_only(self):
        errors = deploy.validate(
            {
                "svc": dict(
                    DEFN,
                    **{
                        "class": "launchd",
                        "execStartPre": [
                            {"argv": ["/bin/refresh"], "ignoreFailure": True}
                        ],
                    },
                )
            }
        )
        self.assertTrue(
            any("require a systemd class" in error for error in errors), errors
        )


class GenerationLogTests(unittest.TestCase):
    def test_round_trip_and_fold(self):
        with tempfile.TemporaryDirectory() as state:
            record(state, 1, "/nix/store/aaa-svc-1.0")
            record(state, 2, "/nix/store/bbb-svc-1.1")
            entries = deploy.read_generations("svc", state)
            self.assertEqual([e["generation"] for e in entries], [1, 2])
            current, previous = deploy.current_previous(entries)
            self.assertEqual(current["generation"], 2)
            self.assertEqual(previous["generation"], 1)
            self.assertEqual(deploy.next_generation_id(entries), 3)

    def test_rollback_fold_makes_previous_current(self):
        with tempfile.TemporaryDirectory() as state:
            record(state, 1, "/nix/store/aaa-svc-1.0")
            record(state, 2, "/nix/store/bbb-svc-1.1")
            record(
                state,
                1,
                "/nix/store/aaa-svc-1.0",
                action="rollback",
                result="rolled-back",
            )
            current, previous = deploy.current_previous(
                deploy.read_generations("svc", state)
            )
            self.assertEqual(current["generation"], 1)
            self.assertEqual(previous["generation"], 2)

    def test_empty_log_has_no_current(self):
        with tempfile.TemporaryDirectory() as state:
            self.assertEqual(deploy.read_generations("svc", state), [])
            self.assertEqual(deploy.current_previous([]), (None, None))

    def test_malformed_log_line_is_named(self):
        with tempfile.TemporaryDirectory() as state:
            record(state, 1, "/nix/store/aaa-svc-1.0")
            with open(
                deploy.generations_path("svc", state), "a", encoding="utf-8"
            ) as fh:
                fh.write("not json\n")
            with self.assertRaises(ValueError) as ctx:
                deploy.read_generations("svc", state)
            self.assertIn("line 2", str(ctx.exception))


class PlanTests(unittest.TestCase):
    def test_deploy_plan_order_and_flip_back(self):
        with tempfile.TemporaryDirectory() as state:
            record(state, 1, "/nix/store/aaa-svc-1.0")
            entries = deploy.read_generations("svc", state)
            steps = deploy.plan_deploy("svc", DEFN, entries, base=BASE)
            text = "\n".join(steps)
            order = [
                text.index("build the service package"),
                text.index("install generation 2 into the profile"),
                text.index("write the unit svc.service"),
                text.index("daemon-reload"),
                text.index("restart only svc.service"),
                text.index("health check"),
                text.index("flip the profile back to generation 1"),
                text.index("append generation 2 to the generation log"),
            ]
            self.assertEqual(order, sorted(order))
            self.assertIn("nix-env --profile /profiles/svc --set", text)

    def test_deploy_plan_refuses_other_classes(self):
        # #16239 item 1: cloudflare is now a generic activation class
        # (it has a plan renderer); container still does not.
        cf = dict(DEFN, **{"class": "container"})
        self.assertIsNone(deploy.plan_deploy("svc", cf, [], base=BASE))

    def test_rollback_plan_selects_previous_without_rebuild(self):
        with tempfile.TemporaryDirectory() as state:
            record(state, 1, "/nix/store/aaa-svc-1.0")
            record(state, 2, "/nix/store/bbb-svc-1.1")
            steps, error = deploy.plan_rollback(
                "svc", DEFN, deploy.read_generations("svc", state), base=BASE
            )
            self.assertIsNone(error)
            text = "\n".join(steps)
            self.assertIn("repoint the profile /profiles/svc at generation 1", text)
            self.assertIn("no rebuild", text)
            self.assertIn("restart only svc.service", text)

    def test_rollback_refused_with_one_generation(self):
        with tempfile.TemporaryDirectory() as state:
            record(state, 1, "/nix/store/aaa-svc-1.0")
            steps, error = deploy.plan_rollback(
                "svc", DEFN, deploy.read_generations("svc", state), base=BASE
            )
            self.assertIsNone(steps)
            self.assertIn("only one generation", error)

    def test_rollback_refused_with_no_generations(self):
        steps, error = deploy.plan_rollback("svc", DEFN, [], base=BASE)
        self.assertIsNone(steps)
        self.assertIn("no generations recorded", error)


class StatusTests(unittest.TestCase):
    def test_status_reports_fold_and_unprobed_health(self):
        with tempfile.TemporaryDirectory() as state:
            record(state, 1, "/nix/store/aaa-svc-1.0")
            record(state, 2, "/nix/store/bbb-svc-1.1")
            out = deploy.format_status(
                "svc", DEFN, deploy.read_generations("svc", state)
            )
            self.assertIn("current: generation 2 (source rev rev2", out)
            self.assertIn("previous: generation 1 (source rev rev1", out)
            self.assertIn("(not probed)", out)

    def test_status_no_healthcheck_defined(self):
        out = deploy.format_status("svc", dict(DEFN, healthCheck=None), [])
        self.assertIn("current: none recorded", out)
        self.assertIn("health: not checked (no healthCheck defined)", out)

    def test_status_health_verdicts(self):
        out = deploy.format_status("svc", DEFN, [], health=(True, "HTTP 200"))
        self.assertIn("-> ok (HTTP 200)", out)
        out = deploy.format_status("svc", DEFN, [], health=(False, "HTTP 500"))
        self.assertIn("-> FAILED (HTTP 500)", out)


class CliTests(unittest.TestCase):
    def run_cli(self, state, *argv):
        registry = {"svc": DEFN}
        reg_path = os.path.join(state, "registry.json")
        with open(reg_path, "w", encoding="utf-8") as fh:
            json.dump(registry, fh)
        env = dict(os.environ, DEPLOY_STATE_DIR=state)
        return subprocess.run(
            [sys.executable, DEPLOY_PATH, "--registry", reg_path, *argv],
            capture_output=True,
            text=True,
            env=env,
            timeout=30,
        )

    def test_dry_run_prints_plan_and_creates_no_state(self):
        with tempfile.TemporaryDirectory() as state:
            proc = self.run_cli(state, "svc", "--dry-run")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("no changes made", proc.stdout)
            self.assertIn("install generation 1 into the profile", proc.stdout)
            self.assertFalse(os.path.exists(os.path.join(state, "generations")))

    def test_real_deploy_attempts_activation_and_records_failure(self):
        # Slice 3 replaced the refusal with real activation: with no
        # reachable systemctl (PATH emptied) the deploy must fail
        # non-zero, flip back, and append a deploy_failed entry —
        # never pretend success and never crash.
        with tempfile.TemporaryDirectory() as state:
            registry = {"svc": DEFN}
            reg_path = os.path.join(state, "registry.json")
            with open(reg_path, "w", encoding="utf-8") as fh:
                json.dump(registry, fh)
            env = dict(
                os.environ,
                DEPLOY_STATE_DIR=state,
                DEPLOY_PROFILE_BASE=os.path.join(state, "profiles"),
                DEPLOY_UNIT_DIR=os.path.join(state, "units"),
                PATH=state,
            )
            proc = subprocess.run(
                [sys.executable, DEPLOY_PATH, "--registry", reg_path, "svc"],
                capture_output=True,
                text=True,
                env=env,
                timeout=30,
            )
            self.assertEqual(proc.returncode, 1, proc.stderr)
            self.assertIn("FAILED", proc.stderr)
            entries = deploy.read_generations("svc", state)
            self.assertEqual(len(entries), 1)
            self.assertEqual(entries[0]["action"], "deploy_failed")

    def test_cli_rollback_dry_run_refused_with_one_generation(self):
        with tempfile.TemporaryDirectory() as state:
            record(state, 1, "/nix/store/aaa-svc-1.0")
            proc = self.run_cli(state, "svc", "rollback", "--dry-run")
            self.assertEqual(proc.returncode, 1)
            self.assertIn("only one generation", proc.stderr)

    def test_cli_status_reads_seeded_log(self):
        with tempfile.TemporaryDirectory() as state:
            record(state, 1, "/nix/store/aaa-svc-1.0")
            record(state, 2, "/nix/store/bbb-svc-1.1")
            # healthCheck points at a closed port: status still exits 0
            # and reports the FAILED verdict — status is the audit surface.
            proc = self.run_cli(state, "svc", "status")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("current: generation 2", proc.stdout)
            self.assertIn("health: http://127.0.0.1:8080/health -> FAILED", proc.stdout)

    def test_cli_unknown_target(self):
        with tempfile.TemporaryDirectory() as state:
            proc = self.run_cli(state, "nope", "status")
            self.assertEqual(proc.returncode, 1)
            self.assertIn("unknown target", proc.stderr)

    def test_cli_rejects_invalid_target_shape(self):
        with tempfile.TemporaryDirectory() as state:
            bad_defn = dict(DEFN, targets=["bad target"])
            registry = {"svc": bad_defn}
            reg_path = os.path.join(state, "registry.json")
            with open(reg_path, "w", encoding="utf-8") as fh:
                json.dump(registry, fh)
            env = dict(os.environ, DEPLOY_STATE_DIR=state)
            proc = subprocess.run(
                [sys.executable, DEPLOY_PATH, "--registry", reg_path, "list"],
                capture_output=True,
                text=True,
                env=env,
                timeout=30,
            )
            self.assertEqual(proc.returncode, 1)
            self.assertIn("targets must be host/class names matching", proc.stderr)


if __name__ == "__main__":
    unittest.main(argv=[sys.argv[0]])
