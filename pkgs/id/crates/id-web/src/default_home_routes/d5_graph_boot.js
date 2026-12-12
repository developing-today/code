// Boot for /apps/graph: read the page data, fetch the focus frame from
// /api/d5/frame and mount the shared D5 renderer, which fetches each later
// focus the same way, then the organising panel beside it. The server
// builds every frame for the viewer, so a node the viewer may not read
// never reaches the page.
(function () {
  "use strict";
  const data = JSON.parse(document.getElementById("graph-data").textContent);
  const status = document.getElementById("status");
  data.frames = {};

  function load(focus) {
    return fetch("/api/d5/frame", {
      method: "POST",
      headers: { "content-type": "application/json", accept: "application/json" },
      body: JSON.stringify({ focus: focus, viewer: data.viewer }),
    })
      .then((response) => response.json())
      .then((body) => (body && body.ok ? body.frame : null));
  }

  const unavailable = () => {
    status.textContent = "This object is unavailable.";
  };
  load(data.focus).then((frame) => {
    if (!frame) {
      unavailable();
      return;
    }
    data.frames[data.focus] = frame;
    const handle = globalThis.IdGraphRenderer.mount(document, data, load);
    // The organising panel follows the renderer's selection.
    if (globalThis.IdGraphOrganise) globalThis.IdGraphOrganise.mount(document, data, handle, load);
  }, unavailable);
})();
