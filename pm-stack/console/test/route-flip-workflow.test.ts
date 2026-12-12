import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const workflow = readFileSync(
  resolve(import.meta.dir, "../../../.github/workflows/pm-console-edge-deploy.yml"),
  "utf8",
);

test("the edge pipeline grants OIDC only to a route flip after the exact-SHA health gate", () => {
  expect(workflow).toMatch(/permissions:\s+contents:\s*read\s+id-token:\s*write/);
  expect(workflow).toMatch(/deploy:\s+# Manual dispatches[\s\S]*?if:\s*github\.ref == 'refs\/heads\/main'/);
  const health = workflow.indexOf("- name: Check the deployed Worker answers");
  const flip = workflow.indexOf("- name: Flip M1 routes after the exact-SHA health gate");
  expect(health).toBeGreaterThanOrEqual(0);
  expect(flip).toBeGreaterThan(health);
  const callback = workflow.slice(flip);
  expect(callback).toContain("inputs.rollback_version == ''");
  expect(callback).toContain("inputs.scratch != 'true'");
  expect(callback).toContain("audience=pm-route-flip");
  expect(callback).toContain("/internal/deploy-route-flip");
  expect(workflow).toMatch(
    /- name: Deploy\s+if: steps\.secrets\.outputs\.ready == 'true' && inputs\.rollback_version == '' && inputs\.scratch != 'true'/,
  );
  expect(workflow).toMatch(
    /- name: Check the deployed Worker answers\s+if: steps\.secrets\.outputs\.ready == 'true' && inputs\.rollback_version == '' && inputs\.scratch != 'true'/,
  );
});
