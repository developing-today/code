package daemon

import (
	"encoding/json"
	"io"
	"log"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/diagnose"
	"github.com/developing-today/code/pkgs/mcpx/internal/elicit"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

type repairCallFixture struct {
	server        *Server
	broker        *elicit.Broker
	upstreamCalls *atomic.Int32
	providerCalls *atomic.Int32
}

func newRepairCallFixture(t *testing.T, autonomy, repaired string) repairCallFixture {
	t.Helper()
	var upstreamCalls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var req map[string]any
		if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
			if err == io.EOF {
				w.WriteHeader(http.StatusAccepted)
				return
			}
			t.Errorf("decode MCP request: %v", err)
			return
		}
		id, _ := req["id"]
		w.Header().Set("Content-Type", "application/json")
		switch req["method"] {
		case "initialize":
			_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{
				"protocolVersion": mcpclient.ProtocolVersion,
				"serverInfo":      map[string]any{"name": "repair-fixture", "version": "1"},
				"capabilities":    map[string]any{"tools": map[string]any{}},
			}})
		case "notifications/initialized":
			w.WriteHeader(http.StatusAccepted)
		case "tools/list":
			_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{"tools": []any{map[string]any{
				"name":        "create_issue",
				"inputSchema": map[string]any{"type": "object", "properties": map[string]any{"title": map[string]any{"type": "string"}, "repo": map[string]any{"type": "string"}}, "required": []string{"title", "repo"}},
			}}}})
		case "tools/call":
			upstreamCalls.Add(1)
			_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": id, "error": map[string]any{"code": diagnose.InvalidParams, "message": "Invalid params"}})
		default:
			_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{}})
		}
	}))
	t.Cleanup(upstream.Close)

	var providerCalls atomic.Int32
	provider := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		providerCalls.Add(1)
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"model": "test-model", "choices": []any{map[string]any{
			"message": map[string]any{"content": repaired},
		}}})
	}))
	t.Cleanup(provider.Close)

	dir := t.TempDir()
	registry, err := NewRegistry(&config.Config{MCPServers: map[string]*config.Server{"demo": {Name: "demo", URL: upstream.URL}}}, Paths{State: dir, Cache: dir}, nil)
	if err != nil {
		t.Fatal(err)
	}
	registry.history = diagnose.OpenHistory(filepath.Join(dir, CatalogHistoryFile), 8)
	p, ok := registry.Pool("demo")
	if !ok {
		t.Fatal("demo pool missing")
	}
	toolSchema := func(required ...string) json.RawMessage {
		props := map[string]any{}
		for _, name := range required {
			props[name] = map[string]any{"type": "string"}
		}
		b, marshalErr := json.Marshal(map[string]any{"type": "object", "properties": props, "required": required})
		if marshalErr != nil {
			t.Fatal(marshalErr)
		}
		return b
	}
	p.SetSchemas([]mcpclient.Tool{{Name: "create_issue", InputSchema: toolSchema("title")}}, nil, nil, "", time.Now(), time.Time{}, false)
	registry.ObserveCatalog()
	p.SetSchemas([]mcpclient.Tool{{Name: "create_issue", InputSchema: toolSchema("title", "repo")}}, nil, nil, "", time.Now(), time.Time{}, false)
	registry.ObserveCatalog()
	broker, err := elicit.Open(filepath.Join(dir, "elicit.db"))
	if err != nil {
		t.Fatal(err)
	}
	registry.broker = broker
	registry.consumer.AskTimeout = time.Second
	t.Cleanup(func() { _ = broker.Close() })
	t.Cleanup(func() { _ = registry.Close() })

	schema, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	set := settings.NewSet(schema).WithOverrides(map[string]string{
		"repair.autonomy": autonomy, "repair.provider": "openai", "repair.url": provider.URL, "repair.model": "test-model",
		"artifacts.enabled": "true", "elicit.askTimeout": "1s",
	}, "test")
	s := &Server{reg: registry, set: set, paths: Paths{State: filepath.Join(dir, "state")}, logger: log.New(io.Discard, "", 0)}
	s.execSetOnce.Do(func() { s.execSet = set })
	return repairCallFixture{server: s, broker: broker, upstreamCalls: &upstreamCalls, providerCalls: &providerCalls}
}

func (f repairCallFixture) request() *http.Request {
	return httptest.NewRequest(http.MethodPost, "/v1/call", strings.NewReader(`{"server":"demo","tool":"create_issue","args":{}}`))
}

func waitForRepairQuestion(t *testing.T, broker *elicit.Broker) elicit.Request {
	t.Helper()
	deadline := time.Now().Add(time.Second)
	for time.Now().Before(deadline) {
		pending, err := broker.Pending(elicit.Filter{})
		if err != nil {
			t.Fatalf("list consent prompts: %v", err)
		}
		if len(pending) > 0 {
			return pending[0]
		}
		time.Sleep(5 * time.Millisecond)
	}
	t.Fatal("oracle: repair autonomy ask must publish a consent prompt before calling the repair provider")
	return elicit.Request{}
}

func TestHandleCallAskRequiresConsentBeforeRepair(t *testing.T) {
	f := newRepairCallFixture(t, "ask", `await demo.create_issue({"title":"fixed","repo":"example"});`)
	response := httptest.NewRecorder()
	done := make(chan struct{})
	go func() {
		f.server.handleCall(response, f.request())
		close(done)
	}()
	pending := waitForRepairQuestion(t, f.broker)
	if got := f.providerCalls.Load(); got != 0 {
		t.Fatalf("oracle: model repair must wait for explicit consent, provider calls = %d", got)
	}
	if got := f.upstreamCalls.Load(); got != 0 {
		t.Fatalf("oracle: locally refused original call must not reach the upstream, calls = %d", got)
	}
	if err := f.broker.Respond(elicit.Answer{ID: pending.ID, Action: elicit.Decline, By: "test"}); err != nil {
		t.Fatalf("decline repair consent: %v", err)
	}
	<-done
	var body CallErrorBody
	if err := json.Unmarshal(response.Body.Bytes(), &body); err != nil {
		t.Fatalf("decode preserved call failure: %v", err)
	}
	if response.Code != http.StatusBadGateway || !strings.Contains(body.Error, "Invalid params") || len(body.Diagnostics) == 0 {
		t.Fatalf("oracle: declined consent must leave the deterministic failure intact, status=%d body=%+v", response.Code, body)
	}
	if got := f.providerCalls.Load(); got != 0 {
		t.Fatalf("oracle: declined consent must not invoke the provider, calls = %d", got)
	}
}
