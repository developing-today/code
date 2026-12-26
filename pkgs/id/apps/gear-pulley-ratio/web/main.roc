app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

snapshot_message_byte : U8 -> U8
snapshot_message_byte = |byte| if byte >= 32 and byte <= 126 { byte } else { 63 }

snapshot_message : Str -> Str
snapshot_message = |message| Str.from_utf8_lossy(List.map(Str.to_utf8(message), snapshot_message_byte))

program = {
    ..App.program,
    snapshot: |model| (App.program.snapshot)({ ..model, message: snapshot_message(model.message) }),
    restore: |text| {
        restored = (App.program.restore)(text)
        { ..restored, message: snapshot_message(restored.message) }
    },
}
