// A few local Roc programs predate the shared semantic submit envelope.
// Translate their declared forms only. All other guests retain the envelope
// (including presentation tokens). No form submission performs network I/O.
export function formInput(app, {form_id, action_id, values, kind, presentation_token}) {
  if (kind === "submit" && values) {
    if (app === "irc" && form_id === "send_chat")
      return JSON.stringify({text:values.text});
    if (app === "phpbb" && form_id === "create_topic")
      return JSON.stringify({kind:"topic", title:values.title, body:values.body});
    if (app === "twitter" && form_id === "compose_post")
      return JSON.stringify({kind:"post", body:values.body});
    if (app === "instagram" && form_id === "add_caption")
      return JSON.stringify({kind:"caption", text:values.caption});
    if (app === "obsidian" && form_id === "save_note")
      return JSON.stringify({kind:"save", name:values.name, content:values.content, policy:"private"});
    if (app === "sheets" && form_id === "set_cell")
      return JSON.stringify({cmd:"SET", cell:values.cell, expr:values.expr});
  }
  return JSON.stringify({form_id, action_id, values, kind, presentation_token});
}

// The document toolbar uses Ui.action's action string. A form shortcut
// must submit the current fields instead of writing its own name as input.
export function toolbarForm(app, action) {
  if (app === "irc" && action === "send_chat") return "send_chat";
  if (app === "phpbb" && action === "create_topic") return "create_topic";
  if (app === "twitter" && action === "compose_post") return "compose_post";
  if (app === "obsidian" && action === "save_note") return "save_note";
  return null;
}
