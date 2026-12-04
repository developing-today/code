package daemon

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/model"
)

// Script-side generate (#1925): the daemon half of the contract in
// docs/script-generate.md. A script calls the generated client's
// generate() global; the client POSTs the options here; this handler
// resolves the daemon's model layer and makes one one-shot
// generation. The plugin answerer is never installed for script
// calls. The sampling answerer is installed only for an explicit
// model.provider=sampling, scoped to the calling script's own
// session under the capability, cancellation and loop contract of
// generate_sampling.go (#1925 slice 2); auto, profile and direct
// selection never install it as a fallback. Local and daemon
// execution alike reach this handler; no launcher makes direct
// provider calls.
//
// A model-side outcome is a value, never an HTTP error (contract
// section 6): the handler answers 200 with the discriminated result
// for every well-formed request, so a script branches on the result
// instead of wrapping the call in try/catch.

// generateErrorKind is the contract section 6 taxonomy.
type generateErrorKind string

const (
	generateUnavailable generateErrorKind = "unavailable"
	generateTimeout     generateErrorKind = "timeout"
	generateRejected    generateErrorKind = "rejected"
	generateProvider    generateErrorKind = "provider"
)

// generateResult is the wire shape of the contract's GenerateResult.
type generateResult struct {
	OK        bool   `json:"ok"`
	Text      string `json:"text,omitempty"`
	Model     string `json:"model,omitempty"`
	Provider  string `json:"provider,omitempty"`
	Error     string `json:"error,omitempty"`
	ErrorKind string `json:"errorKind,omitempty"`
}

func generateFailure(kind generateErrorKind, format string, args ...any) generateResult {
	return generateResult{OK: false, Error: fmt.Sprintf(format, args...), ErrorKind: string(kind)}
}

// scriptGenerateOptions is the contract section 4 options type, decoded
// strictly: unknown fields are rejected, never silently ignored, so a
// typo'd option cannot pass for a working one.
type scriptGenerateOptions struct {
	Prompt    *string         `json:"prompt"`
	System    *string         `json:"system"`
	Model     *string         `json:"model"`
	MaxTokens *int            `json:"maxTokens"`
	Stop      *[]string       `json:"stop"`
	Timeout   *string         `json:"timeout"`
	Schema    json.RawMessage `json:"schema"`
}

var scriptGenerateFields = map[string]bool{
	"prompt": true, "system": true, "model": true, "maxTokens": true,
	"stop": true, "timeout": true, "schema": true,
}

// parseScriptGenerateOptions validates the request body against
// contract sections 4 and 6. Every failure is a rejected result:
// nothing was sent anywhere.
func parseScriptGenerateOptions(body []byte) (scriptGenerateOptions, *generateResult) {
	reject := func(format string, args ...any) (scriptGenerateOptions, *generateResult) {
		r := generateFailure(generateRejected, format, args...)
		return scriptGenerateOptions{}, &r
	}
	var raw map[string]json.RawMessage
	if err := json.Unmarshal(body, &raw); err != nil {
		return reject("generate: options must be a JSON object: %v", err)
	}
	for field := range raw {
		if !scriptGenerateFields[field] {
			return reject("generate: unknown option %q", field)
		}
	}
	var opts scriptGenerateOptions
	if err := json.Unmarshal(body, &opts); err != nil {
		return reject("generate: invalid options: %v", err)
	}
	if opts.Prompt == nil {
		return reject("generate: prompt is required")
	}
	if strings.TrimSpace(*opts.Prompt) == "" {
		return reject("generate: prompt is empty")
	}
	if opts.Timeout != nil {
		d, err := time.ParseDuration(*opts.Timeout)
		if err != nil || d <= 0 {
			return reject("generate: timeout %q is not a positive duration", *opts.Timeout)
		}
	}
	if opts.Model != nil {
		if id := strings.TrimSpace(*opts.Model); id != "" {
			provider, bare := model.SplitModelID(id)
			if strings.HasPrefix(id, "/") || (provider != "" && bare == "") {
				return reject("generate: malformed model id %q", id)
			}
		}
	}
	if len(opts.Schema) > 0 && string(opts.Schema) != "null" {
		var schemaObj map[string]json.RawMessage
		if err := json.Unmarshal(opts.Schema, &schemaObj); err != nil {
			return reject("generate: schema must be a JSON object")
		}
	}
	return opts, nil
}

// scriptModelProvider resolves the model layer for a script call. The
// deliberate differences from modelLayer: PluginSampler is always
// left nil (no plugin answerer path exists for script calls), and
// Sampler is installed only when model.provider is sampling outright
// -- the caller-scoped scriptSampler of generate_sampling.go -- so
// sampling can answer an explicit selection but is never a fallback
// for auto, profile or direct-provider selection (contract section
// 3). A resolve failure means no configured backend could be
// attempted, which the contract classifies as unavailable; a nil
// provider is model.provider=none -- also unavailable, with the reason
// named so a misconfiguration is distinguishable from none configured.
func (s *Server) scriptModelProvider(ctx context.Context, session string) (model.Provider, *generateResult) {
	pol := s.policyFor(ctx)
	cfg := model.Config{
		Provider:             pol.ModelProvider,
		BaseURL:              pol.ModelBaseURL,
		APIKeyEnv:            pol.ModelAPIKeyEnv,
		ProviderSettingsJSON: pol.ModelProviders,
		ProfilesJSON:         pol.ModelProfiles,
		DefaultModel:         pol.ModelDefault,
		Timeout:              pol.ModelTimeout,
	}
	if strings.EqualFold(strings.TrimSpace(pol.ModelProvider), "sampling") {
		cfg.Sampler = s.scriptSampler(session)
	}
	prov, err := model.Resolve(cfg)
	if err != nil {
		r := generateFailure(generateUnavailable, "%v", err)
		return nil, &r
	}
	if prov == nil {
		r := generateFailure(generateUnavailable,
			"generate: no model provider is configured (model.provider is none)")
		return nil, &r
	}
	return prov, nil
}

// classifyGenerateError maps a provider failure onto the contract
// section 6 taxonomy. Provider-kind text is deliberately fixed-shape:
// backend errors can carry a raw provider response body, and failure
// text must not expose credentials or raw provider payloads. The 402
// text is the typed error's own, which carries neither.
func classifyGenerateError(ctx context.Context, err error) generateResult {
	var paymentRequired *model.PaymentRequiredError
	if errors.As(err, &paymentRequired) {
		return generateFailure(generateProvider, "%v", paymentRequired)
	}
	if errors.Is(err, context.DeadlineExceeded) || errors.Is(err, context.Canceled) || ctx.Err() != nil {
		return generateFailure(generateTimeout, "generate: the call deadline expired")
	}
	if errors.Is(err, model.ErrUnavailable) {
		return generateFailure(generateUnavailable, "%v", err)
	}
	if errors.Is(err, model.ErrWrongProvider) {
		return generateFailure(generateUnavailable, "%v", err)
	}
	return generateFailure(generateProvider, "generate: the model provider request failed")
}

// scriptGenerate is the whole operation, transport-free so tests drive
// it directly: validate, resolve, bound, call, classify. The session
// is the calling script's own session (the x-mcpx-session header),
// which scopes the sampling answerer to that caller; tests that do not
// exercise sampling pass none.
func (s *Server) scriptGenerate(ctx context.Context, body []byte) generateResult {
	return s.scriptGenerateFor(ctx, body, "")
}

func (s *Server) scriptGenerateFor(ctx context.Context, body []byte, session string) generateResult {
	opts, rejected := parseScriptGenerateOptions(body)
	if rejected != nil {
		return *rejected
	}
	prov, failure := s.scriptModelProvider(ctx, session)
	if failure != nil {
		return *failure
	}
	pol := s.policyFor(ctx)

	// Deadlines take the earliest of the remaining run deadline (the
	// parent ctx), a positive call timeout, and a positive
	// model.timeout (contract section 5). Nested WithTimeout composes
	// exactly that: neither a call nor a profile extends the deadline.
	callCtx := ctx
	cancels := []context.CancelFunc{}
	defer func() {
		for _, cancel := range cancels {
			cancel()
		}
	}()
	if opts.Timeout != nil {
		d, _ := time.ParseDuration(*opts.Timeout) // validated in parse
		var cancel context.CancelFunc
		callCtx, cancel = context.WithTimeout(callCtx, d)
		cancels = append(cancels, cancel)
	}
	if pol.ModelTimeout > 0 {
		var cancel context.CancelFunc
		callCtx, cancel = context.WithTimeout(callCtx, pol.ModelTimeout)
		cancels = append(cancels, cancel)
	}

	selection := ""
	if opts.Model != nil {
		selection = strings.TrimSpace(*opts.Model)
	}
	ask := 0
	if opts.MaxTokens != nil {
		ask = *opts.MaxTokens
	}
	messages := make([]model.Message, 0, 2)
	if opts.System != nil && *opts.System != "" {
		messages = append(messages, model.Message{Role: "system", Content: *opts.System})
	}
	messages = append(messages, model.Message{Role: "user", Content: *opts.Prompt})
	req := model.Request{
		Model:     selection,
		Messages:  messages,
		MaxTokens: modelMaxTokens(ask, pol.ModelBudget),
	}
	if opts.Stop != nil {
		req.Stop = *opts.Stop
	}
	if len(opts.Schema) > 0 && string(opts.Schema) != "null" {
		req.Schema = opts.Schema
	}

	resp, err := prov.Generate(callCtx, req)
	if err != nil {
		return classifyGenerateError(callCtx, err)
	}
	if strings.TrimSpace(resp.Text) == "" {
		return generateFailure(generateProvider, "generate: the provider returned empty output")
	}
	if resp.Model == "" {
		named := selection
		if named == "" {
			named = pol.ModelDefault
		}
		resp.Model = model.ModelID(named)
	}
	if resp.Provider == "" {
		resp.Provider = prov.Name()
	}
	return generateResult{OK: true, Text: resp.Text, Model: resp.Model, Provider: resp.Provider}
}

func (s *Server) handleGenerate(w http.ResponseWriter, r *http.Request) {
	limit := defaults.HTTPCallBodyLimit
	if s.set != nil {
		limit = s.set.Bytes("http.callBodyLimit")
	}
	body, err := io.ReadAll(http.MaxBytesReader(w, r.Body, limit))
	if err != nil {
		writeJSON(w, http.StatusOK, generateFailure(generateRejected, "generate: request body unreadable: %v", err))
		return
	}
	ctx := withRun(r.Context(), r.Header.Get("X-Mcpx-Run"))
	writeJSON(w, http.StatusOK, s.scriptGenerateFor(ctx, body, r.Header.Get("X-Mcpx-Session")))
}
