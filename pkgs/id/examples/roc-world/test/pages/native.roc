app [program] { pf: platform "../../platform.roc", reader: "core/main.roc" }

import reader.Reader

Model : Reader.State

program = Reader.program
