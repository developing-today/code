#!/usr/bin/env bash
#
# Upload, stage, health-check, and promote one Cloudflare Worker version.
#
# Command line (all options required):
#   cf-worker-version-release.sh --worker NAME --commit SHA --health-url URL \
#     --wrangler-bin PATH --curl-bin PATH --github-output PATH \
#     [--secrets-file PATH] [--version-checker PATH] [--version-id UUID]
#     [--attempts N] [--delay-seconds N]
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
  --wrangler-bin PATH --curl-bin PATH --github-output PATH \
  [--secrets-file PATH] [--version-checker PATH] [--version-id UUID] \
  [--attempts N] [--delay-seconds N]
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
seen_curl_bin=false
seen_github_output=false
seen_secrets_file=false
seen_version_checker=false
seen_version_id=false
seen_attempts=false
seen_delay=false

while (($#)); do
  option="$1"
  if [[ $option == *=* ]]; then
    usage_error "--opt=value is not supported: $option"
  fi
  case "$option" in
  --worker | --commit | --health-url | --wrangler-bin | --curl-bin | --github-output | --secrets-file | --version-checker | --version-id | --attempts | --delay-seconds)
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
  *)
    usage_error "unexpected argument: $option"
    ;;
  esac
done

[[ $seen_worker == true ]] || usage_error "missing required --worker"
[[ $seen_commit == true ]] || usage_error "missing required --commit"
[[ $seen_health_url == true ]] || usage_error "missing required --health-url"
[[ $seen_wrangler_bin == true ]] || usage_error "missing required --wrangler-bin"
[[ $seen_curl_bin == true ]] || usage_error "missing required --curl-bin"
[[ $seen_github_output == true ]] || usage_error "missing required --github-output"
[[ $worker =~ ^[a-z0-9][a-z0-9-]{0,62}$ ]] || usage_error "invalid worker name"
[[ $commit =~ ^[0-9a-fA-F]{40}$ ]] || usage_error "commit must be a full 40-character SHA"
[[ $health_url =~ ^https://[^[:space:]]+$ ]] || usage_error "health URL must be an HTTPS URL without whitespace"
# Length-bound before arithmetic (#23755): an overflowing literal wraps
# in bash arithmetic and would pass the range check.
[[ $attempts =~ ^[1-9][0-9]{0,2}$ ]] && ((attempts <= 100)) || usage_error "attempts must be in 1..100"
[[ $delay_seconds =~ ^[0-9]{1,2}$ ]] && ((delay_seconds <= 60)) || usage_error "delay-seconds must be in 0..60"
[[ -f $wrangler_bin && -x $wrangler_bin ]] || usage_error "wrangler binary is not an executable regular file"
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
# The serving version comes from the active deployment, not from
# `deployments list`, whose first id is the oldest listed deployment and
# may predate a Durable Object migration the Worker has since applied.
status_output="$("$wrangler_bin" deployments status --json 2>/dev/null)" || {
  echo "$worker: cannot read the current deployment; refusing to upload" >&2
  exit 1
}
previous="$(printf '%s' "$status_output" | python3 -c '
import json, sys
try:
    versions = json.load(sys.stdin).get("versions") or []
except (ValueError, AttributeError):
    versions = []
serving = [v.get("version_id", "") for v in versions if isinstance(v, dict) and v.get("percentage") == 100]
print(serving[0] if len(serving) == 1 else "")
' 2>/dev/null || true)"
if [[ ! $previous =~ ^$version_pattern$ ]]; then
  echo "$worker: no single version serves 100% of traffic; use the explicit first-deploy bootstrap path or finish the current rollout first" >&2
  exit 1
fi

if [[ $seen_version_id == true ]]; then
  candidate="$version_id"
else
  upload_args=(versions upload
    --tag "gha-${commit:0:12}"
    --message "GHA deploy $commit"
    --var "VERSION:$commit")
  if [[ $seen_secrets_file == true ]]; then
    upload_args+=(--secrets-file "$secrets_file")
  fi
  upload_output="$("$wrangler_bin" "${upload_args[@]}" 2>/dev/null)" || {
    echo "$worker: version upload failed; the serving deployment is unchanged" >&2
    exit 1
  }
  candidate="$(printf '%s\n' "$upload_output" | grep -oE "$version_pattern" | tail -n 1 || true)"
fi
if [[ -z $candidate ]]; then
  echo "$worker: candidate version has no version id; the serving deployment is unchanged" >&2
  exit 1
fi

if [[ $seen_version_checker == true ]]; then
  # Guard mktemp results before use (#24118): an empty result would
  # redirect wrangler output to an empty path and surface as a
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
  if "$wrangler_bin" versions view "$candidate" --json >"$version_file" 2>"$view_error_file"; then
    :
  else
    view_status=$?
    api_codes="$(python3 -c '
import re, sys
with open(sys.argv[1], encoding="utf-8", errors="replace") as response:
    codes = re.findall(r"\[code: ([0-9]{1,10})\]", response.read())
print(",".join(dict.fromkeys(codes)) or "unavailable")
' "$view_error_file")"
    echo "$worker: candidate $candidate metadata lookup failed (wrangler exit $view_status; API codes $api_codes); binding checker was not run; serving deployment is unchanged" >&2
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

# Print the tail of a failed wrangler command's error output, so a failed
# release says why without echoing its normal output.
show_wrangler_error() {
  local label="$1" output="$2"
  [[ -n $output ]] || return 0
  printf '%s\n' "$output" | tail -n 20 | sed "s/^/$worker: $label: /" >&2
}

restore_previous() {
  local reason="$1" restore_error
  if ! restore_error="$("$wrangler_bin" versions deploy "${previous}@100" --yes \
    --message "restore previous version after $reason" 2>&1 >/dev/null)"; then
    show_wrangler_error "restore" "$restore_error"
    echo "$worker: restore command failed; inspect the active deployment immediately" >&2
  fi
}

if ! stage_error="$("$wrangler_bin" versions deploy "${previous}@100" "${candidate}@0" --yes \
  --message "stage $commit at 0 percent before health gate" 2>&1 >/dev/null)"; then
  show_wrangler_error "stage" "$stage_error"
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

if ! "$wrangler_bin" versions deploy "${candidate}@100" --yes \
  --message "promote health-verified $commit" >/dev/null 2>&1; then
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
