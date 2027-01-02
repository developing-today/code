#!/usr/bin/env bash
# Automated end-to-end verification tests for pkgs/id/android/launchpad/sign-apk.sh.
#
# Named oracle:
#   - Android build-tools 35.0.0 and 37.0.0 `apksigner verify --verbose --print-certs`
#     output contract (`com.android.apksigner.ApkSignerTool`), verified directly against
#     real build-tools/35.0.0 and build-tools/37.0.0 jars:
#       * 35.0.0: "Number of signers: 1" + "Signer #1 certificate SHA-1 digest: <40-hex>"
#       * 37.0.0: "Number of signers: 1" + "V3.0 Signer: certificate SHA-1 digest: <40-hex>"
#                 (and V2 Signer / V3.1 Signer / V3.2 Hybrid Classical & PQC Signer /
#                  minSdkVersion parenthetical forms / "Source Stamp Signer:")
#   - Security invariant oracle: sign-apk.sh MUST execute end-to-end, require exactly
#     one signer (rejecting 0, 2, duplicate count, or Signer #2+ including V3.2 Hybrid
#     Classical/PQC Signer #2+), require exact normalized 40-hex SHA-1 match against the
#     pinned Launchpad release certificate fingerprint
#     (aff403ebe31a9f6955fbaeee8511e2921923d8fb), never confuse public-key, DN-injected,
#     or SourceStamp / "Source Stamp Signer:" digests for the signer certificate digest,
#     reject prefix/truncated/extra-char/malformed digests, print signer SHA-1/SHA-256
#     summary lines on stdout on pass, and dump full apksigner verification output to
#     stderr on failure.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET="$SCRIPT_DIR/sign-apk.sh"
EXPECTED_FP="aff403ebe31a9f6955fbaeee8511e2921923d8fb"
EXPECTED_FP_UPPER="AFF403EBE31A9F6955FBAEEE8511E2921923D8FB"
EXPECTED_FP_COLON="AF:F4:03:EB:E3:1A:9F:69:55:FB:AE:EE:85:11:E2:92:19:23:D8:FB"
EXPECTED_FP_COLON_LOWER="af:f4:03:eb:e3:1a:9f:69:55:fb:ae:ee:85:11:e2:92:19:23:d8:fb"
WRONG_FP="0000000000000000000000000000000000000000"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

TOOLS="$TMP/build-tools"
FAKE_BIN="$TMP/bin"
SECRETS="$TMP/secrets"
mkdir -p "$TOOLS" "$FAKE_BIN" "$SECRETS"

# Stub aapt: emits valid non-debuggable release package manifest for today.developing.id.launchpad
cat >"$TOOLS/aapt" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == dump && ${2:-} == badging ]]; then
  printf "package: name='today.developing.id.launchpad' versionCode='1' versionName='0.1'\n"
  exit 0
fi
exit 1
EOF
chmod +x "$TOOLS/aapt"

# Stub zipalign: always reports alignment valid
cat >"$TOOLS/zipalign" <<'EOF'
#!/usr/bin/env bash
exit 0
EOF
chmod +x "$TOOLS/zipalign"

# Stub apksigner:
# - `verify <input-unsigned.apk>`: exits 1 (unsigned)
# - `sign ... --out <out> <in>`: copies input to output
# - `verify --verbose --print-certs <signed>`: prints $MOCK_APKSIGNER_VERIFY_FILE
cat >"$TOOLS/apksigner" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
cmd=${1:-}
shift || true
case "$cmd" in
sign)
  out=''
  in_file=''
  while [[ $# -gt 0 ]]; do
    case "$1" in
    --out)
      out=$2
      shift 2
      ;;
    --*)
      shift 2
      ;;
    *)
      in_file=$1
      shift
      ;;
    esac
  done
  cp -- "$in_file" "$out"
  exit 0
  ;;
verify)
  if [[ ${1:-} == --verbose ]]; then
    cat -- "$MOCK_APKSIGNER_VERIFY_FILE"
    exit 0
  fi
  # Plain `verify "$input"` checks that unsigned input is not already signed.
  exit 1
  ;;
*)
  exit 1
  ;;
esac
EOF
chmod +x "$TOOLS/apksigner"

# Stub keytool + sha1sum wrapper so sign-apk.sh's unweakened hardcoded vault-cert check
# exercises the full real script end-to-end without introducing any env backdoor into sign-apk.sh.
REAL_SHA1SUM="$(command -v sha1sum)"
cat >"$FAKE_BIN/keytool" <<'EOF'
#!/usr/bin/env bash
printf 'TEST_CERT_SENTINEL'
EOF
chmod +x "$FAKE_BIN/keytool"

cat >"$FAKE_BIN/sha1sum" <<EOF
#!/usr/bin/env bash
if [[ \$# -eq 0 ]]; then
  data=\$(cat)
  if [[ \$data == 'TEST_CERT_SENTINEL' ]]; then
    printf '%s  -\n' '$EXPECTED_FP'
    exit 0
  fi
  printf '%s' "\$data" | '$REAL_SHA1SUM'
  exit \$?
fi
exec '$REAL_SHA1SUM' "\$@"
EOF
chmod +x "$FAKE_BIN/sha1sum"

printf 'openchamber' >"$SECRETS/android-signing.key-alias"
printf 'dummy-keystore-bytes' | base64 >"$SECRETS/android-signing.keystore-base64"
printf 'dummy-storepass\n' >"$SECRETS/android-signing.keystore-password"
printf 'dummy-keypass\n' >"$SECRETS/android-signing.key-password"

INPUT_APK="$TMP/release-unsigned.apk"
printf 'unsigned-apk-payload' >"$INPUT_APK"

pass_count=0
case_idx=0

run_case() {
  local name=$1 expect_status=$2 expect_stderr_substr=$3 verify_payload=$4
  case_idx=$((case_idx + 1))
  local vfile="$TMP/verify-$case_idx.txt"
  local out_apk="$TMP/out-$case_idx.apk"
  printf '%s' "$verify_payload" >"$vfile"

  local stdout_file="$TMP/stdout-$case_idx.txt"
  local stderr_file="$TMP/stderr-$case_idx.txt"
  set +e
  PATH="$FAKE_BIN:$PATH" \
    ANDROID_BUILD_TOOLS="$TOOLS" \
    LAUNCHPAD_SIGNING_SECRETS_DIR="$SECRETS" \
    MOCK_APKSIGNER_VERIFY_FILE="$vfile" \
    bash "$TARGET" release "$INPUT_APK" "$out_apk" >"$stdout_file" 2>"$stderr_file"
  local rc=$?
  set -e

  if [[ $expect_status == PASS ]]; then
    if [[ $rc -ne 0 ]]; then
      echo "FAIL [$name]: expected PASS (rc=0), got rc=$rc" >&2
      echo "  stderr:" >&2
      cat "$stderr_file" >&2
      exit 1
    fi
    if [[ ! -f $out_apk ]]; then
      echo "FAIL [$name]: expected signed output APK at $out_apk" >&2
      exit 1
    fi
    if ! grep -q "package: name='today.developing.id.launchpad'" "$stdout_file"; then
      echo "FAIL [$name]: expected package summary on stdout" >&2
      cat "$stdout_file" >&2
      exit 1
    fi
    if ! grep -Eq 'certificate[[:space:]]+(SHA-1[[:space:]]+digest|\(SHA-1[[:space:]]+digest\)):' "$stdout_file"; then
      echo "FAIL [$name]: expected certificate SHA-1 summary line on stdout" >&2
      cat "$stdout_file" >&2
      exit 1
    fi
    if grep -Eq 'certificate[[:space:]]+SHA-256[[:space:]]+digest:' "$vfile" &&
      ! grep -Eq 'certificate[[:space:]]+SHA-256[[:space:]]+digest:' "$stdout_file"; then
      echo "FAIL [$name]: expected certificate SHA-256 summary line on stdout" >&2
      cat "$stdout_file" >&2
      exit 1
    fi
  else
    if [[ $rc -eq 0 ]]; then
      echo "FAIL [$name]: expected FAIL (rc!=0), got rc=0" >&2
      echo "  stdout:" >&2
      cat "$stdout_file" >&2
      exit 1
    fi
    if [[ -e $out_apk ]]; then
      echo "FAIL [$name]: failed signing must not write output APK $out_apk" >&2
      exit 1
    fi
    if [[ -n $expect_stderr_substr ]] && ! grep -Fq "$expect_stderr_substr" "$stderr_file"; then
      echo "FAIL [$name]: stderr missing expected diagnostic '$expect_stderr_substr'" >&2
      echo "  stderr:" >&2
      cat "$stderr_file" >&2
      exit 1
    fi
    if ! grep -Fq -- '--- apksigner verify output ---' "$stderr_file"; then
      echo "FAIL [$name]: stderr missing dumped apksigner verify diagnostics" >&2
      cat "$stderr_file" >&2
      exit 1
    fi
  fi
  pass_count=$((pass_count + 1))
  echo "OK [$pass_count]: $name ($expect_status)"
}

# --- PASS CASES ---

# 1. Exact apksigner 35.0.0 output
run_case "apksigner 35 exact format" PASS "" \
  "Verifies
Verified using v1 scheme (JAR signing): false
Verified using v2 scheme (APK Signature Scheme v2): true
Verified using v3 scheme (APK Signature Scheme v3): true
Verified using v3.1 scheme (APK Signature Scheme v3.1): false
Verified using v4 scheme (APK Signature Scheme v4): false
Verified for SourceStamp: false
Number of signers: 1
Signer #1 certificate DN: CN=Launchpad
Signer #1 certificate SHA-256 digest: 03dedbdd4358433ab8fc2dc2b867ad59cd49d820bc22cc159ebcfd1aaacf8b4f
Signer #1 certificate SHA-1 digest: $EXPECTED_FP
Signer #1 certificate MD5 digest: 5877b8c2d9db87f8a679ca29a5266ecc
Signer #1 key algorithm: RSA
Signer #1 key size (bits): 2048
Signer #1 public key SHA-1 digest: 1111111111111111111111111111111111111111
"

# 2. Exact apksigner 37.0.0 V3.0 output (captured directly from build-tools/37.0.0)
run_case "apksigner 37 exact V3.0 format" PASS "" \
  "Verifies
Verified using v1 scheme (JAR signing): false
Verified using v2 scheme (APK Signature Scheme v2): true
Verified using v3 scheme (APK Signature Scheme v3): true
Verified using v3.1 scheme (APK Signature Scheme v3.1): false
Verified using v3.2 scheme (APK Signature Scheme v3.2): false
Verified using v4 scheme (APK Signature Scheme v4): false
Verified for SourceStamp: false
Number of signers: 1
V3.0 Signer: certificate DN: CN=Launchpad
V3.0 Signer: certificate SHA-256 digest: 03dedbdd4358433ab8fc2dc2b867ad59cd49d820bc22cc159ebcfd1aaacf8b4f
V3.0 Signer: certificate SHA-1 digest: $EXPECTED_FP
V3.0 Signer: certificate MD5 digest: 5877b8c2d9db87f8a679ca29a5266ecc
V3.0 Signer: key algorithm: RSA
V3.0 Signer: key size (bits): 2048
V3.0 Signer: public key SHA-1 digest: 1111111111111111111111111111111111111111
"

# 3. Exact apksigner 37.0.0 V2-only format
run_case "apksigner 37 exact V2 format" PASS "" \
  "Verifies
Verified using v2 scheme (APK Signature Scheme v2): true
Verified using v3 scheme (APK Signature Scheme v3): false
Number of signers: 1
V2 Signer: certificate DN: CN=Launchpad
V2 Signer: certificate SHA-1 digest: $EXPECTED_FP
"

# 4. apksigner 37 V3.0 with minSdkVersion/maxSdkVersion parenthetical (including nested dev release)
run_case "apksigner 37 V3.1 parenthetical sdk metadata" PASS "" \
  "Verifies
Verified using v3.1 scheme (APK Signature Scheme v3.1): true
Number of signers: 1
V3.1 Signer: (minSdkVersion=34 (dev release=true), maxSdkVersion=2147483647) certificate SHA-1 digest: $EXPECTED_FP
"

# 5. Uppercase hex digest
run_case "uppercase SHA-1 hex" PASS "" \
  "Verifies
Verified using v3 scheme (APK Signature Scheme v3): true
Number of signers: 1
V3.0 Signer: certificate SHA-1 digest: $EXPECTED_FP_UPPER
"

# 6. Colon-separated uppercase hex + leading/trailing whitespace + extra metadata & SourceStamp lines
run_case "colon-separated uppercase hex with padding and extra metadata" PASS "" \
  "Verifies
Verified using v2 scheme (APK Signature Scheme v2): true
Verified using v3 scheme (APK Signature Scheme v3): true
  Number of signers:   1  
  Signer #1 certificate DN: CN=Launchpad  
  Signer #1 certificate SHA-1 digest:   $EXPECTED_FP_COLON   
SourceStamp certificate SHA-1 digest: $WRONG_FP
Signer #1 public key SHA-1 digest: $WRONG_FP
"

# 7. Colon-separated lowercase hex with (SHA-1 digest) parenthesized label
run_case "colon-separated lowercase hex with (SHA-1 digest) label" PASS "" \
  "Verifies
Verified using v3 scheme (APK Signature Scheme v3): true
Number of signers: 1
Signer #1 certificate (SHA-1 digest): $EXPECTED_FP_COLON_LOWER
"

# 8. apksigner 37 V3.2 Hybrid Classical + Hybrid PQC Signer format (both SHA-256 and SHA-1 summary)
run_case "apksigner 37 V3.2 Hybrid Classical and PQC signers" PASS "" \
  "Verifies
Verified using v3.2 scheme (APK Signature Scheme v3.2): true
Number of signers: 1
V3.2 Hybrid Classical Signer: (minSdkVersion=37, maxSdkVersion=2147483647) certificate DN: CN=Launchpad
V3.2 Hybrid Classical Signer: (minSdkVersion=37, maxSdkVersion=2147483647) certificate SHA-256 digest: 03dedbdd4358433ab8fc2dc2b867ad59cd49d820bc22cc159ebcfd1aaacf8b4f
V3.2 Hybrid Classical Signer: (minSdkVersion=37, maxSdkVersion=2147483647) certificate SHA-1 digest: $EXPECTED_FP
V3.2 Hybrid PQC Signer: (minSdkVersion=37, maxSdkVersion=2147483647) certificate DN: CN=Launchpad
V3.2 Hybrid PQC Signer: (minSdkVersion=37, maxSdkVersion=2147483647) certificate SHA-256 digest: 03dedbdd4358433ab8fc2dc2b867ad59cd49d820bc22cc159ebcfd1aaacf8b4f
V3.2 Hybrid PQC Signer: (minSdkVersion=37, maxSdkVersion=2147483647) certificate SHA-1 digest: $EXPECTED_FP
"

# --- FAIL CASES ---

# 9. Wrong SHA-1 digest (must fail and dump verify diagnostics)
run_case "wrong SHA-1 digest rejected with diagnostics" FAIL "$WRONG_FP" \
  "Verifies
Verified using v3 scheme (APK Signature Scheme v3): true
Number of signers: 1
V3.0 Signer: certificate SHA-1 digest: $WRONG_FP
"

# 10. Zero signers
run_case "0 signers rejected" FAIL "Number of signers: 0" \
  "Verifies
Number of signers: 0
V3.0 Signer: certificate SHA-1 digest: $EXPECTED_FP
"

# 11. Two signers
run_case "2 signers rejected" FAIL "Number of signers: 2" \
  "Verifies
Number of signers: 2
Signer #1 certificate SHA-1 digest: $EXPECTED_FP
Signer #2 certificate SHA-1 digest: $WRONG_FP
"

# 12. Spoofed Number of signers: 1 with Signer #2 line present
run_case "spoofed single signer with Signer #2 rejected" FAIL "Signer #2" \
  "Verifies
Number of signers: 1
Signer #1 certificate SHA-1 digest: $EXPECTED_FP
Signer #2 certificate SHA-1 digest: $EXPECTED_FP
"

# 13. Duplicate Number of signers lines
run_case "duplicate Number of signers lines rejected" FAIL "Expected a single signer." \
  "Verifies
Number of signers: 1
Number of signers: 1
V3.0 Signer: certificate SHA-1 digest: $EXPECTED_FP
"

# 14. Truncated (39-char) prefix SHA-1 digest
run_case "truncated 39-hex SHA-1 rejected" FAIL "Wrong signing certificate." \
  "Verifies
Number of signers: 1
V3.0 Signer: certificate SHA-1 digest: ${EXPECTED_FP%?}
"

# 15. Extra-character (41-char) SHA-1 digest
run_case "extra-char 41-hex SHA-1 rejected" FAIL "Wrong signing certificate." \
  "Verifies
Number of signers: 1
V3.0 Signer: certificate SHA-1 digest: ${EXPECTED_FP}0
"

# 16. Prefix + trailing junk token on SHA-1 line
run_case "SHA-1 with trailing garbage rejected" FAIL "Wrong signing certificate." \
  "Verifies
Number of signers: 1
Signer #1 certificate SHA-1 digest: $EXPECTED_FP extra
"

# 17. Malformed colon placement
run_case "malformed colon placement rejected" FAIL "Wrong signing certificate." \
  "Verifies
Number of signers: 1
Signer #1 certificate SHA-1 digest: a:ff403ebe31a9f6955fbaeee8511e2921923d8fb
"

# 18. Missing signer certificate SHA-1 (only public key SHA-1 matches expected!)
run_case "public key SHA-1 cannot spoof certificate SHA-1" FAIL "Wrong signing certificate." \
  "Verifies
Number of signers: 1
V3.0 Signer: public key SHA-1 digest: $EXPECTED_FP
"

# 19. Missing signer certificate SHA-1 (only SourceStamp SHA-1 matches expected!)
run_case "SourceStamp SHA-1 cannot spoof signer certificate SHA-1" FAIL "Wrong signing certificate." \
  "Verifies
Number of signers: 1
SourceStamp certificate SHA-1 digest: $EXPECTED_FP
"

# 20. Second signer cert SHA-1 mismatch in same output (e.g. mixed V2/V3 cert mismatch)
run_case "mixed good + bad cert SHA-1 lines rejected" FAIL "$WRONG_FP" \
  "Verifies
Number of signers: 1
V3.0 Signer: certificate SHA-1 digest: $EXPECTED_FP
V2 Signer: certificate SHA-1 digest: $WRONG_FP
"

# 21. Synthetic V3.2 Hybrid Classical Signer #2 spoof rejected even with Number of signers: 1
run_case "V3.2 Hybrid Classical Signer #2 spoof rejected" FAIL "Expected a single signer." \
  "Verifies
Number of signers: 1
V3.0 Signer: certificate SHA-1 digest: $EXPECTED_FP
V3.2 Hybrid Classical Signer #2: certificate SHA-1 digest: $WRONG_FP
"

# 22. Synthetic V3.2 Hybrid PQC Signer #2 spoof rejected even with Number of signers: 1
run_case "V3.2 Hybrid PQC Signer #2 spoof rejected" FAIL "Expected a single signer." \
  "Verifies
Number of signers: 1
V3.0 Signer: certificate SHA-1 digest: $EXPECTED_FP
V3.2 Hybrid PQC Signer #2: certificate SHA-1 digest: $WRONG_FP
"

# 23. DN injection spoof alone (no real certificate SHA-1 digest line) rejected
run_case "DN injection spoof rejected (no real cert digest)" FAIL "Wrong signing certificate." \
  "Verifies
Number of signers: 1
V3.0 Signer: certificate DN: CN=Evil certificate SHA-1 digest: $EXPECTED_FP
"

# 24. DN injection spoof paired with wrong real certificate SHA-1 digest rejected
run_case "DN injection spoof with wrong real cert digest rejected" FAIL "$WRONG_FP" \
  "Verifies
Number of signers: 1
V3.0 Signer: certificate DN: CN=Evil certificate SHA-1 digest: $EXPECTED_FP
V3.0 Signer: certificate SHA-1 digest: $WRONG_FP
"

# 25. apksigner 37 Source Stamp Signer spoof rejected
run_case "apksigner 37 Source Stamp Signer spoof rejected" FAIL "Wrong signing certificate." \
  "Verifies
Number of signers: 1
Source Stamp Signer: certificate SHA-1 digest: $EXPECTED_FP
"

echo "PASS: test-sign-apk.sh ($pass_count/$pass_count cases passed)"
