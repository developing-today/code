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
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

func TestFailedCallRepairEligibility(t *testing.T) {
	var background callReq
	if err := json.Unmarshal([]byte("{\"task\":{\"ttl\":1}}"), &background); err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name string
		req  callReq
		want bool
	}{
		{name: "direct synchronous call", want: true},
		{name: "generated call", req: callReq{LazyLanguage: "typescript"}, want: false},
		{name: "background call", req: background, want: false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := failedCallRepairEligible(tc.req); got != tc.want {
				t.Fatalf("oracle: eligibility = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestHandleCallProposalPreservesFailureAndDoesNotRetry(t *testing.T) {
	var toolCalls atomic.Int32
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
			toolCalls.Add(1)
			_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": id, "error": map[string]any{"code": diagnose.InvalidParams, "message": "Invalid params"}})
		default:
			_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{}})
		}
	}))
	defer upstream.Close()

	var providerCalls atomic.Int32
	provider := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		providerCalls.Add(1)
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"model": "test-model", "choices": []any{map[string]any{
			"message": map[string]any{"content": "await demo.create_issue({title: 'fixed', repo: 'example'});"},
		}}})
	}))
	defer provider.Close()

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
	defer registry.Close()
	schema, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	set := settings.NewSet(schema).WithOverrides(map[string]string{
		"repair.autonomy": "propose", "repair.provider": "openai", "repair.url": provider.URL, "repair.model": "test-model",
		"artifacts.enabled": "true",
	}, "test")
	s := &Server{reg: registry, set: set, paths: Paths{State: filepath.Join(dir, "state")}, logger: log.New(io.Discard, "", 0)}
	s.execSetOnce.Do(func() { s.execSet = set })

	w := httptest.NewRecorder()
	req := httptest.NewRequest(http.MethodPost, "/v1/call", strings.NewReader("{\"server\":\"demo\",\"tool\":\"create_issue\",\"args\":{}}"))
	req.Header.Set("X-Mcpx-Run", "repair-run")
	s.handleCall(w, req)

	if w.Code != http.StatusBadGateway {
		t.Fatalf("oracle: response preserves upstream failure status, got %d: %s", w.Code, w.Body.String())
	}
	var body CallErrorBody
	if err := json.Unmarshal(w.Body.Bytes(), &body); err != nil {
		t.Fatalf("decode call error: %v (%s)", err, w.Body.String())
	}
	if body.Upstream == nil || body.Upstream.Code != diagnose.InvalidParams || body.Error == "" {
		t.Fatalf("oracle: original upstream failure and diagnostics remain visible: %+v", body)
	}
	if body.RepairProposal == nil || body.RepairProposal.Artifact.ID == "" {
		t.Fatalf("oracle: validated proposal is attached as an artifact: %+v", body)
	}
	if got := toolCalls.Load(); got != 1 {
		t.Fatalf("oracle: proposal creation never replays the failed call, upstream calls = %d", got)
	}
	if got := providerCalls.Load(); got != 1 {
		t.Fatalf("oracle: one proposal requires one provider completion, provider calls = %d", got)
	}
}
