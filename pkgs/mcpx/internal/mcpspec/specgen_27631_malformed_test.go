package mcpspec

// Spec-gen conformance vectors for #27631 (parent epic #27622), Series 2
// of 3: HTTP API & SSE frame malformed-input rejection fixture table
// (docs/http-api.md; the frames below are the ones that arrive over the
// HTTP/SSE transports and the /mcp surface the same listeners mount).
//
// Oracle: the JSON-RPC framing rules every revision shares, plus the
// revision rows of docs/compare/matrix-revisions.md where a verdict
// differs by revision. The SSE half of the series -- the wire framing
// itself -- is tabled in internal/mcpclient's specgen_27631_sse_test.go,
// against the parser that reads those streams.
//
// Every case runs against all five revisions: a malformed frame must be
// rejected in the revision it claims, not just in the newest one, and the
// two recorded leniencies at the bottom must stay visible rather than
// quietly tighten or loosen.

import (
	"strings"
	"testing"
)

func TestSpecGen27631MalformedFramesAcrossRevisions(t *testing.T) {
	cases := []struct {
		name  string
		frame string
		// want is a substring of the rejection; "" means the frame is
		// accepted (a recorded leniency, see the case comment).
		want string
	}{
		{"empty body", ``, "invalid JSON"},
		{"not json at all", `not json`, "invalid JSON"},
		{"truncated object", `{"jsonrpc":"2.0","id":1`, "invalid JSON"},
		{"scalar frame", `42`, "frame is not a JSON object"},
		{"null frame", `null`, "frame is not a JSON object"},
		// Batching is defined only in 2025-03-26 (matrix-revisions.md),
		// but mcpspec judges single frames: a batch is not a JSON object
		// in any revision, 2025-03-26 included (see validateMessage).
		{"batch array", `[{"jsonrpc":"2.0","id":1,"method":"ping"}]`, "frame is not a JSON object"},
		{"missing jsonrpc", `{"id":1,"method":"ping"}`, "jsonrpc"},
		{"wrong jsonrpc version", `{"jsonrpc":"1.0","id":1,"method":"ping"}`, `"2.0"`},
		// A non-string method matches no request, notification or
		// response shape; the validator's complaint names a missing
		// result rather than the method, so only rejection is asserted.
		{"method not a string", `{"jsonrpc":"2.0","id":1,"method":5}`, "\x00any"},
		{"params is an array", `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":[]}`, "$.params"},
		{"float request id", `{"jsonrpc":"2.0","id":1.5,"method":"ping"}`, "$.id"},
		{"unknown method", `{"jsonrpc":"2.0","id":1,"method":"nope/nope"}`, "$.method"},
		// Recorded leniency: a frame carrying both result and error is a
		// JSON-RPC violation, but no revision's schema discriminates the
		// envelope that far, so the validator accepts it in all five.
		// Asserted as accepted so a future schema refresh that starts
		// rejecting it is a noticed change, not a silent one.
		{"both result and error", `{"jsonrpc":"2.0","id":1,"result":{},"error":{"code":-32600,"message":"x"}}`, ""},
	}
	for _, c := range cases {
		for _, rev := range Revisions() {
			t.Run(c.name+"/"+rev, func(t *testing.T) {
				err := ValidateClientMessage(rev, []byte(c.frame))
				if c.want == "" {
					if err != nil {
						t.Fatalf("frame accepted before, now rejected: %v", err)
					}
					return
				}
				if err == nil {
					t.Fatalf("frame validated in %s; want rejection containing %q", rev, c.want)
				}
				if c.want != "\x00any" && !strings.Contains(err.Error(), c.want) {
					t.Fatalf("rejection = %q; want it to contain %q", err, c.want)
				}
			})
		}
	}
}

// The same malformed shapes from the server's side of the wire: a result
// that answers nothing, and an error object with no code, are rejected in
// every revision (the error-code row of matrix-revisions.md is part of
// every revision's framing).
func TestSpecGen27631MalformedServerFramesAcrossRevisions(t *testing.T) {
	cases := []struct {
		name, frame, method, want string
	}{
		{"error without code", `{"jsonrpc":"2.0","id":1,"error":{"message":"x"}}`, "", "code"},
		{"error code not a number", `{"jsonrpc":"2.0","id":1,"error":{"code":"-32600","message":"x"}}`, "", "$.error.code"},
		// In 2026-07-28 the same frame fails earlier, on the missing
		// resultType every modern result must carry.
		{"result for unknown method", `{"jsonrpc":"2.0","id":1,"result":{}}`, "nope/nope", "nope/nope|resultType"},
	}
	for _, c := range cases {
		for _, rev := range Revisions() {
			t.Run(c.name+"/"+rev, func(t *testing.T) {
				err := ValidateServerMessage(rev, []byte(c.frame), c.method)
				ok := false
				for _, want := range strings.Split(c.want, "|") {
					if err != nil && strings.Contains(err.Error(), want) {
						ok = true
					}
				}
				if !ok {
					t.Fatalf("%s: err = %v; want rejection containing %q", rev, err, c.want)
				}
			})
		}
	}
}
