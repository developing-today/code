app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

Model : { game : Game.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY chip8 pc=${g.pc.to_str()} cycles=0" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE chip8 pc=${model.game.pc.to_str()} cycles=${model.game.cycles.to_str()}" }
    } else if line == "help" or line == "?" {
        { game: model.game, reply: Game.help_text }
    } else if line == "records" or line == "regs" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else if line == "restore" {
        { game: model.game, reply: "ERR invalid_snapshot" }
    } else if Str.starts_with(line, "restore ") {
        restored = (Game.program.restore)(RocText.text_of(List.drop_first(Str.to_utf8(line), 8)))
        if is_snapshot_refusal(restored.error) {
            { game: model.game, reply: "ERR ${restored.error}" }
        } else if !List.is_empty(model.game.cart_rom) and restored.cart_profile != model.game.cart_profile {
            { game: model.game, reply: "ERR profile_mismatch" }
        } else {
            err_part = if restored.error == "" { "none" } else { restored.error }
            { game: restored, reply: "OK pc=${restored.pc.to_str()} cycles=${restored.cycles.to_str()} halted=${if restored.halted { "true" } else { "false" }} error=${err_part}" }
        }
    } else {
        next = (Game.program.update)(model.game, 1, line)
        err_part = if next.error == "" { "none" } else { next.error }
        { game: next, reply: "OK pc=${next.pc.to_str()} cycles=${next.cycles.to_str()} halted=${if next.halted { "true" } else { "false" }} error=${err_part}" }
    }
}

view : Model -> Str
view = |model| model.reply

is_snapshot_refusal : Str -> Bool
is_snapshot_refusal = |err|
    err == "unsupported_profile"
    or err == "profile_mismatch"
    or err == "invalid_rom_hex"
    or err == "rom_too_large"
    or err == "invalid_snapshot"
    or err == "unsupported_snapshot_version"

