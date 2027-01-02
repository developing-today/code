#!/usr/bin/env bash
# Usage: bash sign-apk.sh release|debug|debug.slot.NAME INPUT-unsigned.apk OUTPUT.apk
# Run on the signing host, or in the Actions publish job with
# LAUNCHPAD_SIGNING_SECRETS_DIR pointing at the per-entry files
# fetch_signing_secrets.py wrote from the Secrets Door. No password
# or key material belongs in command arguments.
set +x
set -euo pipefail
export LC_ALL=C
usage() {
  echo 'Usage: bash sign-apk.sh release|debug|debug.slot.NAME INPUT-unsigned.apk OUTPUT.apk' >&2
  exit 2
}
[[ $# == 3 ]] || usage
variant=$1 input=$2 output=$3
[[ $input != -* && $input == *-unsigned.apk && $output != -* && $output == *.apk && $input != "$output" ]] || usage
expected=today.developing.id.launchpad
case "$variant" in
release) ;;
debug) expected+=.debug ;;
debug.slot.*)
  [[ $variant =~ ^debug\.slot\.[a-z][a-z0-9]{0,15}$ ]] || usage
  expected+=".$variant"
  ;;
*) usage ;;
esac
fail() {
  printf 'Launchpad signing failed. %s\n' "$1" >&2
  exit 1
}
[[ -f $input && -s $input && ! -e $output && ! -L $output ]] || fail 'Require a non-empty unsigned input file and a fresh output path.'
out_dir=$(dirname -- "$output")
[[ -d $out_dir && -w $out_dir ]] || fail 'Output parent directory must exist and be writable.'
tools=${ANDROID_BUILD_TOOLS:?Set ANDROID_BUILD_TOOLS to the SDK build-tools directory.}
[[ -d $tools ]] || fail 'ANDROID_BUILD_TOOLS must point to an existing directory.'
for req_tool in aapt zipalign; do
  [[ -x "$tools/$req_tool" ]] || fail "Missing required Android build tool: $req_tool"
done
if [[ -f $tools/lib/apksigner.jar ]]; then
  command -v java >/dev/null 2>&1 || fail 'java is required to run apksigner.jar.'
  signer=(java -jar "$tools/lib/apksigner.jar")
elif [[ -x $tools/apksigner ]]; then
  signer=("$tools/apksigner")
else
  fail 'Missing required Android build tool: apksigner'
fi
fingerprint=aff403ebe31a9f6955fbaeee8511e2921923d8fb
umask 077
secure=${TMPDIR:-/tmp}
if [[ -w /dev/shm ]]; then secure=/dev/shm; fi
secrets=$(mktemp -d "$secure/launchpad-key.XXXXXXXX")
staging=
cleanup() {
  rm -rf -- "$secrets"
  if [[ -n $staging ]]; then rm -rf -- "$staging"; fi
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
staging=$(mktemp -d "$out_dir/.launchpad-sign.XXXXXXXX")
check_apk() {
  "$tools/aapt" dump badging "$1" >"$staging/manifest"
  grep -Fq "package: name='$expected' " "$staging/manifest" || fail 'Unexpected Android package.'
  if grep -q '^application-debuggable' "$staging/manifest"; then
    [[ $variant != release ]] || fail 'Release must not be debuggable.'
  else
    [[ $variant == release ]] || fail 'Expected a debuggable variant.'
  fi
  "$tools/zipalign" -c 4 "$1"
}
check_apk "$input"
if "${signer[@]}" verify "$input" >/dev/null 2>&1; then fail 'Input already signed.'; fi

# Read only the shared names. Missing or mismatched material stops the build.
# Two sources, one contract: the laptop signer reads the vault through
# fleet; the Actions publish job reads the entry files it fetched from
# the Secrets Door over OIDC. Either way the material lands only in
# the 0700 temp dir above and is shredded on exit.
if [[ -n ${LAUNCHPAD_SIGNING_SECRETS_DIR:-} ]]; then
  [[ -d $LAUNCHPAD_SIGNING_SECRETS_DIR ]] || fail 'LAUNCHPAD_SIGNING_SECRETS_DIR must point to an existing directory.'
  [[ $(cat "$LAUNCHPAD_SIGNING_SECRETS_DIR/android-signing.key-alias") == openchamber ]] || fail 'Unexpected key alias.'
  base64 -d <"$LAUNCHPAD_SIGNING_SECRETS_DIR/android-signing.keystore-base64" >"$secrets/keystore"
  cat "$LAUNCHPAD_SIGNING_SECRETS_DIR/android-signing.keystore-password" >"$secrets/storepass"
  cat "$LAUNCHPAD_SIGNING_SECRETS_DIR/android-signing.key-password" >"$secrets/keypass"
else
  [[ $(fleet secrets get android-signing.key-alias) == openchamber ]] || fail 'Unexpected key alias.'
  fleet secrets get android-signing.keystore-base64 | base64 -d >"$secrets/keystore"
  fleet secrets get android-signing.keystore-password >"$secrets/storepass"
  fleet secrets get android-signing.key-password >"$secrets/keypass"
fi
for file in keystore storepass keypass; do
  [[ -s "$secrets/$file" ]] || fail 'A signing secret is missing.'
done
cert=$(keytool -exportcert -keystore "$secrets/keystore" -alias openchamber \
  -storepass:file "$secrets/storepass" | sha1sum | cut -d' ' -f1)
[[ $cert == "$fingerprint" ]] || fail 'The vault certificate does not match the registered certificate.'

apk=$staging/signed.apk
"${signer[@]}" sign --ks "$secrets/keystore" --ks-key-alias openchamber \
  --ks-pass "file:$secrets/storepass" --key-pass "file:$secrets/keypass" \
  --v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true --v4-signing-enabled false \
  --out "$apk" "$input"
"${signer[@]}" verify --verbose --print-certs "$apk" >"$staging/verified"
verify_apksigner_output() {
  local verified_file=$1 expected_fp
  expected_fp=$(printf '%s' "$2" | tr '[:upper:]' '[:lower:]')
  [[ $expected_fp =~ ^[0-9a-f]{40}$ ]] || fail 'Internal error: expected certificate fingerprint must be a 40-hex SHA-1 digest.'

  dump_verified() {
    printf '%s\n' '--- apksigner verify output ---' >&2
    cat -- "$verified_file" >&2
    printf '%s\n' '--- end apksigner verify output ---' >&2
  }

  # 1. Strictly require exactly one "Number of signers:" line whose value is 1.
  local signer_count_lines=0 signer_count_val='' line trimmed
  while IFS= read -r line || [[ -n $line ]]; do
    trimmed=${line%$'\r'}
    trimmed=${trimmed#"${trimmed%%[![:space:]]*}"}
    trimmed=${trimmed%"${trimmed##*[![:space:]]}"}
    if [[ $trimmed =~ ^Number[[:space:]]+of[[:space:]]+signers:[[:space:]]*(.*)$ ]]; then
      signer_count_lines=$((signer_count_lines + 1))
      signer_count_val=${BASH_REMATCH[1]}
    fi
  done <"$verified_file"
  if [[ $signer_count_lines -ne 1 || $signer_count_val != 1 ]]; then
    dump_verified
    fail 'Expected a single signer.'
  fi

  # 2. Defense in depth: reject any Signer #2+ lines even if signer count was spoofed.
  if grep -Eqi '^[[:space:]]*(V[0-9]+(\.[0-9]+)?[[:space:]]+)?(Hybrid[[:space:]]+(Classical|PQC)[[:space:]]+)?Signer[[:space:]]*#([2-9]|[1-9][0-9]+)\b' "$verified_file"; then
    dump_verified
    fail 'Expected a single signer.'
  fi

  # 3. Extract and strictly validate signer certificate SHA-1 digest across both
  #    apksigner 35 ("Signer #1 certificate SHA-1 digest: <hex>") and
  #    apksigner 37 ("V3.0 Signer: certificate SHA-1 digest: <hex>",
  #    "V3.0 Signer: (minSdkVersion=..., maxSdkVersion=...) certificate SHA-1 digest: <hex>",
  #    "V2 Signer: certificate SHA-1 digest: <hex>", etc.).
  #    Excludes SourceStamp and public key digests; rejects truncated/extra/wrong digests.
  local matched_certs=0 raw_digest lower_digest normalized_digest
  local signer_prefix_re='^(Signer[[:space:]]+#1:?|V[123](\.[0-9]+)?[[:space:]]+(Hybrid[[:space:]]+(Classical|PQC)[[:space:]]+)?Signer([[:space:]]*#1)?:?([[:space:]]*\([^()]*(\([^()]*\)[^()]*)*\))?)[[:space:]]+certificate[[:space:]]+(SHA-1[[:space:]]+digest|\(SHA-1[[:space:]]+digest\)):[[:space:]]*(.*)$'
  while IFS= read -r line || [[ -n $line ]]; do
    trimmed=${line%$'\r'}
    trimmed=${trimmed#"${trimmed%%[![:space:]]*}"}
    trimmed=${trimmed%"${trimmed##*[![:space:]]}"}
    if [[ $trimmed =~ $signer_prefix_re ]]; then
      matched_certs=$((matched_certs + 1))
      raw_digest=${BASH_REMATCH[9]}
      lower_digest=$(printf '%s' "$raw_digest" | tr '[:upper:]' '[:lower:]')
      if [[ $lower_digest =~ ^[0-9a-f]{40}$ ]]; then
        normalized_digest=$lower_digest
      elif [[ $lower_digest =~ ^([0-9a-f]{2}:){19}[0-9a-f]{2}$ ]]; then
        normalized_digest=${lower_digest//:/}
      else
        dump_verified
        fail 'Wrong signing certificate.'
      fi
      if [[ $normalized_digest != "$expected_fp" ]]; then
        dump_verified
        fail 'Wrong signing certificate.'
      fi
    fi
  done <"$verified_file"

  if [[ $matched_certs -lt 1 ]]; then
    dump_verified
    fail 'Wrong signing certificate.'
  fi
}
verify_apksigner_output "$staging/verified" "$fingerprint"
check_apk "$apk"
grep '^package: name=' "$staging/manifest"
grep -E '^Verified using v[23](\.[0-9]+)? scheme|^[[:space:]]*(Signer[[:space:]]+#1:?|V[123](\.[0-9]+)?[[:space:]]+(Hybrid[[:space:]]+(Classical|PQC)[[:space:]]+)?Signer([[:space:]]*#1)?:?([[:space:]]*\([^()]*(\([^()]*\)[^()]*)*\))?)[[:space:]]+certificate[[:space:]]+(SHA-(1|256)[[:space:]]+digest|\(SHA-(1|256)[[:space:]]+digest\)):' "$staging/verified"
mv -- "$apk" "$output"
sha256sum "$output"
