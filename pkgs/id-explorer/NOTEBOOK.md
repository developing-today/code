# Editing a notebook in Launchpad

Open Notebook and edit the example, or choose **New notebook**. Add a text
cell for notes or a code cell for an expression. Try `price = 12` in one
cell and `price * 3` in another. **Run all** or Ctrl/⌘ + Enter evaluates
the page. **Dependencies** allows a reference before the definition.
**Cell order** runs from top to bottom. Move a cell with its arrow buttons.

The editor keeps pending text on the device. `evaluateDraft()` enforces a
256 KiB (`256 * 1024` bytes) limit on the serialized `NB1` snapshot
(`{ v: "NB1", ...draft, steps: steps + 1, ... }`) and replaces the live Roc
model only after a separate instance has restored that snapshot and returned
the exact `v`, `steps`, `mode` and cell inputs. A resize must leave the selection and draft alone.
An error in one expression appears beside its cell. Python, HTML rendering
and external kernels are unavailable. No cell content is sent to discussion.

## Keeping and transferring work

Enter a name (1 to 80 characters) and choose **Save notebook** or press
Ctrl/⌘ + S to keep the current source even before running it. The library
stores up to 48 named notebooks in IndexedDB (`"id-notebooks/v1" + scope`,
object store `"notebooks"`) in this browser profile. After that first save
the editor automatically saves after a short pause. Wait for **Saved on
this device** before closing. **Save version** keeps a manual checkpoint.
Continuous typing shares one automatic checkpoint per 30 seconds. Each
notebook retains its eight most recent versions.

Open **Notebooks** to search by name. Choose a title to open its latest
source or **Versions** to open an older copy. An older copy stays separate
until you save it as its own notebook. If a tab changed or removed the
notebook while you were editing, choose **Save a copy** to keep both.
Removing a notebook erases its versions from this device.

Anyone using this browser profile can reopen these files. Clearing site or
app data removes them. For another device use **Export source** to save an
`.ipynb` file without running pending cells, transfer it and choose
**Open .ipynb** on the other device. In the bundled Android player these
actions use the system picker when available. If storage is full or disabled
you can still export a file. Each notebook file and its normalized source must fit within 256 KiB (`256 * 1024` bytes).

**Save here** uses the existing browser slot for this app version. The slot
is shared with other people using the same browser profile. Keep a separate
copy with **Download .ipynb**. Export writes `nbformat: 4`,
`nbformat_minor: 5` with `metadata.mode` (`"roclet"` for Dependencies or
`"ipynb"` for Cell order), cell source, IDs, explicit dependencies and
current plain outputs. Import requires `nbformat === 4`, accepts only code
and Markdown cells, enforces at most 128 cells per notebook and 128 unique
`deps` per cell, and takes only source, IDs and dependency metadata. Review
the draft before running it. Outputs, attachments, rich display data and unrelated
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

## Implementation surface (`player/notebook.mjs` & `player/notebook-library.mjs`)

- `player/notebook.mjs` exports six functions: `filename(title)`, `readNotebook(text, max = limit)`, `sourceNotebook(draft)`, `writeNotebook(records, sourceOnly = false)`, `evaluateDraft(draft, steps, instantiate)`, and `notebookEditor(surface, { current, instantiate, replace, showDraft, changed, onOpen, scope })`.
- `player/notebook-library.mjs` exports two functions: `nextDocument(doc, { id, title, source }, automatic, now)` and `mountLibrary({ capture, read, open, canReplace, busy, unsaved, saved, scope = "" })`.
