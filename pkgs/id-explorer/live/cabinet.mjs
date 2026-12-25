// Included before the example module in the Launchpad web build.
if (new URLSearchParams(location.search).get("cabinet") === "1") {
  document.body.dataset.cabinet = "1";
  const saves = document.getElementById("id-save-status");
  if (saves) document.getElementById("audit").append(saves);
}

