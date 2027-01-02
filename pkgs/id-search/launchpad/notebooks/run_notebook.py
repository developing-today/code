#!/usr/bin/env python3
"""Headless notebook runner (no Jupyter needed): exec code cells in order,
capture stdout as cell outputs, write the executed notebook back.
For real Jupyter: `jupyter nbconvert --to notebook --execute graph_query_to_atlas.ipynb`."""

import contextlib, io, json, traceback
from pathlib import Path

NB = Path(__file__).with_name("graph_query_to_atlas.ipynb")


def main():
    nb = json.loads(NB.read_text())
    ns = {}
    count = 0
    for cell in nb["cells"]:
        if cell["cell_type"] != "code":
            continue
        count += 1
        cell["execution_count"] = count
        buf = io.StringIO()
        try:
            with contextlib.redirect_stdout(buf):
                exec("".join(cell["source"]), ns)
            cell["outputs"] = (
                [{"output_type": "stream", "name": "stdout", "text": buf.getvalue()}]
                if buf.getvalue()
                else []
            )
        except Exception:
            cell["outputs"] = [
                {
                    "output_type": "stream",
                    "name": "stderr",
                    "text": traceback.format_exc(),
                }
            ]
            NB.write_text(json.dumps(nb, indent=1) + "\n")
            raise
        print(buf.getvalue(), end="")
    NB.write_text(json.dumps(nb, indent=1) + "\n")
    print(f"executed {count} cells -> {NB.name}")


if __name__ == "__main__":
    main()
