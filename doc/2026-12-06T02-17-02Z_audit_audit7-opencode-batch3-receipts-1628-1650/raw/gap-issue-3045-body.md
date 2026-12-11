# test(files): complete the services/files regression matrix promised by #1646

## Finding

Merged PR #1649 fixes invalid byte-range handling and creates the first `services/files` test suite. Its test file covers the new range behavior, valid and suffix ranges, a genuinely unsatisfiable range, multipart fallback, and basic conditional requests. The current `main` test file also contains later cache-hit conditional tests from #2786.

The original #1646 acceptance criteria additionally call for tests covering a plain `HEAD` response, `If-Range`, malformed object keys (400), missing objects (404), and unsupported methods (405). These cases remain absent from `services/files/src/index.test.ts` on current `main`. This is a regression-coverage gap; this issue does not claim those runtime paths are currently broken.

## Scope

Add focused tests for the remaining #1646 cases: full-object `HEAD` status, headers, and empty body; matching and non-matching `If-Range`; malformed-key 400; missing-key 404; and unsupported-method 405. Keep the worker behavior unchanged unless a test exposes a defect, then make the smallest correction needed.

## Acceptance criteria

- Tests pin the plain `HEAD`, matching and non-matching `If-Range`, malformed key, missing key, and wrong-method behaviors described in #1646.
- Existing range and cache-conditional tests remain in place.
- `bun test` in `services/files` and `bun typecheck` pass; the package test script remains discoverable by the repository test workflow.

## Evidence

- #1646 acceptance criteria: https://github.com/developing-today-forks/opencode/issues/1646
- The merged change and original 10-test suite: https://github.com/developing-today-forks/opencode/pull/1649
- Current test file also contains the later cache-hit cases, including a cached `HEAD` 304: https://github.com/developing-today-forks/opencode/blob/main/services/files/src/index.test.ts
