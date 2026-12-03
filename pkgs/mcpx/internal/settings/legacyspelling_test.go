package settings_test

import (
	"flag"
	"reflect"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// legacySchema is pathAliasSchema with its aliases declared as the
// setting's old name (#19259).
func legacySchema(t *testing.T, legacy bool) *settings.Schema {
	t.Helper()
	s, err := settings.New([]settings.Setting{{
		Path: "new.name", PathAliases: []string{"old.name"}, AliasesAreLegacy: legacy,
		Kind: settings.KindEnum, Enum: []string{"off", "types"},
		EnumAliases: map[string][]string{"types": {"on"}}, Default: "off",
		FlagAliases: []string{"old-name"}, EnvAliases: []string{"MCPX_OLD_NAME"},
		Name: "Name", Short: "name",
	}})
	if err != nil {
		t.Fatalf("build legacy schema: %v", err)
	}
	return s
}

func applyFlags(s *settings.Schema, set *settings.Set, args ...string) error {
	fs := flag.NewFlagSet("run", flag.ContinueOnError)
	fs.SetOutput(nopWriter{})
	b := s.Bind(fs, "run")
	if err := fs.Parse(args); err != nil {
		return err
	}
	return b.ApplyTo(set)
}

// Oracle: each old spelling, from each layer it can arrive by, is the
// one spelling recorded against the current path.
func TestLegacySpellingIsRecordedFromEverySource(t *testing.T) {
	s := legacySchema(t, true)
	sources := map[string]struct {
		apply func(*settings.Set) error
		want  string
	}{
		"file": {func(set *settings.Set) error {
			return s.ApplyFile(set, map[string]any{"old": map[string]any{"name": "on"}}, "/x/.mcpx.json", 0)
		}, "old.name"},
		"env": {func(set *settings.Set) error {
			return s.ApplyEnv(set, []string{"MCPX_OLD_NAME=on"})
		}, "MCPX_OLD_NAME"},
		"flag": {func(set *settings.Set) error {
			return applyFlags(s, set, "--old-name", "on")
		}, "--old-name"},
		"preset": {func(set *settings.Set) error {
			return set.Apply("new.name", "on", settings.Origin{
				Layer: settings.LayerPreset, Detail: "fast (--old-name)"})
		}, "--old-name"},
		"runtime": {func(set *settings.Set) error { return set.SetRuntime("old.name", "on") }, "old.name"},
	}
	for name, src := range sources {
		t.Run(name, func(t *testing.T) {
			set := settings.NewSet(s)
			if err := src.apply(set); err != nil {
				t.Fatalf("apply: %v", err)
			}
			got := set.LegacySpellings()
			want := []settings.LegacySpelling{{Path: "new.name", Spellings: []string{src.want},
				Flag: "new-name", Env: "MCPX_NEW_NAME"}}
			if !reflect.DeepEqual(got, want) {
				t.Errorf("legacy spellings = %#v, want %#v", got, want)
			}
		})
	}
}

// Oracle: the current spellings record nothing, and neither does an
// alias whose setting does not declare its aliases legacy.
func TestCurrentSpellingsAndOrdinaryAliasesAreNotLegacy(t *testing.T) {
	current := legacySchema(t, true)
	set := settings.NewSet(current)
	if err := current.ApplyFile(set, map[string]any{"new": map[string]any{"name": "on"}}, "/x/.mcpx.json", 0); err != nil {
		t.Fatal(err)
	}
	if err := current.ApplyEnv(set, []string{"MCPX_NEW_NAME=on"}); err != nil {
		t.Fatal(err)
	}
	if err := applyFlags(current, set, "--new-name", "on"); err != nil {
		t.Fatal(err)
	}
	if got := set.LegacySpellings(); len(got) != 0 {
		t.Errorf("current spellings recorded as legacy: %#v", got)
	}

	ordinary := legacySchema(t, false)
	set = settings.NewSet(ordinary)
	if err := ordinary.ApplyEnv(set, []string{"MCPX_OLD_NAME=on"}); err != nil {
		t.Fatal(err)
	}
	if err := applyFlags(ordinary, set, "--old-name", "on"); err != nil {
		t.Fatal(err)
	}
	if got := set.LegacySpellings(); len(got) != 0 {
		t.Errorf("an ordinary alias was recorded as legacy: %#v", got)
	}
}

// Oracle: one resolved setting is one notice, whatever mix of old
// spellings fed it and however often each was used; a view reports
// what its root saw.
func TestLegacySpellingsAreOneNoticePerSetting(t *testing.T) {
	s := legacySchema(t, true)
	set := settings.NewSet(s)
	if err := s.ApplyFile(set, map[string]any{"old": map[string]any{"name": "on"}}, "/x/.mcpx.json", 0); err != nil {
		t.Fatal(err)
	}
	if err := s.ApplyFile(set, map[string]any{"old": map[string]any{"name": "on"}}, "/y/.mcpx.json", 1); err != nil {
		t.Fatal(err)
	}
	if err := s.ApplyEnv(set, []string{"MCPX_OLD_NAME=off"}); err != nil {
		t.Fatal(err)
	}
	if err := applyFlags(s, set, "--old-name", "on"); err != nil {
		t.Fatal(err)
	}
	got := set.LegacySpellings()
	if len(got) != 1 {
		t.Fatalf("want one entry for one setting, got %#v", got)
	}
	if want := []string{"old.name", "MCPX_OLD_NAME", "--old-name"}; !reflect.DeepEqual(got[0].Spellings, want) {
		t.Errorf("spellings = %q, want %q", got[0].Spellings, want)
	}
	notice := got[0].String()
	for _, want := range []string{"old.name", "MCPX_OLD_NAME", "--old-name", "new.name", "MCPX_NEW_NAME", "--new-name"} {
		if !strings.Contains(notice, want) {
			t.Errorf("notice lacks %q: %s", want, notice)
		}
	}
	if n := strings.Count(notice, "MCPX_OLD_NAME"); n != 1 {
		t.Errorf("notice names MCPX_OLD_NAME %d times: %s", n, notice)
	}
	view := set.WithOverrides(map[string]string{"new.name": "off"}, "request")
	if !reflect.DeepEqual(view.LegacySpellings(), got) {
		t.Errorf("a view should report its root's legacy spellings")
	}
}

// Oracle: the registry declares exactly the four old script.check
// spellings #1911 kept (the config key, the variable and two flags), and
// marks them legacy.
func TestScriptCheckDeclaresItsOldSpellingsLegacy(t *testing.T) {
	s, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	decl, ok := s.Lookup("script.check")
	if !ok {
		t.Fatal("script.check is not declared")
	}
	if !decl.AliasesAreLegacy {
		t.Error("script.check's aliases are not marked legacy")
	}
	old := append(append(append([]string{}, decl.PathAliases...), decl.EnvAliases...), decl.FlagAliases...)
	want := []string{"script.typecheck", "MCPX_SCRIPT_TYPECHECK", "script-typecheck", "typecheck"}
	if !reflect.DeepEqual(old, want) {
		t.Errorf("old spellings = %q, want %q", old, want)
	}
	for _, spelling := range []struct {
		apply func(*settings.Set) error
	}{
		{func(set *settings.Set) error {
			return s.ApplyFile(set, map[string]any{"script": map[string]any{"typecheck": "on"}}, "/x/.mcpx.json", 0)
		}},
		{func(set *settings.Set) error { return s.ApplyEnv(set, []string{"MCPX_SCRIPT_TYPECHECK=on"}) }},
	} {
		set := settings.NewSet(s)
		if err := spelling.apply(set); err != nil {
			t.Fatal(err)
		}
		got := set.LegacySpellings()
		if len(got) != 1 || got[0].Path != "script.check" || !strings.Contains(got[0].String(), "--script-check") {
			t.Errorf("legacy spellings = %#v", got)
		}
	}
}
