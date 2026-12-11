import { describe, expect, test } from "bun:test";
import { cardCommentHtml, commentFormHtml } from "../src/render-core.ts";
import { refKey } from "../src/model.ts";
import { STANDING_IDENTITIES } from "../src/registry.ts";

// Oracle (#21876): the shared comment submit handler reads the operator
// token from the submitted form's `operatorToken` field before falling
// back to the token saved in the browser, so every comment form —
// including the attention-page card form — must render its own token
// entry. Without one, a fresh browser gets a 401 "operator token
// required or invalid" with no way to supply the token once the #941
// operator-token secret is provisioned.
const opts = { identities: STANDING_IDENTITIES };
const ref = refKey({ repo: "developing-today/code", number: 21876 });

describe("card comment operator token (#21876)", () => {
  test("card comment form renders an operator-token password input", () => {
    const html = cardCommentHtml(ref, ref, undefined, opts);
    expect(html).toContain('type="password"');
    expect(html).toContain('name="operatorToken"');
    expect(html).toContain("data-forget-operator-token");
  });

  test("standalone comment form keeps its operator-token input", () => {
    const html = commentFormHtml(ref, opts);
    expect(html).toContain('name="operatorToken"');
    expect(html).toContain("data-forget-operator-token");
  });
});
