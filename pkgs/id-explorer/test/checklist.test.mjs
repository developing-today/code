import test from "node:test";
import assert from "node:assert/strict";
import {moveTask, taskMatches, taskForm} from "../player/checklist.mjs";

test("reordering commands have the same result as swapping adjacent tasks",()=>{
  // Oracle: an adjacent swap on a plain array. Apply the emitted command
  // with the guest's remove-first convention for every possible index.
  for (let n=1;n<=60;n++) {
    const items = Array.from({length:n},(_,i)=>({id:"item-"+i}));
    for (let i=0;i<n;i++) for (const by of [-1,1]) {
      const cmd = moveTask(items,i,by);
      const target = i+by;
      if (target<0 || target>=n) {
        assert.equal(cmd,null);
        continue;
      }
      const [verb,id,place,anchor] = cmd.split(" ");
      assert.equal(verb,"move");
      const actual = items.filter(t=>t.id!==id);
      const index = place==="top" ? 0 : actual.findIndex(t=>t.id===anchor)+1;
      actual.splice(index,0,items[i]);
      const expected = items.slice();
      [expected[i],expected[target]]=[expected[target],expected[i]];
      assert.deepEqual(actual,expected);
    }
  }
});

test("search intersects the selected filter with task IDs, Unicode titles and writers",()=>{
  // Oracle: open and done partition exact matches even for repeated names.
  const a={id:"t-1",text:"Café",author:"alice",done:false};
  const b={id:"t-2",text:"Café",author:"bob",done:true};
  for(const query of [""," CAFÉ ","t-","T-2","alice","BOB","none"]) {
    const matches=filter=>[a,b].filter(t=>taskMatches(t,filter,query));
    assert.deepEqual(matches("all"),[...matches("open"),...matches("done")]);
  }
  assert.ok(taskMatches(a,"open"," CAFÉ "));
  assert.ok(taskMatches(b,"done","bob"));
  assert.ok(taskMatches(a,"all","t-1"));
  assert.ok(!taskMatches(a,"all","t-2"));
  assert.ok(!taskMatches(b,"open","t-2"));
});

test("a title is one guest form value even if it looks like a command",()=>{
  // Oracle: decode both payloads against the form contract in App.roc.
  const text='clear   "quoted" 🍀 <a>check one</a>';
  assert.deepEqual(JSON.parse(taskForm("add_task",{text,id:"one"})),{
    form_id:"add_task",action_id:"add_task",values:{text,id:"one"}
  });
  assert.deepEqual(JSON.parse(taskForm("edit_task",{text})),{
    form_id:"edit_task",action_id:"save_edit",values:{text}
  });
});
