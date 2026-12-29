# ABI.md drift-audit note (2026-12-27, Refs #20792, Refs #20785):
# Pure Roc `expect` test module for `brass.Floodgate` and
# `brass.FloodgateCheckpoint` (`snapshot`, `restore`) with zero FFI exports
# or Roc host ABI shims. Verified zero drift against `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

import brass.Floodgate
import brass.FloodgateCheckpoint

FloodgateCheckpointConsumer := {}.{}

expect match FloodgateCheckpoint.snapshot(Floodgate.start) {
    Ok("BL3:Q00000") => Bool.True
    _ => Bool.False
}

expect match FloodgateCheckpoint.restore("BL3:P01000") {
    Ok(state) => {
        next = Floodgate.command(state, "drain")
        match FloodgateCheckpoint.snapshot(next.state) {
            Ok("BL3:P01100") => Bool.True
            _ => Bool.False
        }
    }
    _ => Bool.False
}

expect match FloodgateCheckpoint.restore("BL3:G01111") {
    Ok(state) => state.won and Floodgate.command(state, "look").text == "The keeper is safely on this side of the gate."
    _ => Bool.False
}

expect List.all(["BL1:E0000", "BL2:P000", "BL3:Z01111", "BL3:G01211", "BL3:G01111 "],
    |token| match FloodgateCheckpoint.restore(token) {
        Err(FloodgateCheckpoint.Failure.BadFormat) => Bool.True
        _ => Bool.False
    })

expect List.all(["BL3:G11000", "BL3:G00100", "BL3:G01010", "BL3:G01101", "BL3:Q01111"],
    |token| match FloodgateCheckpoint.restore(token) {
        Err(FloodgateCheckpoint.Failure.UnreachableState) => Bool.True
        _ => Bool.False
    })

expect {
    states = List.fold(["e", "take wheel", "w", "n", "fit wheel", "drain", "s", "w", "raise gate", "escort keeper"],
        [Floodgate.start], |history, command|
            match List.get(history, List.len(history) - 1) {
                Ok(state) => List.append(history, Floodgate.command(state, command).state)
                _ => history
            })
    List.len(states) == 11 and List.all(states, |state| match FloodgateCheckpoint.snapshot(state) {
        Err(_) => Bool.False
        Ok(token) => match FloodgateCheckpoint.restore(token) {
            Err(_) => Bool.False
            Ok(restored) => match FloodgateCheckpoint.snapshot(restored) {
                Ok(again) => token == again
                _ => Bool.False
            }
        }
    })
}
