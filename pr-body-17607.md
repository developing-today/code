Closes #17607

Test-only fix for the two pm-console suite failures on main (evidence run 46503684366 at main 8e59f2e817: 899 pass / 2 fail).

Root cause: `pm-stack/platform/workers.json` gained an em dash (U+2014, line 42, #16886 row), and two test stubs base64-encode the real file's text with raw `btoa(...)`, which accepts only Latin-1 and throws `InvalidCharacterError` — `test/platform.test.ts` ("read through the fleet binary…") and, through the same stubbed read, `test/edge.test.ts` (`GET /console/api/platform` → 502 instead of 200). Production decode in `src/ops.ts` already treats the GitHub payload as UTF-8 bytes via `TextDecoder`, so production code is unchanged.

Change: both stubs now encode the file's UTF-8 bytes — `btoa(String.fromCharCode(...new TextEncoder().encode(file)))` — the idiom already used at `test/console.test.ts:53`. ASCII-only literal fixtures elsewhere are untouched.

Verification: remote dispatch of the full console suite on this head (run 46505468707, developing-today-forks/fleet) — conclusion recorded on #17607 when it lands; merge on the lane's own verification of the exact head.
