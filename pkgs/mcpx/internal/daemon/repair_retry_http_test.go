package daemon

import (
	"context"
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

func newRepairCallFixture(t *testing.T, autonomy, repaired string, successAt int32, errorCode int, failProvider ...bool) repairCallFixture {
	t.Helper()
	var upstreamCalls atomic.Int32
	providerFailure := len(failProvider) > 0 && failProvider[0]
	if errorCode == 0 {
		errorCode = diagnose.InvalidParams
	}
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
			callNumber := upstreamCalls.Add(1)
			if successAt > 0 && callNumber == successAt {
				_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{"content": []any{map[string]any{"type": "text", "text": "created"}}}})
				return
			}
			message := "Invalid params"
			if errorCode != diagnose.InvalidParams {
				message = "operation outcome is uncertain"
			}
			_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": id, "error": map[string]any{"code": errorCode, "message": message}})
		default:
			_ = json.NewEncoder(w).Encode(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{}})
		}
	}))
	t.Cleanup(upstream.Close)

	var providerCalls atomic.Int32
	provider := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		providerCalls.Add(1)
		if providerFailure {
			w.WriteHeader(http.StatusServiceUnavailable)
			return
		}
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
	t.Cleanup(registry.Close)

	schema, err := settings.New(settings.Registry())
	if err != nil {
		t.Fatal(err)
	}
	set := settings.NewSet(schema).WithOverrides(map[string]string{
		"autonomy.max": "run", "repair.autonomy": autonomy,
		"repair.provider": "openai", "repair.url": provider.URL, "repair.model": "test-model",
		"artifacts.enabled": "true", "elicit.askTimeout": "1s",
	}, "test")
	s := &Server{reg: registry, set: set, paths: Paths{State: filepath.Join(dir, "state")}, logger: log.New(io.Discard, "", 0)}
	s.execSetOnce.Do(func() { s.execSet = set })
	return repairCallFixture{server: s, broker: broker, upstreamCalls: &upstreamCalls, providerCalls: &providerCalls}
}

func (f repairCallFixture) request(args ...string) *http.Request {
	payload := `{"server":"demo","tool":"create_issue","args":{}}`
	if len(args) > 0 {
		payload = `{"server":"demo","tool":"create_issue","args":` + args[0] + `}`
	}
	return httptest.NewRequest(http.MethodPost, "/v1/call", strings.NewReader(payload))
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
	f := newRepairCallFixture(t, "ask", `await demo.create_issue({"title":"fixed","repo":"example"});`, 0, 0)
	response := httptest.NewRecorder()
	done := make(chan struct{})
	go func() {
		f.server.handleCall(response, f.request())
		close(done)
	}()
	pending := waitForRepairQuestion(t, f.broker)
	if pending.Audience != elicit.ToHuman || pending.Reason == "" || !strings.Contains(pending.Message, "will not be executed or retried") {
		t.Fatalf("oracle: repair consent warning is routed to a human, explains the action, and records why: audience=%q reason=%q message=%q", pending.Audience, pending.Reason, pending.Message)
	}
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

func TestAskRepairConsentRequiresDeterministicDiagnostic(t *testing.T) {
	f := newRepairCallFixture(t, "ask", `await demo.create_issue({"title":"fixed","repo":"example"});`, 0, 0)
	if f.server.askRepairConsent(context.Background(), "demo", "create_issue", "", nil) {
		t.Fatal("oracle: consent cannot authorize sending a call without a deterministic diagnostic")
	}
	pending, err := f.broker.Pending(elicit.Filter{})
	if err != nil {
		t.Fatalf("list consent prompts: %v", err)
	}
	if len(pending) != 0 {
		t.Fatalf("oracle: no consent prompt is opened without a deterministic diagnostic, pending=%d", len(pending))
	}
}

func TestHandleCallRunRetriesOneValidatedCall(t *testing.T) {
	f := newRepairCallFixture(t, "run", `await demo.create_issue({"title":"fixed","repo":"example"});`, 1, 0)
	response := httptest.NewRecorder()
	f.server.handleCall(response, f.request())
	if response.Code != http.StatusOK {
		t.Fatalf("oracle: one validated repair retry returns the tool result, status=%d body=%s", response.Code, response.Body.String())
	}
	if got := f.providerCalls.Load(); got != 1 {
		t.Fatalf("oracle: one failure permits exactly one repair completion, calls = %d", got)
	}
	if got := f.upstreamCalls.Load(); got != 1 {
		t.Fatalf("oracle: the repaired call is executed exactly once, calls = %d", got)
	}
	var result map[string]any
	if err := json.Unmarshal(response.Body.Bytes(), &result); err != nil || result["repairRetried"] != true {
		t.Fatalf("oracle: successful automatic repair is disclosed in the result, body=%s error=%v", response.Body.String(), err)
	}
}

func TestHandleCallRunDoesNotRetryASecondTime(t *testing.T) {
	f := newRepairCallFixture(t, "run", `await demo.create_issue({"title":"fixed","repo":"example"});`, 0, 0)
	response := httptest.NewRecorder()
	f.server.handleCall(response, f.request())
	var body CallErrorBody
	if err := json.Unmarshal(response.Body.Bytes(), &body); err != nil {
		t.Fatalf("decode preserved call failure: %v", err)
	}
	if response.Code != http.StatusBadGateway || !strings.Contains(body.Error, "Invalid params") || len(body.Diagnostics) == 0 || !body.RepairRetried || body.RepairRetryError == "" {
		t.Fatalf("oracle: a failed repair retry preserves the original deterministic failure and records its single retry, status=%d body=%+v", response.Code, body)
	}
	if got := f.providerCalls.Load(); got != 1 {
		t.Fatalf("oracle: a failed repair is never fed back to the provider, calls = %d", got)
	}
	if got := f.upstreamCalls.Load(); got != 1 {
		t.Fatalf("oracle: at most one retry reaches the tool, calls = %d", got)
	}
}

func TestHandleCallAskAcceptanceCreatesProposalWithoutExecuting(t *testing.T) {
	f := newRepairCallFixture(t, "ask", `await demo.create_issue({"title":"fixed","repo":"example"});`, 0, 0)
	response := httptest.NewRecorder()
	done := make(chan struct{})
	go func() {
		f.server.handleCall(response, f.request())
		close(done)
	}()
	pending := waitForRepairQuestion(t, f.broker)
	if got := f.providerCalls.Load(); got != 0 {
		t.Fatalf("oracle: provider must not receive repair input before consent, calls = %d", got)
	}
	content, err := json.Marshal(map[string]any{repairConsentField: true})
	if err != nil {
		t.Fatal(err)
	}
	if err := f.broker.Respond(elicit.Answer{ID: pending.ID, Action: elicit.Accept, Content: content, By: "test"}); err != nil {
		t.Fatalf("accept repair consent: %v", err)
	}
	<-done
	var body CallErrorBody
	if err := json.Unmarshal(response.Body.Bytes(), &body); err != nil {
		t.Fatalf("decode proposed repair: %v", err)
	}
	if response.Code != http.StatusBadGateway || body.RepairProposal == nil || body.RepairProposal.Artifact.ID == "" {
		t.Fatalf("oracle: accepted ask yields a reviewable proposal while preserving the original failure, status=%d body=%+v", response.Code, body)
	}
	if got := f.providerCalls.Load(); got != 1 {
		t.Fatalf("oracle: consent permits one model proposal, calls = %d", got)
	}
	if got := f.upstreamCalls.Load(); got != 0 {
		t.Fatalf("oracle: ask creates a proposal and never executes it, upstream calls = %d", got)
	}
}

func TestHandleCallAskProviderFailureKeepsOriginalError(t *testing.T) {
	f := newRepairCallFixture(t, "ask", `await demo.create_issue({"title":"fixed","repo":"example"});`, 0, 0, true)
	response := httptest.NewRecorder()
	done := make(chan struct{})
	go func() {
		f.server.handleCall(response, f.request())
		close(done)
	}()
	pending := waitForRepairQuestion(t, f.broker)
	content, err := json.Marshal(map[string]any{repairConsentField: true})
	if err != nil {
		t.Fatal(err)
	}
	if err := f.broker.Respond(elicit.Answer{ID: pending.ID, Action: elicit.Accept, Content: content, By: "test"}); err != nil {
		t.Fatalf("accept repair consent: %v", err)
	}
	<-done
	var body CallErrorBody
	if err := json.Unmarshal(response.Body.Bytes(), &body); err != nil {
		t.Fatalf("decode preserved call failure: %v", err)
	}
	if response.Code != http.StatusBadGateway || !strings.Contains(body.Error, "Invalid params") || len(body.Diagnostics) == 0 || body.RepairProposal != nil {
		t.Fatalf("oracle: provider failure leaves the original error and diagnostics, status=%d body=%+v", response.Code, body)
	}
	if got := f.providerCalls.Load(); got != 1 {
		t.Fatalf("oracle: accepted consent reaches the failing provider once, calls = %d", got)
	}
	if got := f.upstreamCalls.Load(); got != 0 {
		t.Fatalf("oracle: provider failure never executes a repair, upstream calls = %d", got)
	}
}

func TestHandleCallRunDoesNotRetryUncertainOutcome(t *testing.T) {
	f := newRepairCallFixture(t, "run", `await demo.create_issue({"title":"fixed","repo":"example"});`, 0, -32000)
	response := httptest.NewRecorder()
	f.server.handleCall(response, f.request(`{"title":"original","repo":"example"}`))
	if response.Code < http.StatusBadRequest {
		t.Fatalf("oracle: uncertain upstream outcome remains a failure, status=%d body=%s", response.Code, response.Body.String())
	}
	if got := f.upstreamCalls.Load(); got != 1 {
		t.Fatalf("oracle: an uncertain outcome is never replayed, tool calls = %d", got)
	}
	if got := f.providerCalls.Load(); got != 0 {
		t.Fatalf("oracle: an uncertain outcome without deterministic diagnostics does not start repair, provider calls = %d", got)
	}
}
