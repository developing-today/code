package daemon

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"reflect"

	"github.com/developing-today/code/pkgs/mcpx/internal/artifacts"
	"github.com/developing-today/code/pkgs/mcpx/internal/diagnose"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

type callSetKey struct{}

// withCallSettings carries a request's call settings -- the daemon's live
// set with the caller's header on top -- to the registry, which otherwise
// sees only the daemon's.
func withCallSettings(ctx context.Context, cs *settings.Set) context.Context {
	return context.WithValue(ctx, callSetKey{}, cs)
}

// callSettingsFrom returns the call settings carried on ctx, or nil.
func callSettingsFrom(ctx context.Context) *settings.Set {
	cs, _ := ctx.Value(callSetKey{}).(*settings.Set)
	return cs
}

// callSettingsHeaderValue renders the overrides in cs that arrived via
// the call-settings header back into that header's JSON shape, so a
// value a caller sent for one request can ride along to the calls a
// script makes on that request's behalf (via MCPX_SETTINGS and the
// generated client's x-mcpx-settings header). Only header-origin
// values are the caller's; the daemon's own layers stay home.
func callSettingsHeaderValue(cs *settings.Set) string {
	if cs == nil {
		return ""
	}
	ov := map[string]string{}
	for _, decl := range cs.Schema().All() {
		v, ok := cs.Value(decl.Path)
		if !ok || v.Origin.Layer != settings.LayerRuntime || v.Origin.Detail != CallSettingsHeader {
			continue
		}
		ov[decl.Path] = v.Raw
	}
	if len(ov) == 0 {
		return ""
	}
	b, err := json.Marshal(ov)
	if err != nil {
		return ""
	}
	return string(b)
}

// withRequestedCallTimeout threads a caller's requested pool.callTimeout
// (#1864 item 4) from the request's call settings onto ctx, where the pool
// reads it. Only a value that arrived in the call-settings header counts:
// the merged set's other layers are the daemon's own configuration, which
// the pool has already resolved into the ceiling this request is clamped
// to. Threading it can only ever lower one call's budget, never raise it.
func withRequestedCallTimeout(ctx context.Context) context.Context {
	cs, ok := ctx.Value(callSetKey{}).(*settings.Set)
	if !ok || cs == nil {
		return ctx
	}
	v, ok := cs.Value("pool.callTimeout")
	if !ok || v.Origin.Layer != settings.LayerRuntime || v.Origin.Detail != CallSettingsHeader {
		return ctx
	}
	if d := cs.Duration("pool.callTimeout"); d > 0 {
		return pool.WithCallTimeout(ctx, d)
	}
	return ctx
}

// repairAutonomy is the request's repair.autonomy, already lowered to
// autonomy.max, or the daemon's own when the call came without a request.
func (r *Registry) repairAutonomy(ctx context.Context) string {
	if cs, ok := ctx.Value(callSetKey{}).(*settings.Set); ok && cs != nil {
		return cs.String("repair.autonomy")
	}
	if r.set != nil {
		return r.set.String("repair.autonomy")
	}
	return "advise"
}

// A call a server refused is explained here, in the registry, because the
// surfaces reach a tool through Registry.Call: /v1/call, the path-per-tool
// route, a call run as a task, a script's generated client, `mcpx call`, and
// mcpx_call over MCP. Explaining it once is what keeps those from giving six
// different answers to one failure. The exception is CallAsk
// (routes_proto.go), which leases the pool itself and so is not explained
// until it calls explainCall too.

// CallErrorBody is what /v1 answers a failed call with.
//
// Error is the text every caller already reads, now with the rendered
// diagnostics after the server's own message. Diagnostics is the same
// finding as data, for a caller that would rather act on a field than parse
// a sentence -- which is also what a repair step needs to start from.
type CallErrorBody struct {
	Error string `json:"error"`
	// ClientFaultCode is a JSON-RPC code detected locally before reaching an
	// upstream server. It is carried separately from Code, which names policy
	// refusals, so callers can reconstruct protocol-level client errors.
	ClientFaultCode int `json:"clientFaultCode,omitempty"`
	// Code is the machine-readable kind of a daemon-side refusal
	// (#6116): "confirmation_required" when the confirmation gate
	// refused a call nobody confirmed, "write_policy_denied" when
	// the write policy refused it. Empty for every other failure --
	// a tool that ran and failed carries Upstream instead -- so a
	// caller can branch on the gate without parsing Error's text.
	Code string `json:"code,omitempty"`
	// RefusalCode is the structured reason a gate refusal happened
	// (#1927 item 6): the elicit.RefusalCode of the ErrNotConfirmed
	// behind Code "confirmation_required" -- e.g.
	// "confirmation_unanswered" vs "elicitation_declined" -- so a
	// caller can branch on why it was refused, not just that it was.
	// Empty for every non-refusal failure and for allowed calls.
	RefusalCode string                `json:"refusalCode,omitempty"`
	Diagnostics []diagnose.Diagnostic `json:"diagnostics,omitempty"`
	// RepairProposal is a validated script artifact produced by the propose
	// rung, or after consent at ask. Its bytes are available only through the
	// artifact API; this field alone never means the script was executed.
	RepairProposal *CallRepairProposal `json:"repairProposal,omitempty"`
	// RepairRetried reports that run autonomy made its single guarded retry
	// and that retry also failed; Error and Diagnostics remain the original
	// deterministic failure.
	RepairRetried bool `json:"repairRetried,omitempty"`
	// RepairRetryError reports why the one retry failed, including an unknown
	// outcome, without replacing the original deterministic diagnostic.
	RepairRetryError string `json:"repairRetryError,omitempty"`
	// Upstream is the JSON-RPC error the server answered with, when the
	// failure was one. A relay needs the code and data, not the sentence:
	// a pass-through's -32021 has to reach its client as -32021 with the
	// server's requiredCapabilities, or the client cannot tell what to
	// declare.
	Upstream *UpstreamError `json:"upstream,omitempty"`
}

// CallRepairProposal is a reviewable repair script for a failed direct call.
type CallRepairProposal struct {
	Artifact artifacts.Meta `json:"artifact"`
}

// UpstreamError is a server's JSON-RPC error as it arrived.
type UpstreamError struct {
	Code    int             `json:"code"`
	Message string          `json:"message"`
	Data    json.RawMessage `json:"data,omitempty"`
}

// ClientCapsHeader carries, on /v1/call and /v1/ask, the clientCapabilities
// the MCP client mcpx is relaying for declared on its 2026-07-28 request.
// The daemon narrows its own declaration to them on the upstream request;
// see mcpclient.WithClientCapabilities.
const ClientCapsHeader = "X-Mcpx-Client-Capabilities"

// CallerVersionHeader carries, on /v1/call and /v1/ask, the protocol
// revision of the MCP client mcpx is relaying for; see
// mcpclient.WithCallerVersion.
const CallerVersionHeader = "X-Mcpx-Caller-Protocol"

// TaskExecutionHeader carries, on /v1/call and /v1/ask, that the call is
// the inner call of a protocol task (SEP-2663); see
// mcpclient.WithTaskExecution.
const TaskExecutionHeader = "X-Mcpx-Task-Execution"

// withFleetCtx applies the fleet queue-task headers to ctx, so a call
// arriving at the daemon with its originating queue task rides on to the
// upstream MCP server in the request's _meta and headers (build 4/5,
// #14190). Absence is representable: no headers stamp nothing, and the
// client's env fallback (FLEET_CTX_*, sibling build #14188) still covers
// a daemon whose own process environment carries the contract.
func withFleetCtx(ctx context.Context, r *http.Request) context.Context {
	f := mcpclient.FleetCtx{
		TaskID:   r.Header.Get(mcpclient.FleetHeaderTaskID),
		TaskName: r.Header.Get(mcpclient.FleetHeaderTaskName),
	}
	return mcpclient.WithFleetCtx(ctx, f)
}

// withClientCaps applies ClientCapsHeader and CallerVersionHeader to ctx.
func withClientCaps(ctx context.Context, r *http.Request) context.Context {
	ctx = mcpclient.WithCallerVersion(ctx, r.Header.Get(CallerVersionHeader))
	if r.Header.Get(TaskExecutionHeader) != "" {
		ctx = mcpclient.WithTaskExecution(ctx)
	}
	raw := r.Header.Get(ClientCapsHeader)
	if raw == "" || !json.Valid([]byte(raw)) {
		return ctx
	}
	return mcpclient.WithClientCapabilities(ctx, json.RawMessage(raw))
}

// callFailure is an upstream refusal together with what mcpx worked out
// about it.
//
// The server's error stays first and whole. A diagnostic is an inference
// from the catalog; the server's message is the one fact about the failure
// that was not inferred, so it is added to rather than replaced.
type callFailure struct {
	err         error
	diagnostics []diagnose.Diagnostic
}

func (f *callFailure) Error() string {
	return f.err.Error() + "\n" + diagnose.Render(f.diagnostics)
}

func (f *callFailure) Unwrap() error { return f.err }

// explainCall attaches diagnostics to a failed call when the catalog can say
// something the server did not.
//
// That is repair at advise on the autonomy dial; repair.autonomy off, from
// the caller or lowered to it by autonomy.max, returns the server's error
// alone.
func (r *Registry) explainCall(ctx context.Context, server, tool string, args any, err error) error {
	if !settings.AutonomyAtLeast(r.repairAutonomy(ctx), "advise") {
		return err
	}
	code, message, ok := upstreamFault(err)
	if !ok {
		// A client-side validation refusal (Phase 2 of #1481) never
		// reached the server, but the failure is still the arguments'
		// fault: the client detected the same -32602 the server would
		// have answered with, and the error carries that code (the
		// gateway relays it by the same interface). Explain it with
		// its own message.
		if c, m, coded := clientFault(err); coded {
			code, message, ok = c, m, true
		}
	}
	if !ok {
		// A timeout, a server that would not start, a pipe that broke before
		// the answer: nothing came back, so there is nothing to explain, and
		// the arguments are the one thing that was not at fault.
		return err
	}
	ns := server
	if v, found := r.View(server); found && v.Namespace != "" {
		ns = v.Namespace
	}
	cat := r.DiagnoseCatalog()
	if !catalogHas(cat, ns) {
		// Nothing has been read from this server yet. Against an empty
		// catalog every tool is unknown, and saying so would be false.
		return err
	}
	sent, _ := json.Marshal(args)
	ds := diagnose.CallError(diagnose.CallErrorInput{
		Namespace: ns, Tool: tool, Args: sent, Code: code, Message: message,
	}, cat)
	if len(ds) == 0 {
		return err
	}
	return &callFailure{err: err, diagnostics: ds}
}

func catalogHas(cat diagnose.Catalog, ns string) bool {
	for _, t := range cat.Tools {
		if t.Namespace == ns {
			return true
		}
	}
	return false
}

// callDiagnostics is what explainCall found, if anything.
func callDiagnostics(err error) []diagnose.Diagnostic {
	var f *callFailure
	if errors.As(err, &f) {
		return f.diagnostics
	}
	return nil
}

func callErrorBody(err error) CallErrorBody {
	body := CallErrorBody{Error: err.Error(), Diagnostics: callDiagnostics(err)}
	var notConfirmed ErrNotConfirmed
	var writeDenied ErrWriteDenied
	switch {
	case errors.As(err, &notConfirmed):
		body.Code = "confirmation_required"
		body.RefusalCode = string(notConfirmed.Code)
	case errors.As(err, &writeDenied):
		body.Code = "write_policy_denied"
	}
	// An upstream CodedError also exposes RPCCode; only classify the code as
	// local when no server answer was received.
	if _, _, upstream := upstreamFault(err); !upstream {
		if code, _, ok := clientFault(err); ok {
			body.ClientFaultCode = code
		}
	}
	if code, msg, ok := upstreamFault(err); ok {
		body.Upstream = &UpstreamError{Code: code, Message: msg, Data: upstreamData(err)}
	}
	return body
}

// mcpclientPkg identifies the package whose errors are a server's answer.
var mcpclientPkg = reflect.TypeOf(mcpclient.Tool{}).PkgPath()

// upstreamFault is the JSON-RPC error a server answered with, when that is
// what err is.
//
// mcpclient does not export its error type, so the code and message are
// read by reflection, and only from a type declared in that package: a
// daemon-side error with a Code field (tasks.Fault carries an HTTP status
// there) must never pass for a server's answer. The alternative, parsing
// "mcp error -32602: ..." back out of the text, depends on the same package
// more loosely and fails more quietly. The test in callerr_test.go drives a
// real mcpclient.Client, so a change on that side fails there rather than
// silently switching this off.
func upstreamFault(err error) (code int, message string, ok bool) {
	for e := err; e != nil; e = errors.Unwrap(e) {
		v := reflect.ValueOf(e)
		if v.Kind() != reflect.Pointer || v.IsNil() || v.Elem().Kind() != reflect.Struct {
			continue
		}
		s := v.Elem()
		if s.Type().PkgPath() != mcpclientPkg {
			continue
		}
		c, m := s.FieldByName("Code"), s.FieldByName("Message")
		if c.Kind() != reflect.Int || m.Kind() != reflect.String {
			continue
		}
		return int(c.Int()), m.String(), true
	}
	return 0, "", false
}

// clientFault is a failure mcpx itself detected before the call reached
// a server, when the error carries the JSON-RPC code it stands for.
// Only Invalid Params is read this way: it is the one code that says the
// arguments were at fault, which is the one thing a schema can explain.
// The check is an interface assertion (the gateway's precedent in
// internal/mcpserver), not a concrete type, so a validation error from
// any layer that carries its code is explained the same way.
func clientFault(err error) (code int, message string, ok bool) {
	var coded interface{ RPCCode() int }
	if errors.As(err, &coded) && coded.RPCCode() == diagnose.InvalidParams {
		return coded.RPCCode(), err.Error(), true
	}
	return 0, "", false
}

// upstreamData is the data member of the error upstreamFault found.
func upstreamData(err error) json.RawMessage {
	for e := err; e != nil; e = errors.Unwrap(e) {
		v := reflect.ValueOf(e)
		if v.Kind() != reflect.Pointer || v.IsNil() || v.Elem().Kind() != reflect.Struct ||
			v.Elem().Type().PkgPath() != mcpclientPkg {
			continue
		}
		// Only the type upstreamFault matched has a Data member; another
		// mcpclient error (one with no Data field) is not the fault.
		c, d := v.Elem().FieldByName("Code"), v.Elem().FieldByName("Data")
		if c.Kind() != reflect.Int || !d.IsValid() {
			continue
		}
		raw, _ := d.Interface().(json.RawMessage)
		return raw
	}
	return nil
}
