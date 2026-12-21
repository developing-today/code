package daemon

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
)

func TestExpiredModernCatalogueRefreshesOnListings(t *testing.T) {
	var lists atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			ID     json.RawMessage `json:"id"`
			Method string          `json:"method"`
		}
		_ = json.NewDecoder(r.Body).Decode(&req)
		reply := func(result any) {
			w.Header().Set("Content-Type", "application/json")
			_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": req.ID, "result": result})
		}
		switch req.Method {
		case "server/discover":
			reply(map[string]any{"resultType": "complete", "supportedVersions": []string{"2026-07-28"},
				"_meta":        map[string]any{"io.modelcontextprotocol/serverInfo": map[string]any{"name": "freshness", "version": "1"}},
				"capabilities": map[string]any{"tools": map[string]any{}}})
		case "initialize":
			reply(map[string]any{"protocolVersion": "2025-03-26", "capabilities": map[string]any{"tools": map[string]any{}},
				"serverInfo": map[string]any{"name": "freshness", "version": "1"}})
		case "notifications/initialized":
			w.WriteHeader(http.StatusAccepted)
		case "tools/list":
			lists.Add(1)
			reply(map[string]any{"resultType": "complete", "tools": []any{map[string]any{"name": "fresh"}}, "ttlMs": 0})
		default:
			reply(map[string]any{})
		}
	}))
	defer upstream.Close()

	dir := t.TempDir()
	r, err := NewRegistry(&config.Config{MCPServers: map[string]*config.Server{
		"srv": {Name: "srv", URL: upstream.URL},
	}}, Paths{State: dir, Cache: dir}, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer r.Close()

	p, ok := r.Pool("srv")
	if !ok {
		t.Fatal("missing srv pool")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if _, _, err := p.Schemas(ctx); err != nil {
		t.Fatal(err)
	}
	if got := lists.Load(); got != 1 {
		t.Fatalf("initial tools/list count = %d, want 1", got)
	}

	if _, err := r.ToolsFor(ctx, nil); err != nil {
		t.Fatalf("ToolsFor: %v", err)
	}
	if got := lists.Load(); got != 2 {
		t.Fatalf("ToolsFor tools/list count = %d, want refresh to 2", got)
	}
	if _, err := r.NamespacesFor(ctx, config.Profile{All: true}); err != nil {
		t.Fatalf("NamespacesFor: %v", err)
	}
	if got := lists.Load(); got != 3 {
		t.Fatalf("NamespacesFor tools/list count = %d, want refresh to 3", got)
	}
}
