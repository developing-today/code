package daemon

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/elicit"
	"github.com/developing-today/code/pkgs/mcpx/internal/model"
)

// Script-side generate broker answerers (#1925 slices 2 and 3): the
// named e2e tests use the broker request, resolved generate result and
// cancellation cleanup as their oracles. The edge tests pin explicit
// selection, no fallback, and the no-recursion/single-flight contract.

func samplingGenerateServer(t *testing.T) (*Server, *elicit.Broker) {
	t.Helper()
	reg := samplingRegistry(t)
	return &Server{reg: reg}, reg.broker
}

func samplingGeneratePolicy() ConsumerPolicy {
	pol := generatePolicy()
	pol.ModelProvider = "sampling"
	return pol
}

// awaitPending polls until exactly one question is pending for the
// session and returns it.
func awaitPending(t *testing.T, b *elicit.Broker, session string) elicit.Request {
	t.Helper()
	deadline := time.Now().Add(5 * time.Second)
	for {
		pending, err := b.Pending(elicit.Filter{Session: session})
		if err != nil {
			t.Fatal(err)
		}
		if len(pending) == 1 {
			return pending[0]
		}
		if len(pending) > 1 {
			t.Fatalf("pending = %d, want exactly one question for the caller", len(pending))
		}
		if time.Now().After(deadline) {
			t.Fatal("the sampling question never reached the broker")
		}
		time.Sleep(10 * time.Millisecond)
	}
}

func generateViaHTTP(s *Server, ctx context.Context, body, session, run string) (generateResult, int, error) {
	req := httptest.NewRequest(http.MethodPost, "/v1/generate", strings.NewReader(body)).WithContext(ctx)
	req.Header.Set("X-Mcpx-Session", session)
	req.Header.Set("X-Mcpx-Run", run)
	rec := httptest.NewRecorder()
	s.handleGenerate(rec, req)
	var result generateResult
	if err := json.NewDecoder(rec.Body).Decode(&result); err != nil {
		return generateResult{}, rec.Code, err
	}
	return result, rec.Code, nil
}

type generateHTTPResult struct {
	result generateResult
	status int
	err    error
}

func TestScriptGenerateSamplingE2E(t *testing.T) {
	s, broker := samplingGenerateServer(t)
	ctx := withRun(withPolicy(context.Background(), samplingGeneratePolicy()), "run-1")

	resc := make(chan generateResult, 1)
	go func() {
		resc <- s.scriptGenerateFor(ctx, []byte(
			`{"prompt":"summarise these rows","system":"you answer in lowercase"}`), "sess-1")
	}()

	// Oracle part 1: the observed sampling request -- one question,
	// scoped to the caller's session, carrying the call's prompt as a
	// CreateMessageRequest.
	q := awaitPending(t, broker, "sess-1")
	if q.Mode != elicit.Sample {
		t.Fatalf("question mode = %v, want a sampling question", q.Mode)
	}
	if !strings.Contains(string(q.Schema), "summarise these rows") {
		t.Fatalf("question params = %s, want the call's prompt in the sampling request", q.Schema)
	}
	if !strings.Contains(string(q.Schema), "you answer in lowercase") {
		t.Fatalf("question params = %s, want the call's system prompt in the sampling request", q.Schema)
	}

	answer := json.RawMessage(
		`{"role":"assistant","model":"caller-model","content":{"type":"text","text":"one sampled sentence"},"stopReason":"endTurn"}`)
	if err := broker.Respond(elicit.Answer{ID: q.ID, Action: elicit.Accept, Content: answer, By: "tester"}); err != nil {
		t.Fatal(err)
	}

	// Oracle part 2: the resolved answer is the generate result.
	select {
	case res := <-resc:
		if !res.OK {
			t.Fatalf("res = %+v, want ok", res)
		}
		if res.Text != "one sampled sentence" || res.Model != "caller-model" || res.Provider != "sampling" {
			t.Errorf("res = %+v, want the sampling answer verbatim with its model and provider", res)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("scriptGenerate did not return after the answer")
	}

	// Oracle part 3: nothing is left live behind the call.
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
		t.Errorf("pending after the call = %v (err %v), want none", len(pending), err)
	}
}

func TestScriptGenerateSamplingCancellationSettlesQuestion(t *testing.T) {
	s, broker := samplingGenerateServer(t)
	ctx, cancel := context.WithCancel(
		withRun(withPolicy(context.Background(), samplingGeneratePolicy()), "run-2"))
	resc := make(chan generateResult, 1)
	go func() {
		resc <- s.scriptGenerateFor(ctx, []byte(`{"prompt":"hello"}`), "sess-2")
	}()

	q := awaitPending(t, broker, "sess-2")
	cancel() // the caller goes away with the question unanswered

	select {
	case res := <-resc:
		if res.OK || res.ErrorKind != "timeout" {
			t.Fatalf("res = %+v, want ok=false kind=timeout on cancellation", res)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("scriptGenerate did not return after cancellation")
	}

	// No live request left behind: the question is settled, as a
	// cancel, not still pending for a later answerer.
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
		t.Fatalf("pending after cancellation = %v (err %v), want none", len(pending), err)
	}
	ans, ok, err := broker.Lookup(q.ID)
	if err != nil || !ok {
		t.Fatalf("lookup = %+v, %v, %v; want the settled answer", ans, ok, err)
	}
	if ans.Action != elicit.Cancel {
		t.Errorf("settled action = %v, want cancel", ans.Action)
	}
}

func pluginGeneratePolicy() ConsumerPolicy {
	pol := generatePolicy()
	pol.ModelProvider = "plugin"
	return pol
}

func TestScriptGeneratePluginE2E(t *testing.T) {
	s, broker := samplingGenerateServer(t)
	ctx := withPolicy(context.Background(), pluginGeneratePolicy())
	resultc := make(chan generateHTTPResult, 1)
	go func() {
		result, status, err := generateViaHTTP(s, ctx,
			`{"prompt":"summarise these rows","system":"answer in lowercase"}`,
			"plugin-session-1", "plugin-run-1")
		resultc <- generateHTTPResult{result: result, status: status, err: err}
	}()

	// The broker request is the oracle for the plugin answerer path: it
	// is labelled plugin, carries the calling session and contains the
	// original generate request.
	q := awaitPending(t, broker, "plugin-session-1")
	if q.Mode != elicit.Sample {
		t.Fatalf("question mode = %v, want a model-answer question", q.Mode)
	}
	if q.Session != "plugin-session-1" {
		t.Fatalf("question session = %q, want the caller session", q.Session)
	}
	if !strings.Contains(q.Message, "model.provider=plugin") {
		t.Fatalf("question message = %q, want plugin label", q.Message)
	}
	if !strings.Contains(string(q.Schema), "summarise these rows") || !strings.Contains(string(q.Schema), "answer in lowercase") {
		t.Fatalf("question schema = %s, want the call prompt and system message", q.Schema)
	}
	if pending, err := broker.Pending(elicit.Filter{Session: "plugin-session-1"}); err != nil || len(pending) != 1 {
		t.Fatalf("pending before answer = %d (err %v), want exactly one question", len(pending), err)
	}
	second, status, err := generateViaHTTP(s, ctx, `{"prompt":"a second question"}`, "plugin-session-1", "plugin-run-1")
	if err != nil || status != http.StatusOK {
		t.Fatalf("second generate transport = status %d, err %v; want HTTP 200 result", status, err)
	}
	if second.OK || second.ErrorKind != "unavailable" {
		t.Fatalf("second generate = %+v, want one in-flight question to refuse stacking", second)
	}
	if pending, err := broker.Pending(elicit.Filter{Session: "plugin-session-1"}); err != nil || len(pending) != 1 {
		t.Fatalf("pending after refused second call = %d (err %v), want exactly one question", len(pending), err)
	}

	answer := json.RawMessage(
		`{"role":"assistant","model":"plugin-model","content":{"type":"text","text":"one plugin answer"},"stopReason":"endTurn"}`)
	if err := broker.Respond(elicit.Answer{ID: q.ID, Action: elicit.Accept, Content: answer, By: "plugin-answerer"}); err != nil {
		t.Fatal(err)
	}
	select {
	case res := <-resultc:
		if res.err != nil || res.status != http.StatusOK {
			t.Fatalf("generate transport = status %d, err %v; want HTTP 200 result", res.status, res.err)
		}
		if !res.result.OK || res.result.Text != "one plugin answer" || res.result.Model != "plugin-model" || res.result.Provider != "plugin" {
			t.Fatalf("generate result = %+v, want plugin answer and provider", res.result)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("scriptGenerate did not return after the plugin answer")
	}
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
		t.Fatalf("pending after plugin answer = %d (err %v), want none", len(pending), err)
	}
}

func TestScriptGeneratePluginRequestDeadlineSettlesQuestion(t *testing.T) {
	s, broker := samplingGenerateServer(t)
	ctx := withPolicy(context.Background(), pluginGeneratePolicy())
	resultc := make(chan generateHTTPResult, 1)
	go func() {
		result, status, err := generateViaHTTP(s, ctx,
			`{"prompt":"hello","timeout":"1s"}`, "plugin-session-deadline", "plugin-run-deadline")
		resultc <- generateHTTPResult{result: result, status: status, err: err}
	}()
	q := awaitPending(t, broker, "plugin-session-deadline")

	select {
	case res := <-resultc:
		if res.err != nil || res.status != http.StatusOK {
			t.Fatalf("generate transport = status %d, err %v; want HTTP 200 result", res.status, res.err)
		}
		if res.result.OK || res.result.ErrorKind != "timeout" {
			t.Fatalf("generate result = %+v, want timeout when the request deadline expires", res.result)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("scriptGenerate did not return at its request deadline")
	}
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
		t.Fatalf("pending after deadline = %d (err %v), want none", len(pending), err)
	}
	ans, ok, err := broker.Lookup(q.ID)
	if err != nil || !ok {
		t.Fatalf("lookup = %+v, %v, %v; want settled deadline cancellation", ans, ok, err)
	}
	if ans.Action != elicit.Cancel {
		t.Fatalf("settled action = %v, want cancel", ans.Action)
	}
}

func TestScriptGeneratePluginModelTimeoutSettlesQuestion(t *testing.T) {
	s, broker := samplingGenerateServer(t)
	pol := pluginGeneratePolicy()
	pol.ModelTimeout = 2 * time.Second
	ctx := withPolicy(context.Background(), pol)
	resultc := make(chan generateHTTPResult, 1)
	go func() {
		result, status, err := generateViaHTTP(s, ctx, `{"prompt":"hello"}`, "plugin-session-model-timeout", "plugin-run-model-timeout")
		resultc <- generateHTTPResult{result: result, status: status, err: err}
	}()
	q := awaitPending(t, broker, "plugin-session-model-timeout")

	select {
	case res := <-resultc:
		if res.err != nil || res.status != http.StatusOK {
			t.Fatalf("generate transport = status %d, err %v; want HTTP 200 result", res.status, res.err)
		}
		if res.result.OK || res.result.ErrorKind != "timeout" {
			t.Fatalf("generate result = %+v, want timeout when model.timeout expires", res.result)
		}
	case <-time.After(4 * time.Second):
		t.Fatal("scriptGenerate did not return at model.timeout")
	}
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
		t.Fatalf("pending after model timeout = %d (err %v), want none", len(pending), err)
	}
	ans, ok, err := broker.Lookup(q.ID)
	if err != nil || !ok {
		t.Fatalf("lookup = %+v, %v, %v; want settled model-timeout cancellation", ans, ok, err)
	}
	if ans.Action != elicit.Cancel {
		t.Fatalf("settled action = %v, want cancel", ans.Action)
	}
	// Oracle: either timer may win, but both settle cancellation and
	// classify the generation as a timeout (asserted above).
	if ans.By != "expiry" && ans.By != "script-generate" {
		t.Fatalf("settled by = %q, want expiry or script-generate", ans.By)
	}
}

// Oracle: an expiry answer is a deadline only when model.timeout is
// configured; prompt.sampleTimeout alone remains provider unavailable.
// Inject the expiry answer to exercise the broker-wins branch without
// depending on scheduler timing against the context deadline.
func TestScriptAnswererExpiryClassification(t *testing.T) {
	for _, provider := range []string{"sampling", "plugin"} {
		for _, timed := range []bool{false, true} {
			name := provider + "/sample-timeout"
			if timed {
				name = provider + "/model-timeout"
			}
			t.Run(name, func(t *testing.T) {
				s, broker := samplingGenerateServer(t)
				pol := samplingGeneratePolicy()
				if timed {
					pol.ModelTimeout = time.Hour
				} else {
					pol.ModelTimeout = 0
					pol.PromptSampleTimeout = time.Hour
				}
				ctx, cancel := context.WithCancel(withPolicy(context.Background(), pol))
				defer cancel()
				errc := make(chan error, 1)
				go func() {
					_, err := s.scriptAnswerer("expiry-session", provider)(ctx,
						model.Request{Messages: []model.Message{{Role: "user", Content: "hello"}}})
					errc <- err
				}()
				q := awaitPending(t, broker, "expiry-session")
				if err := broker.Respond(elicit.Answer{ID: q.ID, Action: elicit.Cancel, By: "expiry"}); err != nil {
					t.Fatal(err)
				}
				want := model.ErrUnavailable
				if timed {
					want = context.DeadlineExceeded
				}
				select {
				case err := <-errc:
					if !errors.Is(err, want) {
						t.Fatalf("expiry error = %v, want %v", err, want)
					}
				case <-time.After(5 * time.Second):
					t.Fatal("answerer did not return after expiry")
				}
			})
		}
	}
}

func TestScriptGeneratePluginLoopGuard(t *testing.T) {
	s, broker := samplingGenerateServer(t)
	fn := s.scriptPluginSampler("plugin-session-loop")
	if fn == nil {
		t.Fatal("scriptPluginSampler = nil with a broker installed")
	}
	req := model.Request{Messages: []model.Message{{Role: "user", Content: "hi"}}}
	if _, err := fn(markScriptGenerateAnswer(context.Background()), req); !errors.Is(err, model.ErrUnavailable) {
		t.Fatalf("recursive plugin call err = %v, want ErrUnavailable", err)
	}
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
		t.Fatalf("pending after recursive plugin call = %d (err %v), want none", len(pending), err)
	}
}

func TestScriptGeneratePluginIsNotAnImplicitFallback(t *testing.T) {
	s, broker := samplingGenerateServer(t)
	const missingKey = "MCPX_27368_MISSING_API_KEY"
	t.Setenv(missingKey, "")
	openAIPolicy := func() ConsumerPolicy {
		p := generatePolicy()
		p.ModelProvider = "openai"
		return p
	}
	pluginProfilePolicy := func() ConsumerPolicy {
		p := pluginGeneratePolicy()
		p.ModelProfiles = `{"direct":{"models":["openai/gpt-5"]}}`
		p.ModelProviders = `{"openai":{"apiKeyEnv":"` + missingKey + `"}}`
		return p
	}
	tests := []struct {
		name   string
		policy ConsumerPolicy
		model  string
	}{
		{name: "none", policy: func() ConsumerPolicy { p := generatePolicy(); p.ModelProvider = "none"; return p }()},
		{name: "auto", policy: func() ConsumerPolicy { p := generatePolicy(); p.ModelProvider = "auto"; return p }()},
		{name: "direct-provider", policy: openAIPolicy(), model: "anthropic/claude-sonnet"},
		{name: "profile-selects-direct-provider", policy: pluginProfilePolicy(), model: "direct"},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			body, err := json.Marshal(map[string]string{"prompt": "hello", "model": tc.model})
			if err != nil {
				t.Fatal(err)
			}
			res := s.scriptGenerateFor(withPolicy(context.Background(), tc.policy), body, "no-plugin-fallback-"+tc.name)
			if res.OK {
				t.Fatalf("generate result = %+v, want non-plugin selection not to reach the plugin answerer", res)
			}
			if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
				t.Fatalf("pending = %d (err %v), want no implicit plugin question", len(pending), err)
			}
		})
	}
}

func TestScriptGeneratePluginUnavailableWithoutBroker(t *testing.T) {
	s := &Server{}
	ctx := withPolicy(context.Background(), pluginGeneratePolicy())
	res := s.scriptGenerateFor(ctx, []byte(`{"prompt":"hello"}`), "plugin-session-no-broker")
	if res.OK || res.ErrorKind != "unavailable" {
		t.Fatalf("generate result = %+v, want unavailable without a broker", res)
	}
}

func TestScriptGeneratePluginCancellationSettlesQuestion(t *testing.T) {
	s, broker := samplingGenerateServer(t)
	ctx, cancel := context.WithCancel(withPolicy(context.Background(), pluginGeneratePolicy()))
	defer cancel()
	resultc := make(chan generateHTTPResult, 1)
	go func() {
		result, status, err := generateViaHTTP(s, ctx, `{"prompt":"hello"}`, "plugin-session-cancel", "plugin-run-cancel")
		resultc <- generateHTTPResult{result: result, status: status, err: err}
	}()

	q := awaitPending(t, broker, "plugin-session-cancel")
	cancel()
	select {
	case res := <-resultc:
		if res.err != nil || res.status != http.StatusOK {
			t.Fatalf("generate transport = status %d, err %v; want HTTP 200 result", res.status, res.err)
		}
		if res.result.OK || res.result.ErrorKind != "timeout" {
			t.Fatalf("generate result = %+v, want timeout on caller cancellation", res.result)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("scriptGenerate did not return after cancellation")
	}
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
		t.Fatalf("pending after cancellation = %d (err %v), want none", len(pending), err)
	}
	ans, ok, err := broker.Lookup(q.ID)
	if err != nil || !ok {
		t.Fatalf("lookup = %+v, %v, %v; want settled cancellation", ans, ok, err)
	}
	if ans.Action != elicit.Cancel {
		t.Fatalf("settled action = %v, want cancel", ans.Action)
	}
}

func TestScriptGenerateAutoNeverInstallsSampling(t *testing.T) {
	// Acceptance: sampling is not an automatic fallback for auto (or
	// none, or direct selection). With a live broker and nothing else
	// configured, auto resolves to no provider and opens no question.
	s, broker := samplingGenerateServer(t)
	pol := generatePolicy()
	pol.ModelProvider = "auto"
	ctx := withPolicy(context.Background(), pol)
	res := s.scriptGenerateFor(ctx, []byte(`{"prompt":"hello"}`), "sess-3")
	if res.OK || res.ErrorKind != "unavailable" {
		t.Fatalf("res = %+v, want ok=false kind=unavailable", res)
	}
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
		t.Errorf("pending = %v (err %v), want no sampling question opened", len(pending), err)
	}
}

func TestScriptSamplerLoopGuards(t *testing.T) {
	s, broker := samplingGenerateServer(t)
	fn := s.scriptSampler("sess-4")
	if fn == nil {
		t.Fatal("scriptSampler = nil with a broker installed")
	}
	req := model.Request{Messages: []model.Message{{Role: "user", Content: "hi"}}}

	// Recursion: a context already inside a script-sampling answer
	// refuses to open another question.
	if _, err := fn(markScriptGenerateAnswer(context.Background()), req); !errors.Is(err, model.ErrUnavailable) {
		t.Fatalf("recursive call err = %v, want ErrUnavailable", err)
	}

	// Single flight: while one question for this caller is open, a
	// second call refuses instead of stacking a question.
	ctx, cancel := context.WithCancel(withRun(withPolicy(context.Background(), samplingGeneratePolicy()), "run-4"))
	defer cancel()
	errc := make(chan error, 1)
	go func() {
		_, err := fn(ctx, req)
		errc <- err
	}()
	awaitPending(t, broker, "sess-4")
	if _, err := fn(ctx, req); !errors.Is(err, model.ErrUnavailable) {
		t.Fatalf("concurrent call err = %v, want ErrUnavailable", err)
	}
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 1 {
		t.Fatalf("pending = %v (err %v), want the one in-flight question only", len(pending), err)
	}
	cancel()
	if err := <-errc; err == nil {
		t.Fatal("the in-flight call returned no error after cancellation")
	}
	// The cancelled call settled its question and freed the slot.
	if pending, err := broker.Pending(elicit.Filter{}); err != nil || len(pending) != 0 {
		t.Errorf("pending after cancellation = %v (err %v), want none", len(pending), err)
	}
}
