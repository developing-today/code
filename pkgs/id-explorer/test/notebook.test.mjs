import assert from "node:assert/strict";
import test from "node:test";
import {nextDocument} from "../player/notebook-library.mjs";
import {filename,sourceNotebook,evaluateDraft,readNotebook,writeNotebook} from "../player/notebook.mjs";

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

test("manual checkpoints survive typing, history is bounded and only source is retained",()=>{
  let doc;
  const save=(source,automatic,now)=>doc=nextDocument(doc,{id:"entry",title:" Ideas ",source},automatic,now);
  save("a",false,0);
  assert.equal(doc.title,"Ideas");
  const initial=doc;
  assert.equal(save("a",true,100),initial);
  save("b",true,1000);
  save("c",true,30999);
  assert.deepEqual(doc.versions.map(v=>v.source),["c","a"]);
  save("d",true,31000);
  save("d",false,32000);
  save("e",true,33000);
  assert.deepEqual(doc.versions.map(v=>v.source),["e","d","c","a"]);
  assert.equal(doc.versions[1].automatic,false);
  assert.equal(doc.revision,6);
  for (let i=0;i<16;i++) save(String(i),false,34000+i);
  assert.deepEqual(doc.versions.map(v=>Number(v.source)),[15,14,13,12,11,10,9,8]);
  assert.throws(()=>save("🍵".repeat(65537),false,0),/256 KB/);
  assert.throws(()=>nextDocument(doc,{title:"  ",source:"x"},false,0),/name/);
  assert.equal(filename("../my:log?. " ),"-my-log-");
  assert.equal(filename("..."),"Notebook");
});

test("normalized imports near the byte limit are exportable and source never includes output",()=>{
  const draft={mode:"ipynb",cells:[{id:"x",cell_type:"markdown",deps:[],source:"x".repeat(261980)}]};
  assert.deepEqual(readNotebook(sourceNotebook(draft)),draft);
  assert.throws(()=>readNotebook(writeNotebook(draft)),/256 KB/);
  const compact=JSON.stringify({nbformat:4,cells:[{cell_type:"markdown",source:"x".repeat(262070)}]});
  assert.throws(()=>sourceNotebook(readNotebook(compact)),/metadata/);
  const code={...draft.cells[0],source:"1 + 2",cell_type:"code",execution_count:4,outputs:[{text:"secret"}]};
  const [cell]=JSON.parse(sourceNotebook({mode:"ipynb",cells:[code]})).cells;
  assert.deepEqual(cell.outputs,[]);
  assert.equal(cell.execution_count,null);
});
