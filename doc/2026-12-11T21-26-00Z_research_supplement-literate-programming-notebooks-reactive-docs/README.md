# Research Supplement: Literate Programming, Reactive Notebooks, and Plain-Text Executable Docs (Track A: A46-A48)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track A (A46 Knuth's literate programming lineage vs. modern executable notebooks Jupyter/Observable/Marimo/Quarto, A47 hidden-state execution-order bugs in imperative notebooks vs. DAG-reactive recalculation, A48 plain-text VCS-friendly executable documents and sandboxed evaluation for ID docs)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID aims to unite prose documentation, structured data, and live interactive tools inside a single durable workspace. Classic computational notebooks brought prose and code together, yet notoriously break version control and reproducibility:

1. Why do traditional imperative notebooks (like raw `.ipynb` JSON files) suffer from hidden-state bugs and unreadable git diffs?
2. How do DAG-reactive notebooks (Observable and Marimo) eliminate out-of-order execution state while enabling live interactive UI controls?
3. What plain-text document conventions (such as Quarto Markdown and Marimo `.py`) let executable documents remain clean, diffable, and safe to render in ID?

## 2. Primary Source Findings

### 2.1 Imperative Notebooks vs. DAG-Reactive Recalculation (A46-A47)

Traditional Jupyter notebooks store prose, code, and cached binary/HTML outputs in a single JSON `.ipynb` file backed by a stateful kernel (see [Jupyter Documentation](https://jupyter.org/documentation)). Because users can execute cells out of order or delete a cell whose side effects remain in kernel memory, the visible document frequently disagrees with the live runtime state -- causing widespread "works on my kernel, fails on Restart & Run All" failures.

Reactive notebook systems replace imperative cell execution with static dependency-graph (DAG) analysis:

- **Observable**: Parses JavaScript cell references into a topological DAG; cells can be written in narrative reading order (like Knuth's literate programming) regardless of evaluation order, and updating any input slider or upstream cell automatically recomputes only its downstream dependents (see [Observable JavaScript Documentation](https://observablehq.com/documentation/cells/observable-javascript)).
- **Marimo**: Brings the same static-AST DAG reactivity to Python while disallowing multiple cells from mutating the same global variable, guaranteeing that the code on screen, the UI widgets, and the computed outputs are always strictly consistent (see [Marimo Documentation](https://docs.marimo.io/) and [Marimo Repository](https://github.com/marimo-team/marimo)).

### 2.2 Plain-Text, VCS-Friendly Executable Formats (A48)

Mixing base64 PNG plots, execution counts, and prose inside JSON makes `.ipynb` diffs noisy and merge conflicts painful. Two clean plain-text alternatives have emerged:

- **Pure-source reactive files (Marimo)**: Stores the notebook as a valid, runnable `.py` script that diffs cleanly in git, passes linters/typecheckers, and executes directly as a CLI script or web app.
- **Literate Markdown (Quarto `.qmd`)**: Stores prose as standard Markdown with fenced executable code blocks (`{python}`, `{ojs}`, `{r}`), keeping rendered outputs out of version control unless explicitly frozen (see [Quarto Get Started](https://quarto.org/docs/get-started/)).

## 3. Design Implications for ID

| Document Property     | Recommended Default for ID                                                                        | Trade-Off / Guardrail                                                                       |
| :-------------------- | :------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------ |
| Source representation | Plain-text Markdown / structured blocks with zero embedded base64 output blobs in source          | Keeps diffs clean and CRDT merges conflict-free                                             |
| Execution model       | Prefer pure DAG-reactive expressions (no hidden mutable cell state)                               | Prevents stale outputs and makes narrative reading order independent of eval order          |
| Output caching        | Store computed outputs in a separate content-addressed cache keyed by `(code_hash, input_hashes)` | Allows instant read-only viewing without executing untrusted code on open                   |
| Security boundary     | Execute embedded doc code strictly inside capability-restricted WASM / sandboxed iframes          | Opening an untrusted ID document must never grant ambient host filesystem or network access |

## 4. Open Questions and Follow-Up Hooks

- Should ID's document model support lightweight declarative reactive blocks (e.g., pure query/table/chart blocks evaluated over local ID tags and docs) before introducing general-purpose scripting?
- How should ID display stale vs. fresh cached block outputs when a user opens a shared document in read-only safe mode?

## 5. Primary Sources

1. [Observable JavaScript Documentation](https://observablehq.com/documentation/cells/observable-javascript)
2. [Marimo Documentation](https://docs.marimo.io/)
3. [Marimo Repository](https://github.com/marimo-team/marimo)
4. [Jupyter Documentation](https://jupyter.org/documentation)
5. [Quarto Get Started Guide](https://quarto.org/docs/get-started/)
   | Document Property | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | Source representation | Plain-text Markdown / structured blocks with zero embedded base64 output blobs in source | Keeps diffs clean and CRDT merges conflict-free |
   | Execution model | Prefer pure DAG-reactive expressions (no hidden mutable cell state) | Prevents stale outputs and makes narrative reading order independent of eval order |
   | Output caching | Store computed outputs in a separate content-addressed cache keyed by `(code_hash, input_hashes)` | Allows instant read-only viewing without executing untrusted code on open |
   | Security boundary | Execute embedded doc code strictly inside capability-restricted WASM / sandboxed iframes | Opening an untrusted ID document must never grant ambient host filesystem or network access |
