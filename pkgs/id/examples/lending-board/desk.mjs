import { WebWasmApp } from "../roc-web-wasm/web/runtime.mjs";

const $ = id => document.getElementById(id);
const make = (tag, text, cls = "") => {
  const el = document.createElement(tag);
  el.className = cls;
  el.textContent = text;
  return el;
};

function snapshot(rows) {
  const doc = document.implementation.createHTMLDocument("Toolroom availability");
  const meta = doc.createElement("meta");
  meta.name = "viewport";
  meta.content = "width=device-width, initial-scale=1";
  doc.head.append(meta, make("style", "body{font:18px/1.5 system-ui;color:#19372c;max-width:650px;margin:8vw auto;padding:20px}article{border-top:1px solid #9ead9e;padding:18px 0}code{font-size:14px}h2{margin:4px 0}p{margin:0 0 20px}"));
  doc.body.append(make("h1","Toolroom"), make("p","Availability snapshot · " + new Date().toISOString()));
  for (const row of rows) {
    const item = doc.createElement("article");
    item.append(make("code", row.code), make("h2", row.name), make("strong", row.available ? "Available" : "On loan"));
    doc.body.append(item);
  }
  return "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">" + doc.head.innerHTML +
    "</head><body>" + doc.body.innerHTML + "</body></html>";
}

async function start() {
  const bytes = Uint8Array.from(atob($("module").textContent), c => c.charCodeAt(0));
  const guest = await WebWasmApp.instantiate(bytes);
  function render() {
    const {equipment, active_loan_count: count} = guest.records();
    $("summary").textContent = (equipment.length - count) + " of " + equipment.length + " available";
    const member = $("person").value;
    $("list").replaceChildren();
    for (const row of equipment) {
      const card = make("article", "");
      const heading = make("header", "");
      heading.append(make("code", row.code), make("span", row.available ? "Available" : "On loan", row.available ? "badge" : "badge out"));
      const mine = row.borrower_code === member;
      const action = make("button", row.available ? "Check out" : mine ? "Return" : "With another member");
      action.disabled = !row.available && !mine;
      action.setAttribute("aria-label", action.textContent + " " + row.name);
      action.onclick = () => {
        if (!row.available && !confirm("Return " + row.name + "?")) return;
        guest.update(1, [row.available ? "checkout" : "return", row.code, member].join(" "));
        const result = guest.records();
        $("status").textContent = result.ok ? row.name + (row.available ? " checked out." : " returned.") : "Could not update the loan.";
        render();
        $(row.code).querySelector("button").focus({preventScroll:true});
      };
      card.id = row.code;
      card.append(heading, make("h2", row.name), action);
      $("list").append(card);
    }
  }
  $("person").onchange = () => { $("status").textContent = ""; render(); };
  $("save").onclick = () => {
    let publicRows;
    guest.update(1, "glance");
    try { publicRows = guest.records().equipment; }
    finally { guest.update(1, "desk"); }
    const file = new Blob([snapshot(publicRows)], {type:"text/html;charset=utf-8"});
    const link = make("a","");
    link.href = URL.createObjectURL(file);
    link.download = "Availability.html";
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    $("status").textContent = "Availability snapshot prepared.";
  };
  render();
  $("save").disabled = false;
}
start().catch(() => { $("summary").textContent = "Open this file in a browser with WebAssembly enabled."; });
