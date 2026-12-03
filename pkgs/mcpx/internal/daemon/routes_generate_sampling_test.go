package daemon

import (
	"context"
	"encoding/json"
	"errors"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/elicit"
	"github.com/developing-today/code/pkgs/mcpx/internal/model"
)

// Script-side generate over sampling (#1925 slice 2): the named e2e
// test's oracle is the sampling request observed at the broker, the
// resolved answer in the generate result, and the cancellation
// cleanup. The remaining tests pin the contract's edges: sampling is
// explicit-only, and the answer path cannot recurse or stack.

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
	if _, err := fn(markScriptSampling(context.Background()), req); !errors.Is(err, model.ErrUnavailable) {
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
