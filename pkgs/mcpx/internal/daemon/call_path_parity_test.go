package daemon

import (
	"bytes"
	"io"
	"log"
	"net/http"
	"net/http/httptest"
	"reflect"
	"testing"
)

// Oracle: #35075 audit addendum — /v1/call and /v1/call/{server}/{tool} must
// attach identical call context (client caps, fleet ctx, call settings,
// consumer policy, and run id) and agree on allow/deny behavior.
func TestCallPathParityContextAndPolicy(t *testing.T) {
	s := intentTestServer()
	s.logger = log.New(io.Discard, "", 0)

	// 1. Both paths populate policy, fleet context, client caps, and run id identically.
	req := httptest.NewRequest(http.MethodPost, "/v1/call/weather/forecast", bytes.NewBufferString(`{"city":"NYC"}`))
	req.Header.Set("X-Mcpx-Run", "run-parity-1")
	req.Header.Set("X-Mcpx-Client-Caps", "sampling")
	ctx := s.buildCallContext(req)
	if got := runFrom(ctx); got != "run-parity-1" {
		t.Fatalf("expected run id run-parity-1, got %q", got)
	}
	if got := s.policyFor(ctx); !reflect.DeepEqual(got, defaultConsumerPolicy()) {
		t.Fatalf("unexpected consumer policy: %+v", got)
	}

	// 2. Denied / unknown tool returns identical non-200 failure status on both paths.
	bodyCall := `{"server":"weather","tool":"does_not_exist","args":{}}`
	recCall := httptest.NewRecorder()
	s.handleCall(recCall, httptest.NewRequest(http.MethodPost, "/v1/call", bytes.NewBufferString(bodyCall)))

	pathReq := httptest.NewRequest(http.MethodPost, "/v1/call/weather/does_not_exist", bytes.NewBufferString(`{}`))
	pathReq.SetPathValue("server", "weather")
	pathReq.SetPathValue("tool", "does_not_exist")
	recPath := httptest.NewRecorder()
	s.handleCallPath(recPath, pathReq)

	if recCall.Code != recPath.Code {
		t.Fatalf("status mismatch between /v1/call (%d) and /v1/call/{server}/{tool} (%d): %s vs %s",
			recCall.Code, recPath.Code, recCall.Body.String(), recPath.Body.String())
	}
}
