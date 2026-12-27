package cli

import (
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/logstore"
	"github.com/developing-today/code/pkgs/mcpx/internal/registry"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// The slow-remote doctor check (#1936): the four cases the issue names.

func remote(name string) *config.Resolved {
	return &config.Resolved{Server: &config.Server{Name: name, URL: "https://" + name + ".example/mcp"}}
}

func remoteURL(name, url string) *config.Resolved {
	return &config.Resolved{Server: &config.Server{Name: name, URL: url}}
}

func TestSlowRemoteWithLocalPackageRecommendsLocalHosting(t *testing.T) {
	servers := []*config.Resolved{remote("dropbox")}
	stats := map[string]remoteStat{
		"dropbox": {Calls: 200, Errors: 4, ErrRate: 0.02, P95Ms: 1400},
	}
	pkgs := map[string]localOffer{"dropbox": {RegistryName: "dropbox", Label: "npm package @example/dropbox-mcp"}}

	got := slowRemoteChecks(servers, stats, pkgs)
	if len(got) != 1 {
		t.Fatalf("expected one warning, got %+v", got)
	}
	c := got[0]
	if c.Status != "warn" {
		t.Errorf("status = %q, want warn", c.Status)
	}
	for _, want := range []string{"dropbox", "200 calls", "1400ms"} {
		if !strings.Contains(c.Detail, want) {
			t.Errorf("detail should name %q: %s", want, c.Detail)
		}
	}
	if !strings.Contains(c.Fix, "registry add dropbox --local --write") || !strings.Contains(c.Fix, "@example/dropbox-mcp") {
		t.Errorf("fix should recommend the local package with an explicitly local install: %s", c.Fix)
	}
}

func TestSlowRemoteWithoutLocalPackageReportsOnly(t *testing.T) {
	servers := []*config.Resolved{remote("outlook")}
	stats := map[string]remoteStat{
		"outlook": {Calls: 90, Errors: 9, ErrRate: 0.10, P95Ms: 120},
	}

	got := slowRemoteChecks(servers, stats, map[string]localOffer{})
	if len(got) != 1 {
		t.Fatalf("a high error rate at volume must be reported, got %+v", got)
	}
	if strings.Contains(got[0].Fix, "registry add") {
		t.Errorf("no local package is offered, so none may be recommended: %s", got[0].Fix)
	}
	if !strings.Contains(got[0].Detail, "10.0%") {
		t.Errorf("detail should carry the measured error rate: %s", got[0].Detail)
	}
}

func TestLocalCommandServerIsNeverFlagged(t *testing.T) {
	servers := []*config.Resolved{{Server: &config.Server{Name: "files", Command: "mcp-files"}}}
	stats := map[string]remoteStat{
		"files": {Calls: 5000, Errors: 500, ErrRate: 0.10, P95Ms: 9000},
	}
	if got := slowRemoteChecks(servers, stats, map[string]localOffer{"files": {RegistryName: "files", Label: "npm package x"}}); len(got) != 0 {
		t.Fatalf("a local server has no round trip to remove and must never be flagged: %+v", got)
	}
}

func TestLowVolumeRemoteIsSilent(t *testing.T) {
	servers := []*config.Resolved{remote("drive")}
	stats := map[string]remoteStat{
		"drive": {Calls: slowRemoteFloorCalls - 1, Errors: 10, ErrRate: 0.25, P95Ms: 8000},
	}
	if got := slowRemoteChecks(servers, stats, nil); len(got) != 0 {
		t.Fatalf("below the volume floor the figures prove nothing and must be silent: %+v", got)
	}
}

func TestAggregateRemoteStatsFoldsTools(t *testing.T) {
	rows := []logstore.CallStat{
		{Server: "s", Tool: "a", Calls: 30, Errors: 3, P95: 100},
		{Server: "s", Tool: "b", Calls: 30, Errors: 0, P95: 900},
		{Server: "t", Tool: "a", Calls: 5, Errors: 0, P95: 10},
	}
	got := aggregateRemoteStats(rows)
	st := got["s"]
	if st.Calls != 60 || st.Errors != 3 || st.P95Ms != 900 {
		t.Errorf("folded wrong: %+v", st)
	}
	if st.ErrRate != 0.05 {
		t.Errorf("error rate = %v, want 0.05", st.ErrRate)
	}
}

// #23256 case 1: a namespaced registry name is the local server.
func TestRegistryNameMatchesNamespaced(t *testing.T) {
	for _, c := range []struct {
		registryName, localName string
		want                    bool
	}{
		{"io.github.example/dropbox", "dropbox", true},
		{"dropbox", "dropbox", true},
		{"Dropbox", "dropbox", true},
		{"io.github.example/dropbox", "Dropbox", true},
		{"io.github.example/other", "dropbox", false},
		{"com.pulsemcp/playwright-stealth", "playwright_stealth", true},
	} {
		if got := registryNameMatches(c.registryName, c.localName); got != c.want {
			t.Errorf("registryNameMatches(%q, %q) = %v, want %v", c.registryName, c.localName, got, c.want)
		}
	}
}

// #23256 cases 1+2: a namespaced entry with a runnable package is the
// local candidate, named by its exact registry identity; a remote-only
// entry, and a package mcpx cannot run, are not.
func TestLocalOfferForNamespacedRegistryEntry(t *testing.T) {
	servers := []registry.Server{{
		Name:     "io.github.example/dropbox",
		Packages: []registry.Package{{RegistryType: "npm", Identifier: "@example/dropbox-mcp"}},
	}}
	got := localOfferFor("dropbox", servers)
	if got.RegistryName != "io.github.example/dropbox" {
		t.Errorf("registry name = %q, want the exact namespaced identity", got.RegistryName)
	}
	if !strings.Contains(got.Label, "@example/dropbox-mcp") {
		t.Errorf("label should name the package: %q", got.Label)
	}
}

func TestLocalOfferForRemoteOnlyEntryIsEmpty(t *testing.T) {
	servers := []registry.Server{{
		Name:    "io.github.example/dropbox",
		Remotes: []registry.Remote{{Type: "streamable-http", URL: "https://dropbox.example/mcp"}},
	}}
	if got := localOfferFor("dropbox", servers); got != (localOffer{}) {
		t.Errorf("a remote-only entry is not a local candidate: %+v", got)
	}
	// A package no runner knows how to run is not one either.
	servers = []registry.Server{{
		Name:     "io.github.example/dropbox",
		Packages: []registry.Package{{RegistryType: "brew", Identifier: "thing"}},
	}}
	if got := localOfferFor("dropbox", servers); got != (localOffer{}) {
		t.Errorf("an unrunnable package is not a local candidate: %+v", got)
	}
}

// #23256 cases 1+2 at the check level: the recommendation names the exact
// namespaced identity and selects the local scope explicitly.
func TestSlowRemoteNamespacedRegistryRecommendsLocalWithLocalFlag(t *testing.T) {
	servers := []*config.Resolved{remote("dropbox")}
	stats := map[string]remoteStat{
		"dropbox": {Calls: 200, Errors: 4, ErrRate: 0.02, P95Ms: 1400},
	}
	pkgs := map[string]localOffer{"dropbox": {
		RegistryName: "io.github.example/dropbox",
		Label:        "npm package @example/dropbox-mcp via npx",
	}}
	got := slowRemoteChecks(servers, stats, pkgs)
	if len(got) != 1 {
		t.Fatalf("expected one warning, got %+v", got)
	}
	if !strings.Contains(got[0].Fix, "registry add io.github.example/dropbox --local --write") {
		t.Errorf("fix should name the exact registry identity with --local: %s", got[0].Fix)
	}
	if !strings.Contains(got[0].Fix, "@example/dropbox-mcp") {
		t.Errorf("fix should name the local package: %s", got[0].Fix)
	}
}

// #23256 case 3: two configured remotes sharing a name with different
// URLs share one name-keyed stats row, so neither may be flagged on it.
func TestSlowRemoteSameNameDistinctURLsIsSilent(t *testing.T) {
	servers := []*config.Resolved{
		remoteURL("dropbox", "https://a.example/mcp"),
		remoteURL("dropbox", "https://b.example/mcp"),
	}
	stats := map[string]remoteStat{
		"dropbox": {Calls: 200, Errors: 4, ErrRate: 0.02, P95Ms: 1400},
	}
	if got := slowRemoteChecks(servers, stats, nil); len(got) != 0 {
		t.Fatalf("merged stats cannot be attributed to either same-name instance: %+v", got)
	}
}

// The same name at the same URL is one instance, so its own figures
// still flag it.
func TestSlowRemoteSameNameSameURLStillFlagged(t *testing.T) {
	servers := []*config.Resolved{
		remoteURL("dropbox", "https://a.example/mcp"),
		remoteURL("dropbox", "https://a.example/mcp"),
	}
	stats := map[string]remoteStat{
		"dropbox": {Calls: 200, Errors: 4, ErrRate: 0.02, P95Ms: 1400},
	}
	if got := slowRemoteChecks(servers, stats, nil); len(got) != 2 {
		t.Fatalf("one instance at one URL owns its figures: got %+v", got)
	}
}

// #23256 case 4: the doctor's recommendation path must fold the settings
// layer's pool knobs into the file pool before resolving, the way
// CmdDoctor does. A file-level pool.scope in a non-canonical case
// ("Session") fails Resolve on its own; the settings layer's normalized
// value ("session", from MCPX_POOL_SCOPE=Session) repairs it.
func TestResolveDoctorServersAppliesPoolSettings(t *testing.T) {
	sch, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	set := settings.NewSet(sch)
	if err := sch.ApplyEnv(set, []string{"MCPX_POOL_SCOPE=Session"}); err != nil {
		t.Fatal(err)
	}
	if got := set.String("pool.scope"); got != "session" {
		t.Fatalf("the settings layer should canonicalize the enum case: pool.scope = %q", got)
	}
	cfg := &config.Config{
		MCPServers: map[string]*config.Server{
			"demo": {Name: "demo", URL: "https://demo.example/mcp"},
		},
		Pool: config.Extras{Scope: "Session"},
	}
	if _, err := cfg.Resolve("demo"); err == nil {
		t.Fatal("a mixed-case file pool.scope should fail Resolve without the fold")
	}
	servers, err := resolveDoctorServers(cfg, set)
	if err != nil {
		t.Fatalf("resolveDoctorServers should apply the normalized pool setting: %v", err)
	}
	if len(servers) != 1 || servers[0].Scope != config.ScopeSession {
		t.Fatalf("expected one server resolved with session scope, got %+v", servers)
	}
}
