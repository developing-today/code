package settings_test

import (
	"flag"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

func legacySchema(t *testing.T) *settings.Schema {
	t.Helper()
	s, err := settings.New([]settings.Setting{{
		Path: "new.name", PathAliases: []string{"old.name"},
		Kind: settings.KindEnum, Enum: []string{"off", "types"}, Default: "off",
		FlagAliases: []string{"old-name", "nn"}, EnvAliases: []string{"MCPX_OLD_NAME", "MCPX_NN"},
		LegacyFlags: []string{"old-name"}, LegacyEnv: []string{"MCPX_OLD_NAME"},
		Name: "Name", Short: "name",
	}})
	if err != nil {
		t.Fatalf("build legacy schema: %v", err)
	}
	return s
}

func applyFlags(t *testing.T, s *settings.Schema, set *settings.Set, args ...string) {
	t.Helper()
	fs := flag.NewFlagSet("run", flag.ContinueOnError)
	fs.SetOutput(nopWriter{})
	b := s.Bind(fs, "run")
	if err := fs.Parse(args); err != nil {
		t.Fatalf("parse %v: %v", args, err)
	}
	if err := b.ApplyTo(set); err != nil {
		t.Fatalf("apply %v: %v", args, err)
	}
}

// TestLegacySpellingIsRecordedFromEverySource covers the #1911 decision: a
// use of an old spelling still takes effect and is recorded once, the way an
// unknown key is, so `mcpx doctor` can name the current spelling.
func TestLegacySpellingIsRecordedFromEverySource(t *testing.T) {
	s := legacySchema(t)
	cases := map[string]struct {
		apply func(*settings.Set)
		want  settings.LegacySpelling
	}{
		"file path alias": {
			apply: func(set *settings.Set) {
				if err := s.ApplyFile(set, map[string]any{"old": map[string]any{"name": "types"}}, "/x/.mcpx.json", 0); err != nil {
					t.Fatalf("apply file: %v", err)
				}
			},
			want: settings.LegacySpelling{Spelling: "old.name", Setting: "new.name", Source: "/x/.mcpx.json"},
		},
		"legacy variable": {
			apply: func(set *settings.Set) {
				if err := s.ApplyEnv(set, []string{"MCPX_OLD_NAME=types"}); err != nil {
					t.Fatalf("apply env: %v", err)
				}
			},
			want: settings.LegacySpelling{Spelling: "MCPX_OLD_NAME", Setting: "new.name", Source: "environment"},
		},
		"legacy flag": {
			apply: func(set *settings.Set) { applyFlags(t, s, set, "--old-name", "types") },
			want:  settings.LegacySpelling{Spelling: "--old-name", Setting: "new.name", Source: "command line"},
		},
	}
	for name, tc := range cases {
		t.Run(name, func(t *testing.T) {
			set := settings.NewSet(s)
			tc.apply(set)
			if got := set.String("new.name"); got != "types" {
				t.Errorf("value = %q, want types: a legacy spelling must still take effect", got)
			}
			got := set.Legacy()
			if len(got) != 1 || got[0] != tc.want {
				t.Errorf("Legacy() = %#v, want exactly %#v", got, tc.want)
			}
		})
	}
}

func TestCurrentSpellingsAndPlainAliasesRecordNoLegacy(t *testing.T) {
	s := legacySchema(t)
	set := settings.NewSet(s)
	if err := s.ApplyFile(set, map[string]any{"new": map[string]any{"name": "types"}}, "/x/.mcpx.json", 0); err != nil {
		t.Fatalf("apply file: %v", err)
	}
	if err := s.ApplyEnv(set, []string{"MCPX_NN=types"}); err != nil {
		t.Fatalf("apply env: %v", err)
	}
	applyFlags(t, s, set, "--nn", "types")
	if got := set.Legacy(); len(got) != 0 {
		t.Errorf("Legacy() = %#v, want none for the current path and non-legacy aliases", got)
	}
}

func TestLegacySpellingIsRecordedOnce(t *testing.T) {
	s := legacySchema(t)
	set := settings.NewSet(s)
	for i := 0; i < 2; i++ {
		if err := s.ApplyEnv(set, []string{"MCPX_OLD_NAME=types"}); err != nil {
			t.Fatalf("apply env: %v", err)
		}
	}
	if got := set.Legacy(); len(got) != 1 {
		t.Errorf("Legacy() = %#v, want one record for a repeated spelling", got)
	}
}

func TestLegacySpellingMustBeADeclaredAlias(t *testing.T) {
	for name, set := range map[string]settings.Setting{
		"flag": {Path: "a.b", Kind: settings.KindString, Name: "A", Short: "a", LegacyFlags: []string{"old-ab"}},
		"env":  {Path: "a.b", Kind: settings.KindString, Name: "A", Short: "a", LegacyEnv: []string{"MCPX_OLD_AB"}},
	} {
		t.Run(name, func(t *testing.T) {
			if _, err := settings.New([]settings.Setting{set}); err == nil || !strings.Contains(err.Error(), "legacy") {
				t.Errorf("undeclared legacy spelling accepted: %v", err)
			}
		})
	}
}

// TestScriptTypecheckSpellingsAreLegacy pins the registry: the old
// script.typecheck spellings named in #1911 are the ones marked legacy.
func TestScriptTypecheckSpellingsAreLegacy(t *testing.T) {
	s, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatalf("registry: %v", err)
	}
	set := settings.NewSet(s)
	if err := s.ApplyFile(set, map[string]any{"script": map[string]any{"typecheck": "types"}}, "/x/.mcpx.json", 0); err != nil {
		t.Fatalf("apply file: %v", err)
	}
	if err := s.ApplyEnv(set, []string{"MCPX_SCRIPT_TYPECHECK=types"}); err != nil {
		t.Fatalf("apply env: %v", err)
	}
	var spellings []string
	for _, l := range set.Legacy() {
		if l.Setting != "script.check" {
			t.Errorf("legacy %q resolved to %q, want script.check", l.Spelling, l.Setting)
		}
		spellings = append(spellings, l.Spelling)
	}
	if got := strings.Join(spellings, ","); got != "script.typecheck,MCPX_SCRIPT_TYPECHECK" {
		t.Errorf("legacy spellings = %q, want script.typecheck,MCPX_SCRIPT_TYPECHECK", got)
	}
}
