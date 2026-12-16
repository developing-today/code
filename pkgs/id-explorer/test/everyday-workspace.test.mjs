import assert from "node:assert/strict";
import { test } from "node:test";
import { tools } from "../starter/tools.mjs";
import { parseFile } from "../starter/model.mjs";
import { workspaceText, readWorkspace, maxWorkspaceBytes, workspaceFormat } from "../starter/compare.mjs";

test("every calculator preserves unfinished drafts separately from valid, editable comparisons",()=>{
  for (const tool of tools) {
    const data = {version:1,app:tool.id};
    for (const f of tool.fields) data[f.name] = f.example;
    if (tool.id==="recipe-scaler") data.items = [{label:"cup",amount:"1"}];
    const pin = {label:"Option 8",data};
    const draft = {...data,[tool.fields[0].name]:""};
    if (data.items) draft.items = [...data.items,{label:"",amount:""}];

    // A version-one input file remains usable and a workspace captures
    // the exact draft. Cached commands or calculated text never survive.
    assert.deepEqual(parseFile(JSON.stringify(data)),data);
    const text = workspaceText(draft,[{...pin,lines:["forged"]}]);
    assert.deepEqual(JSON.parse(text),{format:workspaceFormat,draft,pins:[pin]});
    const file = JSON.parse(text);
    file.pins[0].lines = ["forged"];
    file.draft.command = "untrusted";
    assert.deepEqual(readWorkspace(JSON.stringify(file),tool.id),{format:workspaceFormat,draft,pins:[pin]});
  }
});

test("reject malformed, oversized or mismatched backups without changing the current form",()=>{
  const draft = {version:1,app:"trip-cost",miles:"600",mpg:"30",fuel:"3.5",travelers:"2"};
  const pin = {label:"Option 1",data:draft};
  const doc = {format:workspaceFormat,draft,pins:[pin]};
  const invalid = [
    {...doc,format:"future"},
    {...doc,draft:{...draft,mpg:[]}},
    {...doc,pins:[pin,pin]},
    {...doc,pins:[{...pin,label:"Option 9"}]},
    {...doc,pins:Array(9).fill(pin)},
    {...doc,pins:[{...pin,data:{...draft,fuel:""}}]},
    {...doc,pins:[{...pin,data:{version:1,app:"bill-split",bill:"10",tip:"0",people:"2"}}]},
    {...doc,padding:"x".repeat(maxWorkspaceBytes)},
  ];
  for (const file of invalid)
    assert.throws(()=>readWorkspace(JSON.stringify(file)),/unchanged/);
  assert.throws(()=>readWorkspace(JSON.stringify(doc),"bill-split"),/unchanged/);
  assert.throws(()=>readWorkspace("{"),/unchanged/);
});
