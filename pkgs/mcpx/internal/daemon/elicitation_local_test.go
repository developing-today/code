package daemon

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/elicit"
)

func TestElicitationAnswerLocallyUsesConfiguredProviderForSafeForm(t *testing.T) {
	var calls atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		body, _ := io.ReadAll(r.Body)
		var req struct {
			ResponseFormat struct {
				JSONSchema struct {
					Schema map[string]any `json:"schema"`
				} `json:"json_schema"`
			} `json:"response_format"`
		}
		if err := json.Unmarshal(body, &req); err != nil {
			t.Errorf("provider request: %v", err)
		}
		if req.ResponseFormat.JSONSchema.Schema["type"] != "object" {
			t.Errorf("provider schema = %v, want requestedSchema", req.ResponseFormat.JSONSchema.Schema)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"model":"test","choices":[{"message":{"content":"{\"repo\":\"acme\"}"}}]}`)
	}))
	defer srv.Close()

	r := &Registry{consumer: ConsumerPolicy{
		ElicitationAnswerLocally: true,
		ModelProvider:            "openai",
		ModelBaseURL:             srv.URL,
		ModelDefault:             "openai/test-model",
		ModelTimeout:             5 * time.Second,
	}}
	out, err := r.answerServer(context.Background(), "demo", "key", "elicitation/create", json.RawMessage(
		`{"mode":"form","message":"Which repository?","requestedSchema":{"type":"object","properties":{"repo":{"type":"string"}},"required":["repo"],"additionalProperties":false}}`))
	if err != nil {
		t.Fatalf("answerServer: %v", err)
	}
	result, ok := out.(map[string]any)
	if !ok || result["action"] != "accept" {
		t.Fatalf("oracle: a schema-valid model answer should accept the safe form; got %v", out)
	}
	var content map[string]any
	if err := json.Unmarshal(result["content"].(json.RawMessage), &content); err != nil {
		t.Fatalf("content is not JSON: %v", err)
	}
	if content["repo"] != "acme" || calls.Load() != 1 {
		t.Fatalf("content=%v model calls=%d; want repo=acme and one call", content, calls.Load())
	}
}

func TestElicitationAnswerLocallyNeverAnswersHumanRoutedModes(t *testing.T) {
	for _, tc := range []struct {
		name   string
		params string
	}{
		{"consent", `{"mode":"form","message":"Proceed?","requestedSchema":{"type":"object","properties":{"confirm":{"type":"boolean"}},"required":["confirm"]}}`},
		{"sensitive", `{"mode":"form","message":"API token?","requestedSchema":{"type":"object","properties":{"api_token":{"type":"string"}}}}`},
		{"url", `{"mode":"url","message":"Sign in","url":"https://example.invalid/auth"}`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var calls atomic.Int32
			srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
				calls.Add(1)
				_, _ = io.WriteString(w, `{"model":"test","choices":[{"message":{"content":"{}"}}]}`)
			}))
			defer srv.Close()
			r := &Registry{consumer: ConsumerPolicy{
				ElicitationAnswerLocally: true,
				ModelProvider:            "openai",
				ModelBaseURL:             srv.URL,
				ModelDefault:             "openai/test-model",
			}}
			out, err := r.answerServer(context.Background(), "demo", "key", "elicitation/create", json.RawMessage(tc.params))
			if err != nil {
				t.Fatalf("answerServer: %v", err)
			}
			result, _ := out.(map[string]any)
			if result["action"] != "cancel" || calls.Load() != 0 {
				t.Fatalf("oracle: %s must keep the existing broker/no-broker route; result=%v model calls=%d", tc.name, result, calls.Load())
			}
		})
	}
}

func TestElicitationAnswerLocallyFallsBackWhenModelAnswerViolatesSchema(t *testing.T) {
	var calls atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		calls.Add(1)
		_, _ = io.WriteString(w, `{"model":"test","choices":[{"message":{"content":"{\"repo\":7}"}}]}`)
	}))
	defer srv.Close()
	r := &Registry{consumer: ConsumerPolicy{
		ElicitationAnswerLocally: true,
		ModelProvider:            "openai",
		ModelBaseURL:             srv.URL,
		ModelDefault:             "openai/test-model",
	}}
	out, err := r.answerServer(context.Background(), "demo", "key", "elicitation/create", json.RawMessage(
		`{"mode":"form","message":"Which repository?","requestedSchema":{"type":"object","properties":{"repo":{"type":"string"}},"required":["repo"]}}`))
	if err != nil {
		t.Fatalf("answerServer: %v", err)
	}
	result, _ := out.(map[string]any)
	if result["action"] != "cancel" || calls.Load() != 1 {
		t.Fatalf("oracle: invalid model output must not be relayed; result=%v model calls=%d", result, calls.Load())
	}
}

func TestElicitationAnswerLocallyFallsBackToBrokerWhenProviderFails(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		http.Error(w, "provider unavailable", http.StatusServiceUnavailable)
	}))
	defer srv.Close()
	r, broker := audienceRig(t)
	r.consumer = ConsumerPolicy{
		ElicitationAnswerLocally: true,
		ModelProvider:            "openai",
		ModelBaseURL:             srv.URL,
		ModelDefault:             "openai/test-model",
	}
	if err := broker.NoteAnswerer("agent"); err != nil {
		t.Fatal(err)
	}
	done := make(chan struct {
		out any
		err error
	}, 1)
	go func() {
		out, err := r.answerServer(context.Background(), "demo", "key", "elicitation/create", json.RawMessage(
			`{"mode":"form","message":"Which repository?","requestedSchema":{"type":"object","properties":{"repo":{"type":"string"}},"required":["repo"]}}`))
		done <- struct {
			out any
			err error
		}{out: out, err: err}
	}()
	var questionID string
	for i := 0; i < 200 && questionID == ""; i++ {
		pending, err := broker.Pending(elicit.Filter{})
		if err != nil {
			t.Fatal(err)
		}
		if len(pending) > 0 {
			questionID = pending[0].ID
		}
		time.Sleep(2 * time.Millisecond)
	}
	if questionID == "" {
		t.Fatal("provider failure should fall back to the existing agent broker route")
	}
	if err := broker.Respond(elicit.Answer{
		ID: questionID, Action: elicit.Accept, By: "agent",
		Content: json.RawMessage(`{"repo":"broker-answer"}`),
	}); err != nil {
		t.Fatal(err)
	}
	got := <-done
	if got.err != nil {
		t.Fatalf("answerServer after broker fallback: %v", got.err)
	}
	result, _ := got.out.(map[string]any)
	if result["action"] != "accept" {
		t.Fatalf("broker answer action = %v, want accept", result)
	}
	var content map[string]any
	if err := json.Unmarshal(result["content"].(json.RawMessage), &content); err != nil {
		t.Fatalf("broker content: %v", err)
	}
	if content["repo"] != "broker-answer" {
		t.Fatalf("content = %v, want broker answer", content)
	}
}

func TestElicitationAnswerLocallyOffKeepsBrokerRoute(t *testing.T) {
	var calls atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		calls.Add(1)
		_, _ = io.WriteString(w, `{"model":"test","choices":[{"message":{"content":"{\"repo\":\"acme\"}"}}]}`)
	}))
	defer srv.Close()
	r := &Registry{consumer: ConsumerPolicy{
		ModelProvider: "openai", ModelBaseURL: srv.URL, ModelDefault: "openai/test-model",
	}}
	out, err := r.answerServer(context.Background(), "demo", "key", "elicitation/create", json.RawMessage(
		`{"mode":"form","message":"Which repository?","requestedSchema":{"type":"object","properties":{"repo":{"type":"string"}}}}`))
	if err != nil {
		t.Fatalf("answerServer: %v", err)
	}
	result, _ := out.(map[string]any)
	if result["action"] != "cancel" || calls.Load() != 0 {
		t.Fatalf("oracle: default-off keeps existing no-broker behavior; result=%v model calls=%d", result, calls.Load())
	}
}
