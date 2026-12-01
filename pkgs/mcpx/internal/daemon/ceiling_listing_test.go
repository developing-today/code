package daemon

import (
	"context"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// The listing half of ceiling enforcement (#13659): a keyed caller
// discovers only what its ceiling permits it to call — a denied tool
// is absent from the tool listing, and a namespace with no permitted
// tool is absent from the namespace listing. Anonymous callers keep
// the unfiltered listings.
func TestCeilingFilteredListings(t *testing.T) {
	docs := newCeilingCallUpstream(t)
	other := newCeilingCallUpstream(t)
	dir := t.TempDir()
	r, err := NewRegistry(&config.Config{MCPServers: map[string]*config.Server{
		"docs":  {Name: "docs", URL: docs.URL},
		"other": {Name: "other", URL: other.URL},
	}}, Paths{State: dir, Cache: dir}, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer r.Close()

	schema, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	r.set = settings.NewSet(schema)
	if err := r.set.SetRuntime("auth.capabilityCeilings", `[{"name":"restricted","tools":["docs:allowed"]},{"name":"full","tools":["*"]}]`); err != nil {
		t.Fatal(err)
	}

	// Warm both pools' schema caches the way a first call would.
	for _, server := range []string{"docs", "other"} {
		if _, err := r.Call(context.Background(), server, "allowed", config.CallContext{}, map[string]any{}); err != nil {
			t.Fatalf("warm %s: %v", server, err)
		}
	}

	for _, name := range []string{"docs", "other"} {
		p, ok := r.Pool(name)
		if !ok {
			t.Logf("DEBUG pool %s missing", name)
			continue
		}
		ctools, _, at := p.CachedSchemas()
		t.Logf("DEBUG pool %s cached=%d at=%v status=%+v", name, len(ctools), at, p.Status())
	}
	t.Logf("DEBUG anon Tools = %+v", r.Tools(nil))
	if kt, kerr := r.ToolsFor(WithKeyIdentity(context.Background(), KeyIdentity{KeyID: "key-1", Ceiling: "restricted"}), nil); true {
		t.Logf("DEBUG keyed ToolsFor immediate = %+v err=%v", kt, kerr)
	}

	keyed := WithKeyIdentity(context.Background(), KeyIdentity{KeyID: "key-1", Ceiling: "restricted"})

	// A pool's schema cache can be mid-refresh when a listing reads
	// it (the same transient an anonymous listing can show), so poll
	// until the keyed listing converges on the full warmed catalogue.
	var tools []ToolInfo
	deadline := time.Now().Add(10 * time.Second)
	for {
		var err error
		tools, err = r.ToolsFor(keyed, nil)
		if err != nil {
			t.Fatalf("keyed ToolsFor: %v", err)
		}
		if len(tools) == 1 && tools[0].Namespace == "docs" && tools[0].Tool == "allowed" {
			break
		}
		if time.Now().After(deadline) {
			t.Fatalf("keyed ToolsFor = %+v, want only docs:allowed", tools)
		}
		time.Sleep(50 * time.Millisecond)
	}

	var infos []NamespaceInfo
	deadline = time.Now().Add(10 * time.Second)
	for {
		var err error
		infos, err = r.NamespacesFor(keyed, config.Profile{All: true})
		if err != nil {
			t.Fatalf("keyed NamespacesFor: %v", err)
		}
		if len(infos) == 1 && infos[0].Namespace == "docs" && infos[0].Tools == 1 {
			break
		}
		if time.Now().After(deadline) {
			t.Fatalf("keyed NamespacesFor = %+v, want only docs with 1 tool", infos)
		}
		time.Sleep(50 * time.Millisecond)
	}

	anonTools, err := r.ToolsFor(context.Background(), nil)
	if err != nil {
		t.Fatalf("anonymous ToolsFor: %v", err)
	}
	if len(anonTools) != 4 {
		t.Fatalf("anonymous ToolsFor = %d tools, want 4 (unfiltered)", len(anonTools))
	}
	anonInfos, err := r.NamespacesFor(context.Background(), config.Profile{All: true})
	if err != nil {
		t.Fatalf("anonymous NamespacesFor: %v", err)
	}
	if len(anonInfos) != 2 {
		t.Fatalf("anonymous NamespacesFor = %d namespaces, want 2 (unfiltered)", len(anonInfos))
	}

	// The legacy owner's full ceiling lists everything.
	full := WithKeyIdentity(context.Background(), KeyIdentity{KeyID: "legacy", Ceiling: CeilingFull})
	fullTools, err := r.ToolsFor(full, nil)
	if err != nil {
		t.Fatalf("full-ceiling ToolsFor: %v", err)
	}
	if len(fullTools) != 4 {
		t.Fatalf("full-ceiling ToolsFor = %d tools, want 4", len(fullTools))
	}

	// An unresolvable ceiling fails closed on listings, as on calls.
	unknown := WithKeyIdentity(context.Background(), KeyIdentity{KeyID: "key-2", Ceiling: "missing"})
	if _, err := r.ToolsFor(unknown, nil); err == nil {
		t.Fatal("unknown-ceiling ToolsFor unexpectedly succeeded")
	}
	if _, err := r.NamespacesFor(unknown, config.Profile{All: true}); err == nil {
		t.Fatal("unknown-ceiling NamespacesFor unexpectedly succeeded")
	}
}
