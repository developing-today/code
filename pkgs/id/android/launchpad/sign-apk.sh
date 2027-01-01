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
grep -Fxq 'Number of signers: 1' "$staging/verified" || fail 'Expected a single signer.'
grep -Fxq "Signer #1 certificate SHA-1 digest: $fingerprint" "$staging/verified" || fail 'Wrong signing certificate.'
check_apk "$apk"
grep '^package: name=' "$staging/manifest"
grep -E '^Verified using v[23] scheme|^Signer #1 certificate SHA-(1|256) digest:' "$staging/verified"
mv -- "$apk" "$output"
sha256sum "$output"
