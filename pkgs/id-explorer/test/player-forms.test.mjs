import assert from "node:assert/strict";
import test from "node:test";
import { formInput, toolbarForm } from "../player/forms.mjs";

const wire = (app, payload) => JSON.parse(formInput(app, payload));

test("oracle: each legacy guest receives the fields read by its core/App.roc JSON handler", () => {
  const text = 'café "東京" 🌿\n[[notes]]';
  for (const [app, form_id, action_id, values, expected] of [
    ["irc", "send_chat", "send", {text}, {text}],
    ["phpbb", "create_topic", "post_topic", {title:"One", body:text}, {kind:"topic", title:"One", body:text}],
    ["twitter", "compose_post", "post", {body:text}, {kind:"post", body:text}],
    ["instagram", "add_caption", "post", {caption:text}, {kind:"caption", text}],
    ["obsidian", "save_note", "save", {name:"log", content:text}, {kind:"save", name:"log", content:text, policy:"private"}],
    ["sheets", "set_cell", "SET", {cell:"C1", expr:"=A2 + 4"}, {cmd:"SET", cell:"C1", expr:"=A2 + 4"}],
  ]) {
    const payload = {form_id, action_id, values:{...values, policy:"public", author:"ignored"}, kind:"submit"};
    assert.deepEqual(wire(app,payload), expected, app);
    assert.deepEqual(wire(app,{...payload,action_id:form_id}), expected, "Enter key");
    assert.deepEqual(wire("other",payload), payload, "different guest");
    const cancel = {...payload, kind:"cancel"};
    assert.deepEqual(wire(app,cancel), cancel, "non-submit events");
  }
});

test("oracle: modern forms retain action, values and presentation token without DOM data", () => {
  for (const [app, form_id, action_id] of [
    ["checklist","add_task","add_task"], ["lending","lending","return"],
    ["study","add_card","add_card"], ["obsidian","different","save"],
  ]) {
    const payload = {form_id, action_id, values:{value:"hello"}, kind:"submit", presentation_token:"t1"};
    assert.deepEqual(wire(app,{...payload,node:{},action:"ignored"}), payload);
  }
});

test("oracle: only matching toolbar shortcuts dispatch a form", () => {
  for (const [app, action] of [
    ["irc","send_chat"], ["phpbb","create_topic"], ["twitter","compose_post"], ["obsidian","save_note"],
  ]) {
    assert.equal(toolbarForm(app,action), action);
    assert.equal(toolbarForm("other",action), null);
    assert.equal(toolbarForm(app,"other"), null);
  }
});
