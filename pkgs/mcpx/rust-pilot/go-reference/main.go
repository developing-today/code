// Command go-reference runs mcpx's production MCP server with a deterministic
// mixed HTTP/stdio upstreams. It is the Go comparison side of the pilot, not a daemon.
package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"os"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpserver"
	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
)

type pilotPolicy struct {
	Clients map[string][]string `json:"clients"`
}

type backend struct {
	pools   map[string]*pool.Pool
	scopes  map[string]config.ResolvedScope
	clients map[string]map[string]bool
}

func main() {
	// Strict whole-argv validation precedes config IO or upstream startup.
	transport := "http"
	if len(os.Args) == 3 && os.Args[1] == "--transport" {
		transport = os.Args[2]
	} else if len(os.Args) != 1 {
		fatal(errors.New("usage: go-reference [--transport http|stdio|mixed]"))
	}
	if transport != "http" && transport != "stdio" && transport != "mixed" {
		fatal(errors.New("--transport must be http, stdio or mixed"))
	}
	path := os.Getenv("MCPX_PILOT_CONFIG")
	addr := os.Getenv("MCPX_PILOT_ADDR")
	if path == "" || addr == "" {
		fatal(errors.New("MCPX_PILOT_CONFIG and MCPX_PILOT_ADDR are required"))
	}
	data, err := os.ReadFile(path)
	if err != nil {
		fatal(err)
	}
	cfg, err := config.Load(path)
	if err != nil {
		fatal(err)
	}
	var policy struct {
		Pilot pilotPolicy `json:"pilot"`
	}
	if err := json.Unmarshal(data, &policy); err != nil {
		fatal(err)
	}
	pool.Version = "rust-pilot"
	workingDir, _ := os.Getwd()
	upstreams := map[string]*pool.Pool{}
	scopes := map[string]config.ResolvedScope{}
	for _, name := range []string{"stub", "alpha", "beta"} {
		if cfg.MCPServers[name] == nil {
			fatal(fmt.Errorf("pilot config is missing mcpServers.%s", name))
		}
		resolved, err := cfg.Resolve(name)
		if err != nil {
			fatal(err)
		}
		upstreams[name] = pool.New(resolved)
		scopes[name] = resolved.Scope.Resolve(config.CallContext{Cwd: workingDir, PID: os.Getpid(), CallID: "rust-pilot"})
	}
	b := &backend{pools: upstreams, scopes: scopes, clients: map[string]map[string]bool{}}
	for _, upstream := range b.pools {
		defer upstream.Close()
	}
	for client, names := range policy.Pilot.Clients {
		b.clients[client] = map[string]bool{}
		for _, name := range names {
			b.clients[client][name] = true
		}
	}
	if len(b.clients) == 0 {
		fatal(errors.New("pilot config requires upstreams and client policies"))
	}

	srv := mcpserver.New(b, "mcpx", "rust-pilot")
	srv.ExtrasOnly = true
	srv.OwnInstructions = "single aggregation/proxy pilot"
	srv = srv.WithExtras([]mcpserver.Extra{{
		Tool: mcpserver.Tool{
			Name:        "mcpx_call",
			Description: "Call one tool on one server through the aggregation pilot.",
			InputSchema: json.RawMessage(`{"type":"object","properties":{"namespace":{"type":"string"},"tool":{"type":"string"},"arguments":{"type":"object"}},"required":["namespace","tool"],"additionalProperties":false}`),
		},
		Call: b.callExtra,
	}})

	if transport == "stdio" {
		if err := srv.ServeStdio(context.Background(), os.Stdin, os.Stdout); err != nil {
			fatal(err)
		}
		return
	}
	if transport == "mixed" {
		go func() {
			if err := srv.ServeStdio(context.Background(), os.Stdin, os.Stdout); err != nil {
				fatal(err)
			}
		}()
	}
	mux := http.NewServeMux()
	mux.HandleFunc("GET /_pilot/health", func(w http.ResponseWriter, _ *http.Request) { w.WriteHeader(http.StatusNoContent) })
	mux.HandleFunc("GET /_pilot/contract", func(w http.ResponseWriter, _ *http.Request) {
		contract := map[string]any{}
		for key, method := range map[string]string{"initialize": "initialize", "tools": "tools/list", "resources": "resources/list", "prompts": "prompts/list"} {
			params := map[string]any{}
			if method == "initialize" {
				params = map[string]any{"protocolVersion": "2026-07-28", "capabilities": map[string]any{}, "clientInfo": map[string]any{"name": "rust-pilot-replay", "version": "1"}}
			} else {
				// The replay compares modern (2026-07-28) requests, so the
				// contract snapshot must be captured from the same era.
				// A legacy snapshot would carry a different result shape
				// (no _meta/serverInfo, resultType, ttlMs or cacheScope)
				// and every list would mismatch.
				params = map[string]any{"_meta": map[string]any{
					"io.modelcontextprotocol/protocolVersion":       "2026-07-28",
					"io.modelcontextprotocol/clientCapabilities":    map[string]any{},
				}}
			}
			resp := srv.Handle(context.Background(), mcpserver.Request(1, method, params))
			encoded, err := json.Marshal(resp)
			if err != nil {
				http.Error(w, "contract encoding failed", http.StatusInternalServerError)
				return
			}
			var value map[string]any
			if err := json.Unmarshal(encoded, &value); err != nil {
				http.Error(w, "contract decoding failed", http.StatusInternalServerError)
				return
			}
			contract[key] = value
		}
		writeJSON(w, http.StatusOK, contract)
	})
	mux.Handle("/mcp", srv)
	server := &http.Server{Addr: addr, Handler: mux, ReadHeaderTimeout: 5 * time.Second, IdleTimeout: 2 * time.Minute}
	fmt.Fprintln(os.Stderr, "go-reference ready")
	if err := server.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
		fatal(err)
	}
}

func (b *backend) allowed(ctx context.Context, operation string) bool {
	client := mcpserver.IdentityFrom(ctx).Key
	return b.allowedClient(client, operation)
}

func (b *backend) allowedClient(client, operation string) bool {
	return b.clients[client][operation]
}

func (b *backend) upstreamCall(ctx context.Context, upstream, method string, params map[string]any) (json.RawMessage, error) {
	p := b.pools[upstream]
	if p == nil {
		return nil, errors.New("unknown stub upstream")
	}
	rs := b.scopes[upstream]
	switch method {
	case "tools/call":
		return p.Call(ctx, rs, params["name"].(string), params["arguments"])
	case "resources/read":
		return p.ReadResource(ctx, rs, params["uri"].(string))
	case "prompts/get":
		arguments, _ := params["arguments"].(map[string]string)
		return p.GetPrompt(ctx, rs, params["name"].(string), arguments)
	default:
		return nil, errors.New("unsupported pilot upstream request")
	}
}

func (b *backend) callExtra(ctx context.Context, raw json.RawMessage) (string, error) {
	var args struct {
		Namespace string          `json:"namespace"`
		Tool      string          `json:"tool"`
		Arguments json.RawMessage `json:"arguments"`
	}
	if err := json.Unmarshal(raw, &args); err != nil {
		return "", err
	}
	if args.Namespace != "stub" || args.Tool == "" {
		return "", errors.New("namespace and tool are required")
	}
	if !b.allowed(ctx, args.Tool) {
		return "", fmt.Errorf("policy denied %q", args.Tool)
	}
	if len(args.Arguments) == 0 {
		args.Arguments = json.RawMessage(`{}`)
	}
	if args.Tool != "fanout" {
		var arguments map[string]any
		if err := json.Unmarshal(args.Arguments, &arguments); err != nil {
			return "", err
		}
		result, err := b.upstreamCall(ctx, "stub", "tools/call", map[string]any{"name": args.Tool, "arguments": arguments})
		return string(result), err
	}
	var left, right json.RawMessage
	var leftErr, rightErr error
	done := make(chan struct{}, 2)
	var arguments map[string]any
	if err := json.Unmarshal(args.Arguments, &arguments); err != nil {
		return "", err
	}
	go func() {
		left, leftErr = b.upstreamCall(ctx, "alpha", "tools/call", map[string]any{"name": "alpha", "arguments": arguments})
		done <- struct{}{}
	}()
	go func() {
		right, rightErr = b.upstreamCall(ctx, "beta", "tools/call", map[string]any{"name": "beta", "arguments": arguments})
		done <- struct{}{}
	}()
	<-done
	<-done
	if leftErr != nil || rightErr != nil {
		return "", errors.New("fanout upstream failed")
	}
	joined, err := json.Marshal(map[string]json.RawMessage{"alpha": left, "beta": right})
	if err != nil {
		return "", errors.New("fanout aggregate failed")
	}
	result, err := json.Marshal(map[string]any{"content": []any{map[string]any{"type": "text", "text": string(joined)}}})
	return string(result), err
}

func (b *backend) Namespaces(context.Context) (string, error)           { return "stub 3 tools", nil }
func (b *backend) Catalog(context.Context, int, string) (string, error) { return "", nil }
func (b *backend) Types(context.Context, []string) (string, error)      { return "", nil }
func (b *backend) Search(context.Context, string, int) (string, error)  { return "", nil }
func (b *backend) Call(ctx context.Context, ns, tool string, args json.RawMessage) (string, error) {
	wrapped, _ := json.Marshal(map[string]any{"namespace": ns, "tool": tool, "arguments": json.RawMessage(args)})
	return b.callExtra(ctx, wrapped)
}
func (b *backend) Exec(context.Context, string, int) (string, error)                { return "", nil }
func (b *backend) Log(context.Context, string, string, string, int) (string, error) { return "", nil }
func (b *backend) Stats(context.Context, string) (string, error)                    { return "{}", nil }
func (b *backend) Status(context.Context) (string, error)                           { return "{}", nil }
func (b *backend) RegistrySearch(context.Context, string, int) (string, error)      { return "", nil }
func (b *backend) Resources(context.Context) ([]mcpserver.ResourceRef, error) {
	return []mcpserver.ResourceRef{{URI: "stub://doc/1", Name: "doc", MimeType: "text/plain"}}, nil
}
func (b *backend) Prompts(context.Context) ([]mcpserver.PromptRef, error) {
	return []mcpserver.PromptRef{{Name: "summary", Arguments: []mcpserver.PromptArg{{Name: "topic", Required: true}}}}, nil
}
func (b *backend) ReadResource(ctx context.Context, uri string) ([]mcpserver.ResourceContents, error) {
	if !b.allowed(ctx, "resource") {
		return nil, errors.New("policy denied resource")
	}
	result, err := b.upstreamCall(ctx, "stub", "resources/read", map[string]any{"uri": uri})
	if err != nil {
		return nil, err
	}
	var decoded struct {
		Contents []mcpserver.ResourceContents `json:"contents"`
	}
	if err := json.Unmarshal(result, &decoded); err != nil {
		return nil, errors.New("invalid resource result")
	}
	return decoded.Contents, nil
}
func (b *backend) GetPrompt(ctx context.Context, name string, args map[string]string) (string, error) {
	if !b.allowed(ctx, "prompt") {
		return "", errors.New("policy denied prompt")
	}
	result, err := b.upstreamCall(ctx, "stub", "prompts/get", map[string]any{"name": name, "arguments": args})
	if err != nil {
		return "", err
	}
	return string(result), nil
}
func (b *backend) Complete(context.Context, json.RawMessage) (mcpserver.Completion, error) {
	return mcpserver.Completion{}, nil
}
func (b *backend) ResourceTemplates(context.Context) ([]mcpserver.ResourceRef, error) {
	return []mcpserver.ResourceRef{}, nil
}

func writeJSON(w http.ResponseWriter, status int, value any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(value)
}
func fatal(err error) { fmt.Fprintln(os.Stderr, err); os.Exit(1) }
