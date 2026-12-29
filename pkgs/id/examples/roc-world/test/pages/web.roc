app [program] { pf: platform "../../../roc-web-wasm/platform.roc", reader: "core/main.roc" }

import reader.Reader

Model : Reader.State

program = Reader.program
