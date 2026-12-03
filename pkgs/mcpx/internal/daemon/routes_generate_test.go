package daemon

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

// Script-side generate (#1925, docs/script-generate.md): the handler's
// contract is that a model-side outcome is a value with an errorKind,
// never a throw and never an HTTP error.

func generatePolicy() ConsumerPolicy {
	pol := defaultConsumerPolicy()
	pol.ModelTimeout = 5 * time.Second
	return pol
}

func TestScriptGenerateNoProviderIsUnavailable(t *testing.T) {
	s := intentTestServer()
	ctx := withPolicy(context.Background(), generatePolicy())
	res := s.scriptGenerate(ctx, []byte(`{"prompt":"hello"}`))
	if res.OK || res.ErrorKind != "unavailable" {
		t.Fatalf("res = %+v, want ok=false kind=unavailable (model.provider defaults to none)", res)
	}
}

func TestScriptGenerateSamplingIsUnavailableForScriptCalls(t *testing.T) {
	// Contract section 3: explicit sampling needs the caller-scoped
	// answerer of generate_sampling.go, which needs a broker. This
	// server's registry has none, so no sampling path is installed
	// and explicit selection is unavailable. (With a broker, explicit
	// selection answers: routes_generate_sampling_test.go.)
	s := intentTestServer()
	pol := generatePolicy()
	pol.ModelProvider = "sampling"
	ctx := withPolicy(context.Background(), pol)
	res := s.scriptGenerate(ctx, []byte(`{"prompt":"hello"}`))
	if res.OK || res.ErrorKind != "unavailable" {
		t.Fatalf("res = %+v, want ok=false kind=unavailable", res)
	}
	if !strings.Contains(res.Error, "sampling") {
		t.Errorf("error = %q, want it to name the sampling path", res.Error)
	}
}

func TestScriptGenerateRejectedOptions(t *testing.T) {
	s := intentTestServer()
	ctx := withPolicy(context.Background(), generatePolicy())
	cases := map[string]string{
		"not an object":     `[1,2]`,
		"missing prompt":    `{"system":"x"}`,
		"empty prompt":      `{"prompt":"  "}`,
		"unknown field":     `{"prompt":"hi","promt":"typo"}`,
		"bad timeout":       `{"prompt":"hi","timeout":"soon"}`,
		"negative timeout":  `{"prompt":"hi","timeout":"-5s"}`,
		"fractional tokens": `{"prompt":"hi","maxTokens":1.5}`,
		"malformed model":   `{"prompt":"hi","model":"openai/"}`,
		"leading slash":     `{"prompt":"hi","model":"/gpt-5"}`,
		"schema not object": `{"prompt":"hi","schema":[1]}`,
	}
	for name, body := range cases {
		res := s.scriptGenerate(ctx, []byte(body))
		if res.OK || res.ErrorKind != "rejected" {
			t.Errorf("%s: res = %+v, want ok=false kind=rejected", name, res)
		}
	}
}

// fakeModelEndpoint is an OpenAI-compatible endpoint that records the
// payload it was sent and answers with a fixed completion.
func fakeModelEndpoint(t *testing.T, status int, reply string) (*httptest.Server, *map[string]any) {
	t.Helper()
	var got map[string]any
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		_ = json.Unmarshal(body, &got)
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(status)
		_, _ = io.WriteString(w, reply)
	}))
	t.Cleanup(srv.Close)
	return srv, &got
}

func TestScriptGenerateProviderAnswers(t *testing.T) {
	srv, got := fakeModelEndpoint(t, http.StatusOK,
		`{"model":"test-model","choices":[{"message":{"role":"assistant","content":"one sentence"}}]}`)
	s := intentTestServer()
	pol := generatePolicy()
	pol.ModelProvider = "openai"
	pol.ModelBaseURL = srv.URL
	pol.ModelDefault = "openai/test-model"
	pol.ModelBudget = 100
	ctx := withPolicy(context.Background(), pol)

	res := s.scriptGenerate(ctx, []byte(
		`{"prompt":"summarise these rows","system":"you answer in lowercase","maxTokens":5000,"stop":["\n\n"]}`))
	if !res.OK {
		t.Fatalf("res = %+v, want ok", res)
	}
	if res.Text != "one sentence" || res.Model != "test-model" || res.Provider != "openai" {
		t.Errorf("res = %+v, want text/model/provider from the backend", res)
	}
	msgs, _ := (*got)["messages"].([]any)
	if len(msgs) != 2 {
		t.Fatalf("payload messages = %v, want system then user", (*got)["messages"])
	}
	first, _ := msgs[0].(map[string]any)
	if first["role"] != "system" || first["content"] != "you answer in lowercase" {
		t.Errorf("first message = %v, want the system prompt first", first)
	}
	// Contract section 5: the per-call ask (5000) is capped by
	// model.budget (100). The backend's token-limit parameter name
	// varies by model; either spelling carries the capped value.
	capped := false
	for _, key := range []string{"max_tokens", "max_completion_tokens"} {
		if v, ok := (*got)[key].(float64); ok && v == 100 {
			capped = true
		}
	}
	if !capped {
		t.Errorf("payload = %v, want a token limit capped at the model.budget of 100", *got)
	}
}

func TestScriptGenerateProviderFailureHidesRawPayload(t *testing.T) {
	// Contract section 6: failure text must not expose raw provider
	// payloads. The endpoint's body is a marker that must not survive
	// into the result.
	srv, _ := fakeModelEndpoint(t, http.StatusInternalServerError, `{"detail":"RAW-PAYLOAD-MARKER"}`)
	s := intentTestServer()
	pol := generatePolicy()
	pol.ModelProvider = "openai"
	pol.ModelBaseURL = srv.URL
	pol.ModelDefault = "openai/test-model"
	ctx := withPolicy(context.Background(), pol)

	res := s.scriptGenerate(ctx, []byte(`{"prompt":"hello"}`))
	if res.OK || res.ErrorKind != "provider" {
		t.Fatalf("res = %+v, want ok=false kind=provider", res)
	}
	if strings.Contains(res.Error, "RAW-PAYLOAD-MARKER") {
		t.Errorf("error = %q, leaks the raw provider payload", res.Error)
	}
}

func TestScriptGenerateCallTimeoutIsTimeoutKind(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		time.Sleep(2 * time.Second)
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"model":"m","choices":[{"message":{"content":"late"}}]}`)
	}))
	defer srv.Close()
	s := intentTestServer()
	pol := generatePolicy()
	pol.ModelProvider = "openai"
	pol.ModelBaseURL = srv.URL
	pol.ModelDefault = "openai/test-model"
	ctx := withPolicy(context.Background(), pol)

	res := s.scriptGenerate(ctx, []byte(`{"prompt":"hello","timeout":"50ms"}`))
	if res.OK || res.ErrorKind != "timeout" {
		t.Fatalf("res = %+v, want ok=false kind=timeout", res)
	}
}

func TestHandleGenerateAnswersResultJSON(t *testing.T) {
	s := intentTestServer()
	req := httptest.NewRequest(http.MethodPost, "/v1/generate", strings.NewReader(`{"prompt":"hello"}`))
	req = req.WithContext(withPolicy(req.Context(), generatePolicy()))
	rec := httptest.NewRecorder()
	s.handleGenerate(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("status = %d, want 200 (a model-side outcome is a value)", rec.Code)
	}
	var res generateResult
	if err := json.Unmarshal(rec.Body.Bytes(), &res); err != nil {
		t.Fatalf("body is not a generate result: %v", err)
	}
	if res.OK || res.ErrorKind != "unavailable" {
		t.Errorf("res = %+v, want ok=false kind=unavailable", res)
	}
}
