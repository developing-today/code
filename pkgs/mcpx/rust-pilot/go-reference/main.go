// Command go-reference runs mcpx's production MCP server with a deterministic
// HTTP upstream. It is the Go comparison side of the pilot, not a daemon.
package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpserver"
)

type pilotPolicy struct {
	Clients map[string][]string `json:"clients"`
}

type backend struct {
	upstreams map[string]string
	clients   map[string]map[string]bool
	http      *http.Client
}

func main() {
	if len(os.Args) != 1 {
		fatal(errors.New("go-reference accepts no command-line arguments"))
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
	upstreams := map[string]string{}
	for _, name := range []string{"stub", "alpha", "beta"} {
		server := cfg.MCPServers[name]
		if server == nil || server.URL == "" {
			fatal(fmt.Errorf("pilot config is missing mcpServers.%s.url", name))
		}
		upstreams[name] = server.URL
	}
	b := &backend{upstreams: upstreams, clients: map[string]map[string]bool{}, http: &http.Client{Timeout: 30 * time.Second, Transport: &http.Transport{MaxIdleConns: 64, MaxIdleConnsPerHost: 64, MaxConnsPerHost: 64}}}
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

	mux := http.NewServeMux()
	mux.HandleFunc("GET /_pilot/health", func(w http.ResponseWriter, _ *http.Request) { w.WriteHeader(http.StatusNoContent) })
	mux.HandleFunc("GET /_pilot/contract", func(w http.ResponseWriter, _ *http.Request) {
		contract := map[string]any{}
		for key, method := range map[string]string{"initialize": "initialize", "tools": "tools/list", "resources": "resources/list", "prompts": "prompts/list"} {
			params := map[string]any{}
			if method == "initialize" {
				params = map[string]any{"protocolVersion": "2026-07-28", "capabilities": map[string]any{}, "clientInfo": map[string]any{"name": "rust-pilot-replay", "version": "1"}}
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

func (b *backend) request(ctx context.Context, upstream, method string, params any) (json.RawMessage, error) {
	body, err := json.Marshal(map[string]any{"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
	if err != nil {
		return nil, err
	}
	url := b.upstreams[upstream]
	if url == "" {
		return nil, errors.New("unknown stub upstream")
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, url, bytes.NewReader(body))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Accept", "application/json, text/event-stream")
	resp, err := b.http.Do(req)
	if err != nil {
		return nil, errors.New("stub upstream request failed")
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, fmt.Errorf("stub upstream status %d", resp.StatusCode)
	}
	data, err := io.ReadAll(resp.Body)
	if err != nil {
		return nil, errors.New("stub upstream response failed")
	}
	var envelope struct {
		Result json.RawMessage `json:"result"`
		Error  json.RawMessage `json:"error"`
	}
	if err := json.Unmarshal(data, &envelope); err != nil {
		return nil, errors.New("invalid stub JSON-RPC")
	}
	if len(envelope.Error) > 0 {
		return nil, errors.New("stub upstream RPC error")
	}
	return envelope.Result, nil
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
		result, err := b.request(ctx, "stub", "tools/call", map[string]any{"name": args.Tool, "arguments": json.RawMessage(args.Arguments)})
		return string(result), err
	}
	var left, right json.RawMessage
	var leftErr, rightErr error
	done := make(chan struct{}, 2)
	go func() {
		left, leftErr = b.request(ctx, "alpha", "tools/call", map[string]any{"name": "alpha", "arguments": json.RawMessage(args.Arguments)})
		done <- struct{}{}
	}()
	go func() {
		right, rightErr = b.request(ctx, "beta", "tools/call", map[string]any{"name": "beta", "arguments": json.RawMessage(args.Arguments)})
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
	result, err := b.request(ctx, "stub", "resources/read", map[string]any{"uri": uri})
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
	result, err := b.request(ctx, "stub", "prompts/get", map[string]any{"name": name, "arguments": args})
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
