#!/usr/bin/env bash
#
# d1-gateway release entry point.
# Command line: no arguments to deploy this commit, or
#   --deploy-version <full UUID> to roll back to an existing version.
# Any other, duplicated, or extra argument is a usage error (exit 2)
# before secrets, subprocesses, network, temp files, or deployment.
#
# Normal releases use .github/scripts/cf-worker-version-release.sh:
# keep the current version at 100%, stage the candidate at 0%, require
# GET /version == the merge SHA via a version override, and promote only
# after that exact-commit health gate. The first deploy is the explicit
# no-previous-version bootstrap exception.
set -euo pipefail

usage() {
  echo "usage: deploy.sh [--deploy-version <full-version-uuid>]" >&2
}

operation="deploy"
rollback=""
if (($# == 0)); then
  :
elif [[ ${1-} == "--deploy-version" ]]; then
  if (($# != 2)); then
    echo "d1-gateway deploy: unexpected argument: ${3:-missing rollback version}" >&2
    usage
    exit 2
  fi
  rollback="$2"
  uuid_re='^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$'
  if [[ ! $rollback =~ $uuid_re ]]; then
    echo "d1-gateway deploy: --deploy-version needs a full version UUID" >&2
    usage
    exit 2
  fi
  operation="rollback"
else
  echo "d1-gateway deploy: unexpected argument: ${1:-}" >&2
  usage
  exit 2
fi

: "${CLOUDFLARE_API_TOKEN:?CLOUDFLARE_API_TOKEN is required}"
: "${CLOUDFLARE_ACCOUNT_ID:?CLOUDFLARE_ACCOUNT_ID is required}"
pkg="${D1_GATEWAY_PKG:?D1_GATEWAY_PKG is required}"
repo_root="$(git rev-parse --show-toplevel)"
worker="d1-gateway"
version_url="https://d1-gateway.developing-today.workers.dev/version"
health_url="https://d1-gateway.developing-today.workers.dev/health"
sha="${GITHUB_SHA:-$(git -C "$repo_root" rev-parse HEAD)}"
if [[ ! $sha =~ ^[0-9a-fA-F]{40}$ ]]; then
  echo "d1-gateway deploy: GITHUB_SHA must be a full commit SHA" >&2
  exit 2
fi

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
cp -r "$pkg"/. "$stage"/
chmod -R u+w "$stage"
cd "$stage"
# cloudflare.config.ts imports cf/config. Node resolves it from the staged
# project, independently of the cf executable on PATH.
if [[ -n ${D1_GATEWAY_CF_MODULE:-} ]]; then
  mkdir -p node_modules
  ln -s "$D1_GATEWAY_CF_MODULE" node_modules/cf
fi
# Keep rollback independent of the upload toolchain. Resolve Vite and its
# plugin from the locked install while retaining the Nix CLI and cf/config.
if [[ $operation != rollback && -n ${D1_GATEWAY_CF_MODULE:-} ]]; then
  modules="${D1_GATEWAY_MODULES:-$repo_root/pkgs/d1-gateway/worker/node_modules}"
  mkdir -p node_modules/@cloudflare
  for dep in vite @cloudflare/vite-plugin; do
    if [[ ! -f "$modules/$dep/package.json" ]]; then
      echo "d1-gateway deploy: missing locked dependency $dep; run npm ci in the Worker directory" >&2
      exit 1
    fi
    ln -s "$modules/$dep" "node_modules/$dep"
  done
fi
cf_bin="$(command -v cf)"
curl_bin="$(command -v curl)"
output_file="${GITHUB_OUTPUT:-$stage/github-output}"
version_pattern='[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}'

deployment_list="$("$cf_bin" workers deployments list --worker "$worker" 2>/dev/null)" || {
  echo "d1-gateway deploy: cannot read the current deployment; refusing to deploy" >&2
  exit 1
}
# cf prints the deployments JSON and then a trailing `result_info:`
# human line; strip everything from that line on before parsing. The
# current version is the one at 100% in the newest deployment (the
# nix-cache parity pattern the shared release script also uses).
deployment_json="$(printf '%s\n' "$deployment_list" | awk '/^result_info:/{exit} {print}')"
previous="$(printf '%s' "$deployment_json" | jq -r '
  (.deployments // []) | sort_by(.created_on // "") | last
  | (.versions // []) | map(select(.percentage == 100)) | .[0].version_id // empty
' 2>/dev/null || true)"

# cf workers deployments create replaces wrangler versions deploy:
# one call per traffic split. cf has no --message on deployments
# create, so the stage/promote annotations the wrangler flow carried
# are dropped; the split itself is identical.
deploy_split() {
  local versions_json
  versions_json="$(printf '%s\n' "$@" | jq -R 'split("@") | {version_id: .[0], percentage: (.[1] | tonumber)}' | jq -sc '.')"
  "$cf_bin" workers deployments create --worker "$worker" --strategy percentage --versions "$versions_json"
}

if [[ $operation == "rollback" ]]; then
  if [[ -z $previous ]]; then
    echo "d1-gateway deploy: cannot roll back because no current version is readable" >&2
    exit 1
  fi
  if [[ $rollback == "$previous" ]]; then
    echo "d1-gateway already serves version $rollback"
    exit 0
  fi
  if ! deploy_split "${previous}@100" "${rollback}@0"; then
    echo "d1-gateway deploy: could not stage rollback candidate; previous version remains serving" >&2
    exit 1
  fi
  healthy=false
  for _ in $(seq 1 20); do
    body="$("$curl_bin" -fsS --max-time 10 \
      --header "Cloudflare-Workers-Version-Overrides: ${worker}=\"${rollback}\"" \
      "$health_url" 2>/dev/null || true)"
    got="$(printf '%s' "$body" | jq -r '.version // empty' 2>/dev/null || true)"
    if [[ $got == "$rollback" ]]; then
      healthy=true
      break
    fi
    sleep 5
  done
  if [[ $healthy != true ]]; then
    deploy_split "${previous}@100" || true
    echo "d1-gateway deploy: rollback candidate did not report its version id; previous version restored" >&2
    exit 1
  fi
  if ! deploy_split "${rollback}@100"; then
    deploy_split "${previous}@100" || true
    echo "d1-gateway deploy: rollback promotion failed; previous version restored" >&2
    exit 1
  fi
  healthy=false
  for _ in $(seq 1 20); do
    body="$("$curl_bin" -fsS --max-time 10 "$health_url" 2>/dev/null || true)"
    got="$(printf '%s' "$body" | jq -r '.version // empty' 2>/dev/null || true)"
    if [[ $got == "$rollback" ]]; then
      healthy=true
      break
    fi
    sleep 5
  done
  if [[ $healthy != true ]]; then
    deploy_split "${previous}@100" || true
    echo "d1-gateway deploy: rollback version failed its health check; previous version restored" >&2
    exit 1
  fi
  echo "version_id=$rollback" >>"$output_file"
  echo "d1-gateway rolled back to version $rollback"
  exit 0
fi

if [[ -n $previous ]]; then
  GITHUB_SHA="$sha" bash "$repo_root/.github/scripts/cf-worker-version-release.sh" \
    --worker "$worker" \
    --commit "$sha" \
    --health-url "$version_url" \
    --cf-bin "$cf_bin" \
    --curl-bin "$curl_bin" \
    --github-output "$output_file"
  exit 0
fi

echo "d1-gateway does not exist yet; creating it with cf deploy" >&2
bootstrap_output="$(GITHUB_SHA="$sha" "$cf_bin" deploy --message "bootstrap d1-gateway $sha" 2>&1)" || {
  echo "d1-gateway deploy: bootstrap failed" >&2
  exit 1
}
version_id="$(printf '%s\n' "$bootstrap_output" | grep -oE "$version_pattern" | tail -n 1 || true)"
if [[ -z $version_id ]]; then
  echo "d1-gateway deploy: bootstrap produced no version id" >&2
  exit 1
fi
healthy=false
for _ in $(seq 1 20); do
  body="$("$curl_bin" -fsS --max-time 10 "$version_url" 2>/dev/null || true)"
  got="$(printf '%s' "$body" | jq -r '.version // empty' 2>/dev/null || true)"
  if [[ $got == "$sha" ]]; then
    healthy=true
    break
  fi
  sleep 5
done
if [[ $healthy != true ]]; then
  echo "d1-gateway deploy: first-version health check did not report $sha" >&2
  exit 1
fi
echo "version_id=$version_id" >>"$output_file"
echo "deployed_commit=$sha" >>"$output_file"
echo "d1-gateway bootstrapped and reports exact commit $sha"
