import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { starterResponse } from "../src/starter.ts";

const page = await readFile(new URL("../player/index.html",import.meta.url),"utf8");
async function policy(query) {
  const response = await starterResponse(new Request("https://id.test/try/player/?"+query),{
    fetch:async request=>{
      assert.equal(new URL(request.url).search,"");
      return new Response(page,{headers:{"content-type":"text/html"}});
    },
  });
  return response.headers.get("content-security-policy").split("; ");
}

// A stricter HTML policy also applies to pictures in the shadow root.
// Both policies must allow the same-origin public raster endpoint.
test("Chat and Forums permit same-origin pictures without external embeds", async()=>{
  assert.match(page,/content="img-src 'self'; media-src 'none'; frame-src 'none'"/);
  for (const id of ["chat","irc","forums","phpbb"]) {
    const rules = await policy("app="+id);
    assert.ok(rules.includes("img-src 'self'"));
    assert.ok(rules.includes("frame-src 'none'"));
  }
});
