import assert from "node:assert/strict";
import test from "node:test";
import {evaluateDraft,readNotebook,writeNotebook} from "../player/notebook.mjs";

test("oracle: file source, IDs and explicit dependencies survive import and export, rich outputs never cross",()=>{
  for (const source of ["", "a\nb", "λ 😀\n🍵", "<i>untrusted</i>", "line\r\nend"]) {
    const doc = {nbformat:4,metadata:{mode:"roclet"},cells:[
      {source:["one\n","two"],cell_type:"markdown"},
      {id:"cell_1",source,cell_type:"code",metadata:{id_roclet:{deps:["cell_2"]}},outputs:[{html:"ignore"}]},
    ]};
    const draft = readNotebook(JSON.stringify(doc));
    assert.deepEqual(draft.cells[0],{id:"cell_2",cell_type:"markdown",source:"one\ntwo",deps:[]});
    assert.equal(draft.cells[1].source,source);
    assert.equal(draft.cells[1].outputs,undefined);
    assert.deepEqual(readNotebook(writeNotebook(draft)),draft);
  }
});
test("oracle: refuse partial imports, invalid identities, duplicate cells and silent guest resets",async()=>{
  const cell = {id:"x",cell_type:"code",source:"x = 4"};
  for (const cells of [[cell,cell],[{...cell,id:"?"}],[null],[{...cell,source:[1]}],
    [{...cell,cell_type:"raw"}],Array(129).fill(cell)])
    assert.throws(()=>readNotebook(JSON.stringify({nbformat:4,cells})));
  await assert.rejects(evaluateDraft({mode:"roclet",cells:[]},2,async()=>({
    restore(){},snapshot:()=>'{"v":"NB1","steps":0}',
  })),/exact cells/);
});
