# Editing a notebook in Launchpad

Open Notebook and edit the example, or choose **New notebook**. Add a text
cell for notes or a code cell for an expression. Try `price = 12` in one
cell and `price * 3` in another. **Run all** or Ctrl/⌘ + Enter evaluates
the page. Dependency order allows a reference before the definition.
Document order runs from top to bottom. Move a cell with its arrow buttons.

The editor keeps pending text on the device. It replaces the live Roc model
only after a separate instance has restored the proposed NB1 snapshot and
returned the same inputs. A resize must leave the selection and draft alone.
An error in one expression appears beside its cell. Python, HTML rendering
and external kernels are unavailable. No cell content is sent to discussion.

**Save here** uses the existing browser slot for this app version. The slot
is shared with other people using the same browser profile. Keep a separate
copy with **Download .ipynb**. A file carries cell source, IDs, explicit
dependencies, evaluation mode and current plain outputs. Import takes only
the source, IDs and dependency metadata from a v4 file. Review the draft
before running it. Outputs, attachments, rich display data and unrelated
metadata are not imported. Keep the original file.

The player also checks the browser slot again after asynchronous work and
before writes or removals. When another tab changes a slot, the first action
refreshes the available copy and stops. Restore to inspect it, or explicitly
choose to replace it. Browser locks serialize cooperating writers when
available. Storage without locks still has a race between the last read
and the write. Browser storage and file transfer do not imply peer sync.

## Verification

From `pkgs/id-explorer`, use the Fleet browser runner with Playwright and
`starter-tools.nix`. Run `bash ../id/examples/roc-web-wasm/build-apps.sh notebook`,
then `CHROME_BIN="$(command -v chromium)" node --experimental-transform-types test/notebook-browser.mjs`.
Set `ID_TEST_BROWSER` to `firefox` or `webkit` for the corresponding Playwright engine.
The test uses the shipped player, real guest, isolated browser storage and
the response headers of the Worker.
