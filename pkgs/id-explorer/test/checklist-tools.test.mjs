import test from "node:test";
import assert from "node:assert/strict";
import { taskPlan, taskMarkdown, stageTasks } from "../player/checklist.mjs";

test("pasted tasks keep order and completion while duplicates never change existing items",()=>{
  const original=[{text:"Café stop",done:false}];
  const source=[
    "## Weekend", "", "- [X] CAFE\u0301   stop", "• Read", "1. [x] Walk",
    "2) Ship", "[ ] Pay $1", "  * [ ] read", "clear", "check one", "- [X] PAY $1",
  ].join("\r\n");
  const {additions,duplicates}=taskPlan(source,original);
  assert.equal(duplicates,3);
  assert.deepEqual(additions,["Read","Walk","Ship","Pay $1","clear","check one"]
    .map(text=>({text,done:text==="Walk"})));
  assert.deepEqual(original,[{text:"Café stop",done:false}]);
  assert.deepEqual(taskPlan(source,original.concat(additions)).additions,[]);
});

test("Markdown exports just titles and status and can be pasted back as a flat list",()=>{
  const tasks=[
    {text:"[fruit](https://example.org) & <img> 🍋",done:true},
    {text:"- [x] title with *emphasis* and a \\ path",done:false},
  ];
  const output=taskMarkdown(tasks.map(t=>({...t,id:"internal-id",author:"private-writer"})));
  assert.ok(output.startsWith("- [x] "));
  assert.ok(output.includes("\n- [ ] "));
  assert.doesNotMatch(output,/internal-id|private-writer|<img>|\]\(https:/);
  assert.deepEqual(taskPlan(output,[]).additions,tasks);
});

test("a bad, oversized or full list fails as a whole",()=>{
  assert.throws(()=>taskPlan("Keep\n- [x]",[]),/line 2/);
  assert.throws(()=>taskPlan("Keep\nToo\tmany",[]),/line 2/);
  assert.throws(()=>taskPlan("Keep\n"+"A".repeat(1025),[]),/line 2/);
  assert.throws(()=>taskPlan("🍐".repeat(16385),[]),/64 KB/);
  const almostFull=Array.from({length:499},(_,i)=>({text:String(i)}));
  assert.equal(taskPlan("one\nOne",almostFull).additions.length,1);
  assert.throws(()=>taskPlan("one\ntwo",almostFull),/room for 1/);
});

test("the isolated guest must accept all entries and reopen the entire result",async()=>{
  const original=JSON.stringify({list:"garden",replica:"anna",tasks:[]});
  const additions=[{text:"clear",done:false},{text:"Water the mint",done:true}];
  const meta={id:"checklist",version:"0.1.0"};
  let dropped=false,corrupt=false;
  async function instantiate() {
    let r;
    return {
      restore(snapshot) { r=JSON.parse(snapshot); if (corrupt) r.tasks.pop(); },
      view:()=>"ready", snapshot:()=>JSON.stringify(r), records:()=>structuredClone(r),
      update(player,command) {
        assert.equal(player,1);
        if (command==="filter all") return;
        if (command.startsWith("check ")) {
          if (!dropped) r.tasks.find(t=>t.id===command.slice(6)).done=true;
        } else {
          const form=JSON.parse(command);
          assert.equal(form.form_id,"add_task");
          r.tasks.push({...form.values,done:false});
        }
      },
    };
  }
  const run=()=>stageTasks(original,additions,{instantiate,meta,player:1});
  assert.deepEqual((await run()).records().tasks.map(({text,done})=>({text,done})),additions);
  dropped=true;
  await assert.rejects(run,/could not be added exactly/);
  dropped=false;
  corrupt=true;
  await assert.rejects(run,/could not reopen/);
});
