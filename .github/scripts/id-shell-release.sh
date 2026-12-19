#!/usr/bin/env bash
# id shell release snapshot (#12819): gate, build and package one shell
# for one platform, with the granular per-app, per-platform tag scheme
# from the Q3 ruling on #6297 (releases ship per platform as each is
# ready).
#
# Tag scheme: <app>/<platform>/v<version>, e.g.
#   id-native-shell/linux-x86_64/v0.1.0
# the monorepo prefix convention of mcpx-release (mcpx/vX.Y.Z), one level
# deeper so each platform of each shell ships on its own.
#
# Steps, all fail-closed:
#   1. gate: the shell's own test check, then the shell conformance suite
#      (`id world contract --check-suite contract/shell-suite.v1.json`),
#      which fails on any shell whose recorded session misses its
#      capability statement;
#   2. build: the shell's flake package for the platform's Nix system;
#   3. package: the package's runtime closure as a zstd-compressed
#      `nix-store --export` stream, the store path it installs, a SHA-256
#      sums file, and a short INSTALL note.
#
# This script never tags or publishes. The workflow that runs it uploads
# OUTDIR as a workflow artifact (a snapshot); publishing a release joins
# release-gate.sh when tag-push releases are re-armed (ci-policy.md).
#
# Argument contract: `APP PLATFORM OUTDIR` or `--plan APP PLATFORM`;
# unknown flags, missing values, and extra positionals fail before any
# subprocess or filesystem reads.
#
# Usage: id-shell-release.sh APP PLATFORM OUTDIR
#        id-shell-release.sh --plan APP PLATFORM   (print tag/asset names only)
set -euo pipefail

usage() {
  echo "usage: id-shell-release.sh [--plan] APP PLATFORM [OUTDIR]" >&2
  exit 2
}

plan_only=0
if [[ ${1:-} == "--plan" ]]; then
  plan_only=1
  shift
elif [[ ${1:-} == -* ]]; then
  # %q on caller-controlled values: a newline-bearing argument/env
  # value echoed raw forges a PASS verdict line (#24163, cf. #23863).
  printf 'id-shell-release: unknown argument %q\n' "$1" >&2
  usage
fi
if [[ $plan_only == 1 ]]; then
  [[ $# == 2 ]] || usage
else
  [[ $# == 3 ]] || usage
fi
for arg in "$@"; do
  if [[ $arg == -* ]]; then
    printf 'id-shell-release: unknown argument %q\n' "$arg" >&2
    usage
  fi
done
app=$1
platform=$2
outdir=${3:-}
[[ $plan_only == 1 || -n $outdir ]] || usage
# OUTDIR is first touched by mkdir after gate+build; a file/FIFO there
# must refuse before any subprocess (#23766).
if [[ $plan_only == 0 && (-e $outdir || -L $outdir) && ! -d $outdir ]]; then
  printf 'id-shell-release: OUTDIR exists and is not a directory: %q\n' "$outdir" >&2
  exit 2
fi
# GRADLE_VERSION is interpolated into a path and a download URL; only a
# bounded dotted-numeric version may reach either (#23766).
if [[ -n ${GRADLE_VERSION:-} && ! $GRADLE_VERSION =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?$ ]]; then
  printf 'id-shell-release: GRADLE_VERSION must be a dotted numeric version: %q\n' "$GRADLE_VERSION" >&2
  exit 2
fi

# Resolve symlinks before anchoring (#23967): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree. Python is present on
# the supported release runners and works with both BSD and GNU utilities.
script_path="$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  printf 'id-shell-release: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
  exit 2
fi
root="$(cd "$(dirname "$script_path")/../.." && pwd)"
idroot="$root/pkgs/id"

# A directly dispatched Darwin package command may start under macOS's
# system Bash 3.2 and BSD utilities. Re-enter with the pinned flake's GNU
# Bash and coreutils package, without evaluating the full Roc dev shell.
if [[ $platform == macos-aarch64 && $plan_only == 0 && ${ID_SHELL_RELEASE_TOOLS:-} != 1 ]]; then
  exec nix shell "$idroot#id-shell-release-tools" --command env \
    ID_SHELL_RELEASE_TOOLS=1 bash "$script_path" "$@"
fi

# Supported (app, platform) pairs and what gates them. A pair is added
# here when its package and its gate exist; anything else is refused.
#
# Two kinds of pair:
#   nix: a flake package, gated by its flake checks, shipped as a closure;
#   apk: the Android app in pkgs/id/android, gated by its structure check
#        and its Rust bridge's tests, built with Gradle and shipped as a
#        debug-signed APK (the release key is not in CI).
case "$app/$platform" in
id-native-shell/linux-x86_64)
  kind=nix
  system=x86_64-linux
  package=$app
  gate_checks=(test-native-shell)
  manifest="$idroot/crates/$app/Cargo.toml"
  run_hint="$app --help"
  ;;
id-native-shell/macos-aarch64)
  kind=nix
  system=aarch64-darwin
  package=$app
  gate_checks=(test-native-shell)
  manifest="$idroot/crates/$app/Cargo.toml"
  run_hint="$app --help"
  ;;
id-tui-shell/linux-x86_64)
  kind=nix
  system=x86_64-linux
  package=id-tui-shell
  gate_checks=(test-tui-shell)
  manifest="$idroot/crates/$app/Cargo.toml"
  run_hint="$app --help"
  ;;
id-web-shell/web)
  # The browser shell ships inside the `id` binary: the id-web package
  # embeds the built web UI and `id serve --web` serves it, so the
  # artifact is that package's closure for the Linux host that serves
  # it. Its own checks are the web unit tests and the web typecheck.
  kind=nix
  system=x86_64-linux
  package=id-web
  gate_checks=(test-web-unit test-web-typecheck)
  manifest="$idroot/Cargo.toml"
  run_hint="id serve --web   (then open http://localhost:3000 in a browser)"
  ;;
id-android-shell/android)
  # One APK carries both ABIs the Gradle build cross-compiles for
  # (arm64-v8a for devices, x86_64 for emulators).
  kind=apk
  manifest="$idroot/crates/id-android-remote/Cargo.toml"
  ;;
*)
  printf 'id-shell-release: unsupported app/platform: %q/%q\n' "$app" "$platform" >&2
  exit 2
  ;;
esac

[[ -f $manifest ]] || {
  echo "id-shell-release: manifest is not a regular file: $manifest" >&2
  exit 1
}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$manifest" | head -n 1)
[[ -n $version ]] || {
  echo "id-shell-release: no version in $manifest" >&2
  exit 1
}
if [[ $kind == apk ]]; then
  # The APK names its own version; it must be the one the tag carries.
  gradle_app="$idroot/android/app/build.gradle.kts"
  [[ -f $gradle_app ]] || {
    echo "id-shell-release: gradle file is not a regular file: $gradle_app" >&2
    exit 1
  }
  apk_version=$(sed -n 's/^ *versionName = "\(.*\)"$/\1/p' "$gradle_app" | head -n 1)
  [[ $apk_version == "$version" ]] || {
    echo "id-shell-release: $gradle_app versionName '$apk_version' differs from $manifest version '$version'" >&2
    exit 1
  }
fi
tag="$app/$platform/v$version"
base="$app-$platform-v$version"

echo "app=$app"
echo "platform=$platform"
echo "version=$version"
echo "tag=$tag"
echo "asset_base=$base"
[[ $plan_only == 0 ]] || exit 0

if [[ $kind == apk ]]; then
  echo "--- gate: android shell structure"
  bash "$idroot/android/check-android-shell.sh"

  echo "--- gate: id-android-remote tests"
  (cd "$idroot" && cargo test --locked -p id-android-remote)

  echo "--- gate: shell conformance suite"
  (cd "$idroot" && cargo run --locked -q -p id --no-default-features --features world -- world contract --check-suite contract/shell-suite.v1.json)

  echo "--- build: $app (Gradle :app:assembleDebug)"
  export JAVA_HOME="${JAVA_HOME_17_X64:-${JAVA_HOME_21_X64:-${JAVA_HOME:-}}}"
  if [[ -z $JAVA_HOME || -z ${ANDROID_HOME:-} ]]; then
    echo "id-shell-release: JAVA_HOME and ANDROID_HOME must be set for $platform" >&2
    exit 2
  fi
  export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-}}"
  [[ -n $ANDROID_NDK_HOME ]] || {
    echo "id-shell-release: ANDROID_NDK_HOME (or ANDROID_NDK_LATEST_HOME) must be set for $platform" >&2
    exit 2
  }
  gradle_version=${GRADLE_VERSION:-8.11.1}
  gradle_dir="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/gradle-dist"
  gradle="$gradle_dir/gradle-$gradle_version/bin/gradle"
  if [[ ! -x $gradle ]]; then
    mkdir -p "$gradle_dir"
    zip="$gradle_dir/gradle-$gradle_version-bin.zip"
    curl -fsSL -o "$zip" "https://services.gradle.org/distributions/gradle-$gradle_version-bin.zip"
    want=$(curl -fsSL "https://services.gradle.org/distributions/gradle-$gradle_version-bin.zip.sha256")
    echo "$want  $zip" | sha256sum -c - >/dev/null
    unzip -q -o "$zip" -d "$gradle_dir"
  fi
  "$gradle" --no-daemon --console=plain -p "$idroot/android" :app:assembleDebug
  apk="$idroot/android/app/build/outputs/apk/debug/app-debug.apk"
  [[ -s $apk ]] || {
    echo "id-shell-release: Gradle produced no APK at $apk" >&2
    exit 1
  }

  mkdir -p "$outdir"
  cp "$apk" "$outdir/$base.apk"
  cat >"$outdir/$base.INSTALL.txt" <<NOTE
$app $version for $platform (tag $tag)

A debug-signed APK with arm64-v8a (devices) and x86_64 (emulators)
libraries. Install on a device or emulator with USB debugging on:
  adb install $base.apk

Each snapshot is signed with its build machine's debug key, so a newer
snapshot does not install over an older one: uninstall the app first.
NOTE
  (cd "$outdir" && sha256sum "$base".* >"$base.sha256.tmp" && mv "$base.sha256.tmp" "$base.sha256")
  echo "--- packaged"
  ls -la "$outdir"
  cat "$outdir/$base.sha256"
  exit 0
fi

for gate_check in "${gate_checks[@]}"; do
  echo "--- gate: $gate_check"
  nix build -L --no-link "$idroot#checks.$system.$gate_check"
done

echo "--- gate: shell conformance suite"
if [[ $system == aarch64-darwin ]]; then
  nix build -L --no-link "$idroot#checks.$system.shell-conformance"
else
  nix develop "$idroot" --command bash -c \
    'cd "$1" && cargo run --locked -q -p id --no-default-features --features world -- world contract --check-suite contract/shell-suite.v1.json' \
    _ "$idroot"
fi

echo "--- build: $app ($package) for $system"
out=$(nix build -L --no-link --print-out-paths "$idroot#packages.$system.$package")
echo "store path: $out"

mkdir -p "$outdir"
if ! command -v zstd >/dev/null; then
  zstd() { nix run nixpkgs#zstd -- "$@"; }
fi
mapfile -t closure < <(nix-store --query --requisites "$out")
[[ ${#closure[@]} -gt 0 ]] || {
  echo "id-shell-release: empty closure for $out" >&2
  exit 1
}
nix-store --export "${closure[@]}" | zstd -19 -T0 -q -o "$outdir/$base.closure.zst"
printf '%s\n' "$out" >"$outdir/$base.storepath"
cat >"$outdir/$base.INSTALL.txt" <<NOTE
$app $version for $platform (tag $tag)

Install on a $platform machine with Nix:
  zstd -dc $base.closure.zst | nix-store --import
  nix profile install $out

Then run: $run_hint
NOTE
(cd "$outdir" && sha256sum "$base".* >"$base.sha256.tmp" && mv "$base.sha256.tmp" "$base.sha256")
echo "--- packaged"
ls -la "$outdir"
cat "$outdir/$base.sha256"
