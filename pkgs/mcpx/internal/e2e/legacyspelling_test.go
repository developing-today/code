package e2e_test

import (
	"strings"
	"testing"
)

const legacyCheckNotice = "is the old name of script.check"

// TestScriptCheckOldSpellingsPrintOneNotice: a run given script.check under
// its old names (#19259) still works and says so once. Oracle: the
// variable and the short flag together print exactly one notice, naming
// both old spellings and the current one; the current spellings print
// none.
func TestScriptCheckOldSpellingsPrintOneNotice(t *testing.T) {
	e := newEnv(t, oneServer)
	e.setenv("MCPX_SCRIPT_TYPECHECK=off")
	out, err := e.try("exec", "--typecheck=off", `emit({legacy: "ran"});`)
	if err != nil || !strings.Contains(out, "ran") {
		t.Fatalf("the old spellings must still work: %v\n%s", err, out)
	}
	if n := strings.Count(out, legacyCheckNotice); n != 1 {
		t.Fatalf("want one notice for one setting, got %d:\n%s", n, out)
	}
	for _, want := range []string{"MCPX_SCRIPT_TYPECHECK", "--typecheck", "MCPX_SCRIPT_CHECK", "--script-check"} {
		if !strings.Contains(out, want) {
			t.Errorf("the notice should name %s:\n%s", want, out)
		}
	}

	current := newEnv(t, oneServer)
	current.setenv("MCPX_SCRIPT_CHECK=off")
	out, err = current.try("exec", "--script-check=off", `emit({current: "ran"});`)
	if err != nil || !strings.Contains(out, "ran") {
		t.Fatalf("the current spellings must work: %v\n%s", err, out)
	}
	if strings.Contains(out, legacyCheckNotice) {
		t.Errorf("the current spellings must not print the notice:\n%s", out)
	}
}
