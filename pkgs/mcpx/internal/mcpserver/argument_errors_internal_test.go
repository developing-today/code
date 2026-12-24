package mcpserver

import (
	"context"
	"encoding/json"
	"fmt"
	"strings"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/mcpspec"
)

// refusedArguments is what the client's validator returns when a tool's
// arguments fail its inputSchema: an error that carries -32602.
type refusedArguments struct{}

func (refusedArguments) Error() string {
	return `Invalid params: tool "create": $: missing property 'title'`
}

func (refusedArguments) RPCCode() int { return codeInvalidParams }

// Arguments that fail a tool's inputSchema are an isError result from
// 2025-11-25 (SEP-1303) and the protocol error -32602 before it. It holds for
// every revision served, on the direct path and on the ask path. An unknown
// tool is a protocol error in all of them.
//
// Oracle: https://modelcontextprotocol.io/specification/2026-07-28/schema#invalidparamserror
func TestRefusedArgumentsAreAResultFrom20251125(t *testing.T) {
	const firstAsResult = "2025-11-25"
	srv := New(nil, "mcpx", "test").WithExtras([]Extra{{
		Tool: Tool{Name: "create", InputSchema: json.RawMessage(`{"type":"object"}`)},
		Call: func(context.Context, json.RawMessage) (string, error) {
			return "", fmt.Errorf("demo.create: %w", refusedArguments{})
		},
	}})

	sawResult, sawProtocol := false, false
	for _, rev := range mcpspec.Revisions() {
		peer := Peer{Version: rev, Modern: Modern(rev)}
		call := func(name string) request {
			params, err := json.Marshal(map[string]any{"name": name, "arguments": map[string]any{}})
			if err != nil {
				t.Fatal(err)
			}
			return request{JSONRPC: "2.0", ID: json.RawMessage(`1`), Method: "tools/call", Params: params}
		}
		conn := func() *Conn {
			c := srv.newConn("", nil)
			c.version = rev
			return c
		}
		direct := func(name string) *response {
			req := call(name)
			if peer.Modern {
				var p map[string]any
				if err := json.Unmarshal(req.Params, &p); err != nil {
					t.Fatal(err)
				}
				p["_meta"] = map[string]any{
					"io.modelcontextprotocol/protocolVersion":    rev,
					"io.modelcontextprotocol/clientCapabilities": map[string]any{},
				}
				req.Params, _ = json.Marshal(p)
			}
			return srv.handle(context.Background(), conn(), req)
		}
		asked := finishedAsk(call("create"), Outcome{
			IsError: true, Text: refusedArguments{}.Error(),
			Err: fmt.Errorf("%w: %w", ErrInvalidParams, refusedArguments{}),
		}, peer, true)

		for path, got := range map[string]*response{"direct": direct("create"), "ask": asked} {
			if rev < firstAsResult {
				sawProtocol = true
				if got.Error == nil || got.Error.Code != codeInvalidParams {
					t.Errorf("%s, %s: want the protocol error -32602, got %+v", rev, path, got)
				}
				continue
			}
			sawResult = true
			if got.Error != nil {
				t.Errorf("%s, %s: want an isError result, got the protocol error %+v", rev, path, got.Error)
				continue
			}
			b, err := json.Marshal(got.Result)
			if err != nil {
				t.Fatal(err)
			}
			if !strings.Contains(string(b), `"isError":true`) || !strings.Contains(string(b), "missing property 'title'") {
				t.Errorf("%s, %s: the result must say it failed and why: %s", rev, path, b)
			}
		}

		if got := direct("no_such_tool"); got.Error == nil || got.Error.Code != codeInvalidParams {
			t.Errorf("%s: an unknown tool must stay the protocol error -32602, got %+v", rev, got)
		}
	}
	if !sawResult || !sawProtocol {
		t.Fatal("the served revisions no longer cover both sides of the change")
	}
}
