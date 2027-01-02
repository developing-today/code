import assert from "node:assert";
import {parseDoc,permalink,dynamicMain,githubDiffMain,resolveRelative,
  licenseSidebar,docViewHtml,dirViewHtml} from "../web/docview.js";
const r=parseDoc("/doc/developing-today/code/main/abc1234/docs/a.md");
assert.equal(permalink(r),"/doc/developing-today/code/main/abc1234/docs/a.md");
assert.equal(dynamicMain(r),"/doc/developing-today/code/main/docs/a.md");
assert.ok(githubDiffMain(r).includes("compare/main...abc1234"));
assert.equal(resolveRelative(r,"b.md"),"/doc/developing-today/code/main/abc1234/docs/b.md");
assert.equal(licenseSidebar(["and",[["lic","x"],["or",[["lic","y"],["lic","z"]]]]]),"• x\n• y, z");
const html=docViewHtml(r,{text:"# Hi\n\n[x](b.md)",license:["lic","BlueOak-1.0.0"]});
assert.ok(html.includes("<h1>Hi</h1>")&&html.includes("license-sidebar")
  &&html.includes("Diff on GitHub")&&html.includes("docs/b.md"));
assert.ok(dirViewHtml("o/r","main","docs",["docs/README.md","docs/a.md"],"abc1234")
  .includes("dir-readme"));
console.log("docview ok");
