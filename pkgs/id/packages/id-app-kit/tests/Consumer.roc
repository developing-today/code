import kit.Commands
import kit.Panel

Consumer := {}.{}

## Oracle: raw byte length and exact sanitized whole-line commands.
expect Commands.parse(" reset ", 7) == Reset
expect Commands.parse(" reset ", 6) == TooLong
expect Commands.parse("é", 1) == TooLong
expect Commands.parse("é", 2) == Submit(["é"])
expect Commands.parse("example", 7) == Example
expect Commands.parse("reset  now", 20) == Submit(["reset", "now"])
expect Commands.parse(" \tgo\t one  two ", 20) == Submit(["go", "one", "two"])
expect Commands.parse("", 0) == Submit([])
expect Commands.arg(["a", "b"], 2) == ""

result : Panel.Data
result = { app_id: "sample", title: "Count", message: "Saved", ok: Bool.True, lines: ["One", "Two"] }

## Oracles: line order, record contract, activity-specific action labels.
expect Panel.text(result) == "Count\nOne\nTwo\nSaved"
expect Panel.records(result) == "{\"app_id\":\"sample\",\"message\":\"Saved\",\"ok\":true,\"lines\":[\"One\",\"Two\"]}"
expect Str.contains(Panel.standard(result, "Try two"), "Try two")
expect Str.contains(Panel.render(result, [{ id: "add", action: "add 1", label: "Increment" }]), "Increment")
