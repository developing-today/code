#!/usr/bin/env bash
#
# Upload, stage, health-check, and promote one Cloudflare Worker version.
#
# Command line (all options required):
#   cf-worker-version-release.sh --worker NAME --commit SHA --health-url URL \
#     --wrangler-bin PATH --curl-bin PATH --github-output PATH \
#     [--secrets-file PATH] [--version-checker PATH] [--version-id UUID]
#     [--attempts N] [--delay-seconds N] [--allow-api-edited]
#   cf-worker-version-release.sh --worker NAME --commit SHA --health-url URL \
#     --cf-bin PATH --curl-bin PATH --github-output PATH \
#     [--secrets-file PATH] [--version-checker PATH] [--version-id UUID]
#     [--attempts N] [--delay-seconds N] [--allow-api-edited]
#
# --allow-api-edited passes --no-strict to the upload: needed once
# after a Worker's settings were edited through the script API,
# which otherwise makes strict uploads abort (#36286). Remove the
# flag from the caller once a normal upload has landed.
#
# Exactly one of --wrangler-bin / --cf-bin selects the Cloudflare CLI
# driver; the release contract is identical either way. With --cf-bin
# there is no --var flag: the VERSION var comes from the Worker's
# project config (cloudflare.config.ts
# `bindings.text(process.env.GITHUB_SHA)`), so the caller must run
# with GITHUB_SHA set to the same commit; a set-but-different
# GITHUB_SHA is refused before any subprocess. The cf supplied must
# accept --worker on `workers versions get` (the release system
# supplies the Worker's own cf pin or the workflow's cf@1.3.0
# wrapper); the seat's 1.0.0-beta.20, whose versions get knows only
# --worker-id, is not a supported driver binary.
#
# Defaults: --attempts 20, --delay-seconds 6. Unknown, duplicate,
# missing, or malformed arguments exit 2 before any subprocess, network
# request, file write, or deployment. This script handles an existing
# deployment only; first-deploy bootstrap remains an explicit workflow
# path because there is no prior serving version to preserve.

set -euo pipefail

usage() {
  cat >&2 <<'EOF'
usage: cf-worker-version-release.sh --worker NAME --commit SHA --health-url URL \
  --wrangler-bin PATH | --cf-bin PATH --curl-bin PATH --github-output PATH \
  [--secrets-file PATH] [--version-checker PATH] [--version-id UUID] \
  [--attempts N] [--delay-seconds N] [--allow-api-edited]
EOF
}

usage_error() {
  printf 'cf-worker-version-release.sh: %s\n' "$1" >&2
  usage
  exit 2
}

worker=""
commit=""
health_url=""
wrangler_bin=""
cf_bin=""
curl_bin=""
github_output=""
secrets_file=""
version_checker=""
version_id=""
attempts="20"
delay_seconds="6"
seen_worker=false
seen_commit=false
seen_health_url=false
seen_wrangler_bin=false
seen_cf_bin=false
seen_curl_bin=false
seen_github_output=false
seen_secrets_file=false
seen_version_checker=false
seen_version_id=false
seen_attempts=false
seen_delay=false
allow_api_edited=false

while (($#)); do
  option="$1"
  if [[ $option == *=* ]]; then
    usage_error "--opt=value is not supported: $option"
  fi
  case "$option" in
  --worker | --commit | --health-url | --wrangler-bin | --cf-bin | --curl-bin | --github-output | --secrets-file | --version-checker | --version-id | --attempts | --delay-seconds)
    if (($# < 2)); then
      usage_error "missing value for $option"
    fi
    value="$2"
    case "$option" in
    --worker)
      [[ $seen_worker == false ]] || usage_error "duplicate --worker"
      worker="$value"
      seen_worker=true
      ;;
    --commit)
      [[ $seen_commit == false ]] || usage_error "duplicate --commit"
      commit="$value"
      seen_commit=true
      ;;
    --health-url)
      [[ $seen_health_url == false ]] || usage_error "duplicate --health-url"
      health_url="$value"
      seen_health_url=true
      ;;
    --wrangler-bin)
      [[ $seen_wrangler_bin == false ]] || usage_error "duplicate --wrangler-bin"
      wrangler_bin="$value"
      seen_wrangler_bin=true
      ;;
    --cf-bin)
      [[ $seen_cf_bin == false ]] || usage_error "duplicate --cf-bin"
      cf_bin="$value"
      seen_cf_bin=true
      ;;
    --curl-bin)
      [[ $seen_curl_bin == false ]] || usage_error "duplicate --curl-bin"
      curl_bin="$value"
      seen_curl_bin=true
      ;;
    --github-output)
      [[ $seen_github_output == false ]] || usage_error "duplicate --github-output"
      github_output="$value"
      seen_github_output=true
      ;;
    --secrets-file)
      [[ $seen_secrets_file == false ]] || usage_error "duplicate --secrets-file"
      secrets_file="$value"
      seen_secrets_file=true
      ;;
    --version-checker)
      [[ $seen_version_checker == false ]] || usage_error "duplicate --version-checker"
      version_checker="$value"
      seen_version_checker=true
      ;;
    --version-id)
      [[ $seen_version_id == false ]] || usage_error "duplicate --version-id"
      version_id="$value"
      seen_version_id=true
      ;;
    --attempts)
      [[ $seen_attempts == false ]] || usage_error "duplicate --attempts"
      attempts="$value"
      seen_attempts=true
      ;;
    --delay-seconds)
      [[ $seen_delay == false ]] || usage_error "duplicate --delay-seconds"
      delay_seconds="$value"
      seen_delay=true
      ;;
    esac
    shift 2
    ;;
  --allow-api-edited)
    [[ $allow_api_edited == false ]] || usage_error "duplicate --allow-api-edited"
    allow_api_edited=true
    shift
    ;;
  *)
    usage_error "unexpected argument: $option"
    ;;
  esac
done

[[ $seen_worker == true ]] || usage_error "missing required --worker"
[[ $seen_commit == true ]] || usage_error "missing required --commit"
[[ $seen_health_url == true ]] || usage_error "missing required --health-url"
if [[ $seen_wrangler_bin == true && $seen_cf_bin == true ]]; then
  usage_error "--wrangler-bin and --cf-bin are mutually exclusive"
fi
if [[ $seen_wrangler_bin == false && $seen_cf_bin == false ]]; then
  usage_error "missing required --wrangler-bin or --cf-bin"
fi
[[ $seen_curl_bin == true ]] || usage_error "missing required --curl-bin"
[[ $seen_github_output == true ]] || usage_error "missing required --github-output"
[[ $worker =~ ^[a-z0-9][a-z0-9-]{0,62}$ ]] || usage_error "invalid worker name"
[[ $commit =~ ^[0-9a-fA-F]{40}$ ]] || usage_error "commit must be a full 40-character SHA"
[[ $health_url =~ ^https://[^[:space:]]+$ ]] || usage_error "health URL must be an HTTPS URL without whitespace"
# Length-bound before arithmetic (#23755): an overflowing literal wraps
# in bash arithmetic and would pass the range check.
[[ $attempts =~ ^[1-9][0-9]{0,2}$ ]] && ((attempts <= 100)) || usage_error "attempts must be in 1..100"
[[ $delay_seconds =~ ^[0-9]{1,2}$ ]] && ((delay_seconds <= 60)) || usage_error "delay-seconds must be in 0..60"
if [[ $seen_wrangler_bin == true ]]; then
  cli_bin="$wrangler_bin"
  cli_kind="wrangler"
  [[ -f $wrangler_bin && -x $wrangler_bin ]] || usage_error "wrangler binary is not an executable regular file"
else
  cli_bin="$cf_bin"
  cli_kind="cf"
  [[ -f $cf_bin && -x $cf_bin ]] || usage_error "cf binary is not an executable regular file"
fi
[[ -f $curl_bin && -x $curl_bin ]] || usage_error "curl binary is not an executable regular file"
# The output file is appended only after promotion, so validate it now
# (#23755): a FIFO/directory/symlink there must fail before deployment.
if [[ -z $github_output || $github_output == -* || -L $github_output ]]; then
  usage_error "github-output must be a regular file path"
elif [[ -e $github_output ]]; then
  [[ -f $github_output && -w $github_output ]] || usage_error "github-output is not a writable regular file"
else
  output_dir="$(dirname -- "$github_output")"
  [[ -d $output_dir && -w $output_dir ]] || usage_error "github-output directory does not exist or is not writable"
fi
if [[ $seen_secrets_file == true ]]; then
  [[ -f $secrets_file && ! -L $secrets_file ]] || usage_error "secrets file must be a regular, non-symlink file"
fi
if [[ $seen_version_checker == true ]]; then
  [[ -f $version_checker && ! -L $version_checker ]] || usage_error "version checker must be a regular, non-symlink file"
fi

version_pattern='[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}'
if [[ $seen_version_id == true && ! $version_id =~ ^$version_pattern$ ]]; then
  usage_error "--version-id must be a full Worker version UUID"
fi
if [[ $cli_kind == cf && -n ${GITHUB_SHA:-} && $GITHUB_SHA != "$commit" ]]; then
  # cf takes the VERSION var from the project config, which stamps
  # process.env.GITHUB_SHA; a caller aiming at a different commit than
  # the environment would upload a version that can never pass the
  # exact-SHA health gate. Refuse before any subprocess.
  echo "$worker: GITHUB_SHA is set to a different commit than --commit; refusing to upload" >&2
  exit 1
fi

# The serving version comes from the active deployment, not from
# `deployments list`, whose first id is the oldest listed deployment and
# may predate a Durable Object migration the Worker has since applied.
if [[ $cli_kind == wrangler ]]; then
  status_output="$("$cli_bin" deployments status --json 2>/dev/null)" || {
    echo "$worker: cannot read the current deployment; refusing to upload" >&2
    exit 1
  }
else
  # cf has no `deployments status`: the active deployment is the newest
  # one in `workers deployments list` (the nix-cache parity pattern).
  status_output="$("$cli_bin" workers deployments list --worker "$worker" 2>/dev/null)" || {
    echo "$worker: cannot read the current deployment; refusing to upload" >&2
    exit 1
  }
fi
if [[ $cli_kind == wrangler ]]; then
  previous="$(printf '%s' "$status_output" | python3 -c '
import json, sys
try:
    versions = json.load(sys.stdin).get("versions") or []
except (ValueError, AttributeError):
    versions = []
serving = [v.get("version_id", "") for v in versions if isinstance(v, dict) and v.get("percentage") == 100]
print(serving[0] if len(serving) == 1 else "")
' 2>/dev/null || true)"
else
  previous="$(printf '%s' "$status_output" | python3 -c '
import json, sys
try:
    payload = json.load(sys.stdin)
except ValueError:
    payload = None
rows = []
if isinstance(payload, list):
    rows = payload
elif isinstance(payload, dict):
    result = payload.get("result")
    if isinstance(result, list):
        rows = result
    elif isinstance(result, dict):
        rows = result.get("items") or result.get("deployments") or []
    if not rows and isinstance(payload.get("deployments"), list):
        rows = payload["deployments"]
deployments = [d for d in rows if isinstance(d, dict)]
deployments.sort(key=lambda d: str(d.get("created_on") or ""))
versions = (deployments[-1].get("versions") or []) if deployments else []
serving = [v.get("version_id", "") for v in versions if isinstance(v, dict) and v.get("percentage") == 100]
print(serving[0] if len(serving) == 1 else "")
' 2>/dev/null || true)"
fi
if [[ ! $previous =~ ^$version_pattern$ ]]; then
  echo "$worker: no single version serves 100% of traffic; use the explicit first-deploy bootstrap path or finish the current rollout first" >&2
  exit 1
fi

if [[ $seen_version_id == true ]]; then
  candidate="$version_id"
else
  if [[ $cli_kind == wrangler ]]; then
    upload_args=(versions upload
      --tag "gha-${commit:0:12}"
      --message "GHA deploy $commit"
      --var "VERSION:$commit")
  else
    # cf has no --var: the VERSION var is stamped by the project config
    # from GITHUB_SHA (guarded above to equal --commit when set).
    upload_args=(workers versions create
      --worker "$worker"
      --tag "gha-${commit:0:12}"
      --message "GHA deploy $commit")
  fi
  if [[ $seen_secrets_file == true ]]; then
    upload_args+=(--secrets-file "$secrets_file")
  fi
  if [[ $allow_api_edited == true ]]; then
    # cf rejects --no-strict (unknown argument, seen #36286); only
    # the wrangler driver accepts it.
    [[ $cli_kind == wrangler ]] || usage_error "--allow-api-edited is only supported with --wrangler-bin"
    upload_args+=(--no-strict)
  fi
  if [[ $cli_kind == wrangler ]]; then
    upload_output="$("$cli_bin" "${upload_args[@]}" 2>&1)" || {
      echo "$worker: version upload failed; the serving deployment is unchanged" >&2
      # Name the cause without echoing the whole report (it can carry
      # binding values): error lines only, long tokens redacted.
      printf '%s\n' "$upload_output" | tail -n 30 |
        sed -E 's/[A-Za-z0-9_+/=-]{32,}/[redacted]/g' >&2 || true
      exit 1
    }
    candidate="$(printf '%s\n' "$upload_output" | grep -oE "$version_pattern" | tail -n 1 || true)"
  else
    # cf prints its whole upload report — including the single line
    # "Worker Version ID: <uuid>" — on stderr, and nothing on stdout.
    # Capture both and scrape the one UUID it prints; if a future cf
    # stops printing it, fall back to the newest version for the
    # worker (releases for one worker are serialized by the caller).
    upload_output="$("$cli_bin" "${upload_args[@]}" 2>&1)" || {
      echo "$worker: version upload failed; the serving deployment is unchanged" >&2
      printf '%s\n' "$upload_output" | tail -n 30 |
        sed -E 's/[A-Za-z0-9_+/=-]{32,}/[redacted]/g' >&2 || true
      exit 1
    }
    candidate="$(printf '%s\n' "$upload_output" | grep -oE "$version_pattern" | tail -n 1 || true)"
    if [[ -z $candidate ]]; then
      candidate="$("$cli_bin" workers versions get latest --worker "$worker" 2>/dev/null |
        python3 -c '
import json, sys
try:
    payload = json.load(sys.stdin)
except ValueError:
    payload = None
version = payload if isinstance(payload, dict) else {}
if isinstance(version.get("result"), dict):
    version = version["result"]
print(version.get("id", "") if isinstance(version, dict) else "")
' 2>/dev/null || true)"
    fi
  fi
fi
if [[ -z $candidate ]]; then
  echo "$worker: candidate version has no version id; the serving deployment is unchanged" >&2
  exit 1
fi

if [[ $seen_version_checker == true ]]; then
  # Guard mktemp results before use (#24118): an empty result would
  # redirect CLI output to an empty path and surface as a
  # misleading metadata failure instead of naming mktemp.
  version_file="$(mktemp)" || version_file=""
  view_error_file="$(mktemp)" || view_error_file=""
  if [[ -z $version_file || ! -f $version_file || -z $view_error_file || ! -f $view_error_file ]]; then
    echo "$worker: mktemp failed for version-checker files; binding checker was not run; serving deployment is unchanged" >&2
    exit 1
  fi
  trap 'rm -f "$version_file" "$view_error_file"' EXIT
  # Keep metadata/API failures distinct from binding rejections. Never print
  # arbitrary CLI stderr or response bodies: either can contain binding values.
  if [[ $cli_kind == wrangler ]]; then
    view_command=("$cli_bin" versions view "$candidate" --json)
  else
    view_command=("$cli_bin" workers versions get "$candidate" --worker "$worker")
  fi
  if "${view_command[@]}" >"$version_file" 2>"$view_error_file"; then
    :
  else
    view_status=$?
    api_codes="$(python3 -c '
import re, sys
with open(sys.argv[1], encoding="utf-8", errors="replace") as response:
    codes = re.findall(r"\[code: ([0-9]{1,10})\]", response.read())
print(",".join(dict.fromkeys(codes)) or "unavailable")
' "$view_error_file")"
    echo "$worker: candidate $candidate metadata lookup failed ($cli_kind exit $view_status; API codes $api_codes); binding checker was not run; serving deployment is unchanged" >&2
    exit 1
  fi
  if ! node --input-type=module -e 'import { readFileSync } from "node:fs"; JSON.parse(readFileSync(process.argv[1], "utf8"))' "$version_file" >/dev/null 2>&1; then
    echo "$worker: candidate $candidate metadata is not valid JSON; binding checker was not run; serving deployment is unchanged" >&2
    exit 1
  fi
  if node "$version_checker" verify-version "$version_file" "$candidate" >/dev/null 2>&1; then
    :
  else
    checker_status=$?
    echo "$worker: candidate $candidate binding checker rejected metadata (exit $checker_status); serving deployment is unchanged" >&2
    exit 1
  fi
fi

# Print the tail of a failed CLI command's error output, so a failed
# release says why without echoing its normal output.
show_cli_error() {
  local label="$1" output="$2"
  [[ -n $output ]] || return 0
  printf '%s\n' "$output" | tail -n 20 | sed "s/^/$worker: $label: /" >&2
}

# deploy_set MESSAGE VERSION@PERCENTAGE [VERSION@PERCENTAGE ...]
# Creates one deployment holding exactly the given traffic split.
# wrangler takes the pairs as positional arguments with a deployment
# message; cf takes them as one --versions JSON array and has no
# deployment message (the version itself carries tag + message).
deploy_set() {
  local message="$1"
  shift
  if [[ $cli_kind == wrangler ]]; then
    "$cli_bin" versions deploy "$@" --yes --message "$message"
    return
  fi
  local versions_json
  versions_json="$(python3 -c '
import json, sys
pairs = []
for item in sys.argv[1:]:
    version_id, _, percentage = item.rpartition("@")
    pairs.append({"version_id": version_id, "percentage": int(percentage)})
print(json.dumps(pairs))
' "$@")" || return 1
  "$cli_bin" workers deployments create --worker "$worker" \
    --strategy percentage --versions "$versions_json"
}

restore_previous() {
  local reason="$1" restore_error
  if ! restore_error="$(deploy_set "restore previous version after $reason" "${previous}@100" 2>&1 >/dev/null)"; then
    show_cli_error "restore" "$restore_error"
    echo "$worker: restore command failed; inspect the active deployment immediately" >&2
  fi
}

if ! stage_error="$(deploy_set "stage $commit at 0 percent before health gate" "${previous}@100" "${candidate}@0" 2>&1 >/dev/null)"; then
  show_cli_error "stage" "$stage_error"
  restore_previous "staging failure"
  echo "$worker: could not stage candidate at 0 percent; no candidate traffic was promoted" >&2
  exit 1
fi

reported_version() {
  local body
  body="$("$curl_bin" -fsS --max-time 10 \
    --header "Cloudflare-Workers-Version-Overrides: ${worker}=\"${candidate}\"" \
    "$health_url" 2>/dev/null)" || return 1
  printf '%s' "$body" | python3 -c 'import json,sys; value=json.load(sys.stdin); print(value.get("version", "") if isinstance(value, dict) else "")' 2>/dev/null
}

healthy=false
for ((attempt = 1; attempt <= attempts; attempt++)); do
  observed="$(reported_version || true)"
  if [[ $observed == "$commit" ]]; then
    healthy=true
    break
  fi
  if ((attempt < attempts && delay_seconds > 0)); then
    sleep "$delay_seconds"
  fi
done
if [[ $healthy != true ]]; then
  restore_previous "candidate health gate failure"
  echo "$worker: candidate /version did not report the merge SHA; previous version remains at 100%" >&2
  exit 1
fi

if ! deploy_set "promote health-verified $commit" "${candidate}@100" >/dev/null 2>&1; then
  restore_previous "promotion failure"
  echo "$worker: candidate promotion failed; previous version restored" >&2
  exit 1
fi

healthy=false
for ((attempt = 1; attempt <= attempts; attempt++)); do
  body="$("$curl_bin" -fsS --max-time 10 "$health_url" 2>/dev/null || true)"
  observed="$(printf '%s' "$body" | python3 -c 'import json,sys; value=json.load(sys.stdin); print(value.get("version", "") if isinstance(value, dict) else "")' 2>/dev/null || true)"
  if [[ $observed == "$commit" ]]; then
    healthy=true
    break
  fi
  if ((attempt < attempts && delay_seconds > 0)); then
    sleep "$delay_seconds"
  fi
done
if [[ $healthy != true ]]; then
  restore_previous "post-promotion health failure"
  echo "$worker: normal /version route did not report the merge SHA; previous version restored" >&2
  exit 1
fi

{
  printf 'version_id=%s\n' "$candidate"
  printf 'deployed_commit=%s\n' "$commit"
} >>"$github_output"
printf '%s: promoted version %s after exact commit health gate\n' "$worker" "$candidate"
