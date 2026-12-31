#!/usr/bin/env python3
"""Fail-closed argument and wiring contract for the d1-gateway U6 slice.

Oracle: U6 / design #14134 §3.4 — ordinary main-branch deploys call the
shared staged version helper, which leaves the old version at 100% until
/version reports the merge SHA. The d1 deploy entry point must reject
unaccounted arguments before checking credentials or performing effects.
The shared helper's success/failure fixture is tested separately by
scripts/tests/test_cf_worker_version_release.py.
"""

import os
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEPLOY = ROOT / "pkgs" / "d1-gateway" / "worker" / "deploy.sh"
WORKFLOW = ROOT / ".github" / "workflows" / "d1-gateway-deploy.yml"
VERSION_ID = "11111111-1111-4111-8111-111111111111"


class D1GatewayReleaseContractTest(unittest.TestCase):
    def run_deploy(self, *args):
        env = dict(os.environ)
        env.pop("CLOUDFLARE_API_TOKEN", None)
        env.pop("CLOUDFLARE_ACCOUNT_ID", None)
        env.pop("D1_GATEWAY_PKG", None)
        return subprocess.run(
            ["bash", str(DEPLOY), *args],
            cwd=ROOT,
            env=env,
            capture_output=True,
            text=True,
        )

    def test_unknown_argument_is_usage_error_before_secrets_or_effects(self):
        result = self.run_deploy("--unknown")
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertIn("unexpected argument", result.stderr)
        self.assertNotIn("CLOUDFLARE_API_TOKEN is required", result.stderr)

    def test_stray_argument_after_rollback_id_is_rejected(self):
        result = self.run_deploy("--deploy-version", VERSION_ID, "--extra")
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertIn("unexpected argument", result.stderr)
        self.assertNotIn("CLOUDFLARE_API_TOKEN is required", result.stderr)

    def test_deployment_list_failure_never_falls_back_to_direct_deploy(self):
        import tempfile

        with tempfile.TemporaryDirectory(prefix="d1-gateway-release-contract-") as tmp:
            root = Path(tmp)
            fake_bin = root / "bin"
            fake_bin.mkdir()
            package = root / "package"
            package.mkdir()
            (package / "wrangler.jsonc").write_text('{"name":"d1-gateway"}\n')
            cf_log = root / "cf.log"
            cf = fake_bin / "cf"
            module = root / "cf-module"
            module.mkdir()
            modules = root / "node_modules"
            for dep in ("vite", "@cloudflare/vite-plugin"):
                (modules / dep).mkdir(parents=True)
                (modules / dep / "package.json").write_text("{}")
            cf.write_text(
                "#!/usr/bin/env bash\n"
                '[[ node_modules/cf -ef "$D1_GATEWAY_CF_MODULE" ]] || exit 8\n'
                '[[ node_modules/vite -ef "$D1_GATEWAY_MODULES/vite" ]] || exit 8\n'
                '[[ node_modules/@cloudflare/vite-plugin -ef "$D1_GATEWAY_MODULES/@cloudflare/vite-plugin" ]] || exit 8\n'
                'printf \'%s\\n\' "$*" >> "$CF_LOG"\n'
                "if [[ \"$1 $2 $3\" == 'workers deployments list' ]]; then exit 7; fi\n"
                "if [[ \"$1\" == deploy ]]; then echo 'Current Version ID: 33333333-3333-4333-8333-333333333333'; exit 0; fi\n"
                "exit 0\n"
            )
            cf.chmod(0o755)
            curl = fake_bin / "curl"
            curl.write_text(
                "#!/usr/bin/env bash\n"
                'for arg in "$@"; do if [[ "$arg" == \'%{http_code}\' ]]; then echo 404; exit 0; fi; done\n'
                'printf \'{"version":"%s"}\' "$GITHUB_SHA"\n'
            )
            curl.chmod(0o755)
            sleep = fake_bin / "sleep"
            sleep.write_text("#!/usr/bin/env bash\nexit 0\n")
            sleep.chmod(0o755)
            env = dict(os.environ)
            env.update(
                {
                    "CLOUDFLARE_API_TOKEN": "fixture-token",
                    "CLOUDFLARE_ACCOUNT_ID": "fixture-account",
                    "D1_GATEWAY_PKG": str(package),
                    "D1_GATEWAY_CF_MODULE": str(module),
                    "D1_GATEWAY_MODULES": str(modules),
                    "GITHUB_SHA": "a" * 40,
                    "CF_LOG": str(cf_log),
                    "PATH": str(fake_bin) + ":" + env.get("PATH", ""),
                }
            )
            result = subprocess.run(
                ["bash", str(DEPLOY)], cwd=ROOT, env=env, capture_output=True, text=True
            )
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn("cannot read the current deployment", result.stderr)
            self.assertIn("workers deployments list", cf_log.read_text())
            self.assertNotIn("deployments create", cf_log.read_text())
            self.assertNotIn("versions create", cf_log.read_text())

    def test_normal_deploy_uses_the_shared_staged_commit_gate(self):
        source = DEPLOY.read_text()
        self.assertIn("cf-worker-version-release.sh", source)
        self.assertIn('--cf-bin "$cf_bin"', source)
        self.assertNotIn("wrangler_bin", source)
        self.assertNotIn("--wrangler-bin", source)
        self.assertIn('worker="d1-gateway"', source)
        self.assertIn('--worker "$worker"', source)
        self.assertIn("/version", source)
        self.assertIn("GITHUB_OUTPUT", source)
        deploy_nix = (
            ROOT / "pkgs" / "d1-gateway" / "worker" / "deploy.nix"
        ).read_text()
        self.assertIn("python3", deploy_nix)

    def test_deploy_call_supplies_repository_cf(self):
        wiring = (ROOT / "lib" / "default.nix").read_text()
        start = wiring.index("d1GatewayDeploy = pkgs.callPackage")
        call = wiring[start : wiring.index("\n      };", start)]
        self.assertIn("cf = pkgs.callPackage ../pkgs/cf", call)
        self.assertNotIn("wrangler", call)

    def test_main_push_workflow_runs_release_contract_before_deploy(self):
        workflow = WORKFLOW.read_text()
        self.assertIn("branches: [main]", workflow)
        test_step = workflow.index(
            "run: python3 scripts/tests/test_d1_gateway_release.py"
        )
        build_step = workflow.index("run: nix build .#d1Gateway .#d1GatewayDeploy")
        deploy_step = workflow.index(
            '        run: |\n          if [ -n "${ROLLBACK_VERSION:-}" ]'
        )
        self.assertLess(test_step, build_step)
        install_step = workflow.index("run: npm ci --ignore-scripts")
        self.assertLess(build_step, install_step)
        self.assertLess(install_step, deploy_step)
        self.assertIn(".github/scripts/record-worker-deploy.sh", workflow)


if __name__ == "__main__":
    unittest.main(verbosity=2)
