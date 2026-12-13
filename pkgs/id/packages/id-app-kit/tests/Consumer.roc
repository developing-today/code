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

## Oracle: only complete lines select actions. A pasted line break must
## never turn two inputs into a single amount or a destructive command.
expect Commands.parse("help", 4) == Submit(["help"])
expect Commands.read("help", 4) == Help
expect Commands.read(" ? ", 3) == Help
expect Commands.read("help me", 7) == Submit(["help", "me"])
expect Commands.read("set ?", 5) == Submit(["set", "?"])
expect Commands.read("example\n", 8) == Example
expect Commands.read("reset\r\n", 7) == Reset
expect Commands.read("reset\r\n", 6) == TooLong
expect Commands.read("split 4\n2 3 0", 160) == Multiline
expect Commands.read("re\rset", 160) == Multiline
expect Commands.read("\nreset", 160) == Multiline
expect Commands.read("reset\r\n\n", 160) == Multiline
expect Commands.read("reset\r", 160) == Multiline
expect Commands.read("é\n", 3) == Submit(["é"])
expect Commands.read("é\n", 2) == TooLong
expect Commands.read("", 0) == Submit([])
expect Commands.read("\n", 1) == Submit([])

result : Panel.Data
result = { app_id: "sample", title: "Count", message: "Saved", ok: Bool.True, lines: ["One", "Two"] }

## Oracles: line order, record contract, activity-specific action labels.
expect Panel.text(result) == "Count\nOne\nTwo\nSaved"
expect Panel.records(result) == "{\"app_id\":\"sample\",\"message\":\"Saved\",\"ok\":true,\"lines\":[\"One\",\"Two\"]}"
expect Str.contains(Panel.standard(result, "Try two"), "Try two")
expect Str.contains(Panel.render(result, [{ id: "add", action: "add 1", label: "Increment" }]), "Increment")

initial : Panel.Data
initial = { ..result, lines: [] }
failed : Panel.Data
failed = { ..result, ok: Bool.False, message: "Choose a count." }
empty_failure : Panel.Data
empty_failure = { ..failed, lines: [] }

## Oracle: the error precedes any stale rows. The previous result label
## only appears when there is something to retain. Records remain raw.
expect Panel.text(failed) == "Count\nError: Choose a count.\nPrevious result\nOne\nTwo"
expect Panel.text(empty_failure) == "Count\nError: Choose a count."
expect Panel.records(failed) == "{\"app_id\":\"sample\",\"message\":\"Choose a count.\",\"ok\":false,\"lines\":[\"One\",\"Two\"]}"
expect Str.contains(Panel.standard(failed, "Try two"), "{\"kind\":\"alert\",\"attrs\":{\"kind\":\"error\"},\"text\":\"Choose a count.\"},{\"kind\":\"heading\",\"attrs\":{\"level\":2},\"text\":\"Previous result\"}")
expect !Str.contains(Panel.standard(empty_failure, "Try two"), "Previous result")
expect !Str.contains(Panel.standard(result, "Try two"), "\"kind\":\"heading\"")

## Oracle: the two initial actions are unchanged and help can be recalled
## once results or an error have replaced the instructions.
expect Panel.with_help(initial, "Try two") == Panel.standard(initial, "Try two")
expect Str.contains(Panel.with_help(result, "Try two"), "\"action\":\"help\"")
expect Str.contains(Panel.with_help(empty_failure, "Try two"), "How to use")
expect !Str.contains(Panel.standard(result, "Try two"), "\"action\":\"help\"")

## Oracle: input metadata is additive, retains the byte limit as a number,
## and escapes arbitrary display text independently of the visible rows.
field : Panel.Entry
field = { label: "Draft", verb: "set", submit: "Save", limit: 120, value: "a \"quote\"" }
expect Panel.editable_records(initial, field) == "{\"app_id\":\"sample\",\"message\":\"Saved\",\"ok\":true,\"lines\":[],\"input\":{\"label\":\"Draft\",\"verb\":\"set\",\"submit\":\"Save\",\"limit\":120,\"value\":\"a \\\"quote\\\"\"}}"
expect !Str.contains(Panel.records(initial), "\"input\"")
