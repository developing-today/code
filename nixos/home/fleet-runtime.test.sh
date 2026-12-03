#!/usr/bin/env bash
# Check the laptop Fleet consumers against the root flake packages.
# Oracle: evaluated NixOS/Home Manager entries resolve to the exact
# root-flake binaries and both shell and systemd user environments carry
# the reviewed amd-6 machine identity, live registry path, and placement
# record inputs. The generated record inputs are package paths, not copied
# binaries or inferred machine identity.
# Command line: no arguments.
set -euo pipefail

if [ "$#" -ne 0 ]; then
  echo "usage: fleet-runtime.test.sh" >&2
  exit 2
fi

fleet_out="$(nix eval --raw .#packages.x86_64-linux.fleet.outPath)"
fleet_bin="$fleet_out/bin/fleet"

cli_link="$(nix eval --raw '.#nixosConfigurations.amd.config.home-manager.users.user.home.file.".local/bin/fleet".source')"
[ "$cli_link" = "$fleet_bin" ] || {
  echo "FAIL: ~/.local/bin/fleet resolves to $cli_link, expected $fleet_bin" >&2
  exit 1
}
tools_link="$(nix eval --raw '.#nixosConfigurations.amd.config.home-manager.users.user.home.file."tools/fleet".source')"
[ "$tools_link" = "$fleet_bin" ] || {
  echo "FAIL: ~/tools/fleet resolves to $tools_link, expected $fleet_bin" >&2
  exit 1
}

assert_exec() {
  attr="$1"
  args="$2"
  expected="$fleet_bin $args"
  actual="$(nix eval --json ".#nixosConfigurations.amd.config.home-manager.users.user.systemd.user.services.${attr}.Service.ExecStart" | jq -r 'if type == "array" then join(" ") else . end')"
  [ "$actual" = "$expected" ] || {
    echo "FAIL: ${attr}.ExecStart is $actual, expected $expected" >&2
    exit 1
  }
}

assert_exec fleet-gh-cache "gh cache-serve"
assert_exec queue-broker "serve queue-broker"
assert_exec secrets-broker "serve secrets-broker"

# The brokers keep their CPU share under lane load (#13894 cause 2).
for attr in queue-broker secrets-broker; do
  weight="$(nix eval --json ".#nixosConfigurations.amd.config.home-manager.users.user.systemd.user.services.${attr}.Service.CPUWeight")"
  [ "$weight" = "900" ] || {
    echo "FAIL: ${attr}.CPUWeight is $weight, expected 900" >&2
    exit 1
  }
done

for service in queue-coverage-reconcile laptop-backups; do
  package_out="$(nix eval --raw ".#nixosConfigurations.amd.config.home-manager.users.user.services.${service}.fleetPackage.outPath")"
  [ "$package_out" = "$fleet_out" ] || {
    echo "FAIL: ${service} uses $package_out, expected $fleet_out" >&2
    exit 1
  }
done

machine_placement_out="$(nix eval --raw .#packages.x86_64-linux.fleet-machine-placement.outPath)"
machine_placement_bin="$machine_placement_out/bin/fleet-machine-placement"
placement_record_out="$(nix eval --raw .#packages.x86_64-linux.fleet-placement-record.outPath)"
placement_record_bin="$placement_record_out/bin/placement-record"
registry_path="/home/user/git/code/doc/fleet-machine-registry.yaml"
policy_path="/home/user/git/code/doc/2026-11-03T15-10-56Z_design_task-placement-framework-v1/placement-policy.yaml"
placement_log="/home/user/.local/state/fleet/placement-records.jsonl"

assert_variable() {
  scope="$1"
  name="$2"
  expected="$3"
  actual="$(nix eval --raw ".#nixosConfigurations.amd.config.home-manager.users.user.${scope}.${name}")"
  [ "$actual" = "$expected" ] || {
    echo "FAIL: ${scope}.${name} is $actual, expected $expected" >&2
    exit 1
  }
}

for scope in home.sessionVariables systemd.user.sessionVariables; do
  assert_variable "$scope" FLEET_MACHINE_PLACEMENT_REGISTRY "$registry_path"
  assert_variable "$scope" FLEET_MACHINE_PLACEMENT_BIN "$machine_placement_bin"
  assert_variable "$scope" FLEET_MACHINE_ID "amd-6"
  assert_variable "$scope" FLEET_PLACEMENT_POLICY "$policy_path"
  assert_variable "$scope" FLEET_PLACEMENT_RECORD_BIN "$placement_record_bin"
  assert_variable "$scope" FLEET_PLACEMENT_LOG "$placement_log"
done

echo "PASS: laptop Fleet CLI, broker services, queue coverage, and machine-aware queue placement use the root-flake packages and reviewed amd-6 configuration"
