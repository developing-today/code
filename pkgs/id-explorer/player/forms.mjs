// A few local Roc programs predate the shared semantic submit envelope.
// Translate their declared forms only. All other guests retain the envelope
// (including presentation tokens). No form submission performs network I/O.
export function formInput(app, {form_id, action_id, values, kind, presentation_token}) {
  if (kind === "submit" && values) {
    if (app === "irc" && form_id === "send_chat")
      return JSON.stringify({text:values.text});
    if (app === "forums" && form_id === "create_topic")
      return JSON.stringify({kind:"topic", title:values.title, body:values.body});
    if (app === "microblog" && form_id === "compose_post")
      return JSON.stringify({kind:"post", body:values.body});
    if (app === "photo-feed" && form_id === "add_caption")
      return JSON.stringify({kind:"caption", text:values.caption});
    if (app === "vault" && form_id === "save_note")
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
  if (app === "forums" && action === "create_topic") return "create_topic";
  if (app === "microblog" && action === "compose_post") return "compose_post";
  if (app === "vault" && action === "save_note") return "save_note";
  return null;
}

// Preserve Roc's validation and sizing rules. The unit picker uses the
// same length suffix as the terminal and accepts decimal-comma keyboards.
export function wireEnvelope(values) {
  const {lengthUnit,...fields}=values;
  for(const name of ["run","current","volts","max"]){
    if(typeof fields[name]==="string")fields[name]=fields[name].trim().replace(/^(\d+),(\d+)$/, "$1.$2");
  }
  if(lengthUnit==="ft" && /^\d*\.?\d+$/.test(fields.run))fields.run+="ft";
  return JSON.stringify({form_id:"calculate",action_id:"calculate",kind:"submit",values:fields});
}

export function wireCalculator(surface,draft) {
  const form=surface.querySelector('form[data-form-id="calculate"]');
  const run=form?.elements.namedItem("run");
  if(!run)return;
  form.classList.add("wire-form");
  for(const input of form.querySelectorAll("input")){
    input.inputMode="decimal";
    input.required=true;
  }
  const unit=document.createElement("select");
  unit.name="lengthUnit";
  unit.setAttribute("aria-label","Length unit");
  unit.append(new Option("m","m"),new Option("ft","ft"));
  const label=run.closest("label");
  label.querySelector(".sem-field-label").textContent="One-way run";
  const distance=document.createElement("div");
  distance.className="wire-length";
  label.before(distance);
  distance.append(label,unit);
  for(const field of form.elements){
    if(field.name && typeof draft?.[field.name]==="string")field.value=draft[field.name];
  }
  const result=document.createElement("output");
  result.className="wire-result";
  result.setAttribute("aria-live","polite");
  const error=surface.querySelector(".sem-alert");
  const lines=Array.from(surface.querySelectorAll(".sem-text"));
  const roundTrip=lines.find(el=>el.textContent.startsWith("Out and back ("));
  const value=roundTrip?.textContent.match(/circuit drops (.+)$/)?.[1];
  if(error){
    result.textContent=error.textContent;
    result.classList.add("wire-error");
    error.remove();
  }else if(value){
    result.textContent="Circuit drop · "+value;
  }else{
    result.textContent="Choose a wire and enter the one-way distance.";
  }
  form.append(result);
  for(const el of lines) {
    if(el.textContent.startsWith("Enter wire <gauge>")){
      const help=document.createElement("details");
      const title=document.createElement("summary");
      title.textContent="Input examples and assumptions";
      el.before(help);
      help.append(title,el);
    }
  }
  form.addEventListener("input",()=>{
    result.textContent="Calculate to update the result.";
    result.classList.remove("wire-error");
  },{once:true});
}

// Keep edits local to their address. Only the guest can confirm a stored expression.
export function sheetsEditor() {
  let selected = "A1";
  const drafts = new Map();
  return (surface, records) => {
    const form = surface.querySelector('form[data-form-id="set_cell"]');
    if (!form) return;
    const address = form.elements.namedItem("cell");
    const expr = form.elements.namedItem("expr");
    const status = document.createElement("span");
    status.setAttribute("role", "status");
    form.append(status);
    const cells = new Map(records.cells.map(cell => [cell.id, cell]));
    const buttons = new Map();
    for (const row of surface.querySelectorAll(".sem-table tr")) {
      const label = row.cells[0];
      const id = label?.textContent.trim();
      if (!cells.has(id)) continue;
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = id;
      button.addEventListener("click", () => {
        address.value = id;
        select();
        expr.focus();
      });
      label.replaceChildren(button);
      buttons.set(id, button);
    }
    function describe() {
      const cell = cells.get(selected);
      const draft = drafts.has(selected) ? " · Unsaved draft" : "";
      status.textContent = cell ? "Value: " + cell.value + draft : "Empty cell" + draft;
    }
    function select() {
      selected = address.value.trim().toUpperCase();
      const stored = cells.get(selected)?.expr ?? "";
      if (drafts.get(selected) === stored) drafts.delete(selected);
      expr.value = drafts.get(selected) ?? stored;
      for (const [id, button] of buttons) button.setAttribute("aria-pressed", String(id === selected));
      describe();
    }
    address.value = selected;
    address.addEventListener("input", select);
    expr.addEventListener("input", () => {
      if (expr.value === (cells.get(selected)?.expr ?? "")) drafts.delete(selected);
      else drafts.set(selected, expr.value);
      describe();
    });
    select();
  };
}
