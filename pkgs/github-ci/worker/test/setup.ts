import { afterEach } from "vitest";
import { resetMirrorSchemaMemoForTests } from "../src/mirror";
import { resetDdlMemoForTests } from "../src/turso";

// Schema-ensure memos (#37270) are isolate-global by design; tests
// capture the DDL each event sends, so reset between cases.
afterEach(() => {
  resetDdlMemoForTests();
  resetMirrorSchemaMemoForTests();
});
