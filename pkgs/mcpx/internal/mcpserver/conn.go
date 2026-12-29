package mcpserver

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/tasks"
)

// Conn is one client's connection.
//
// Everything here used to sit on Server, which was correct while the only
// transport was stdio -- one process, one client, one connection. Over HTTP
// a single Server answers every client, so a subscription filter, a push
// function and a set of declared capabilities kept there belonged to
// whichever client spoke last. That is not a style preference: with
// server-initiated requests it decides *whose* client gets asked a question.
type Conn struct {
	s *Server

	// caps is what a legacy client declared at initialize. A modern request
	// carries its own capabilities in _meta and never consults this, because
	// the specification says a server MUST NOT infer them from an earlier
	// request.
	caps map[string]json.RawMessage
	// advertised is the server-capabilities map this connection's peer
	// was actually given, snapshotted when initialize (or
	// server/discover) answered. The dispatch capability gate (#2436)
	// reads it for legacy peers: re-evaluating capabilities() at
	// dispatch time can disagree with what was advertised, because
	// capabilities() depends on canPush() and push functions are
	// installed and mutated after advertisement.
	advertised map[string]any
	// version is what the initialize handshake settled on. Empty until a
	// legacy client has shaken hands, and empty forever for a modern one.
	version string
	// id is the Mcp-Session-Id this connection is reachable by, for the
	// transports that need to correlate a later POST with this connection.
	// It is also who owns a legacy task started here: empty for a
	// connection that does not outlive one request.
	id string

	// send writes one frame to this client, or is nil when the transport
	// cannot carry an unsolicited frame.
	send func(frame any) error
	// pushFn sends a notification. Separate from send because a transport
	// may be able to push and not to ask: a notification needs no reply, a
	// request needs a route back for one.
	pushFn func(method string, params any)

	mu        sync.Mutex
	pending   map[int64]chan *clientReply
	nextID    atomic.Int64
	subs      map[string]bool
	subMu     sync.Mutex
	listens   map[string]*listenStream
	cancelled map[string]string
	lastUsed  time.Time

	// inflight are the requests this connection is still answering, keyed
	// by canonical id, so notifications/cancelled can reach the context the
	// work runs under rather than only being written down.
	inflight map[string]*inflightReq
	// legacy marks a Streamable HTTP session minted by initialize. A modern
	// request presenting its id is not bound to it: that revision has no
	// sessions, and a legacy client's pending questions are not its business.
	legacy bool
	// process marks the connection that is this process's own client --
	// stdio's -- whose identity is the process itself. See Identity.
	process bool
	// stream is that GET stream while one is open.
	stream *eventStream
	// ended is closed when the session is terminated.
	ended     chan struct{}
	endedOnce sync.Once
	// listChanged forwards list_changed to a legacy client, which declared
	// nothing to opt in with: the capability mcpx declared is the promise.
	listChanged context.CancelFunc
	// logLevel is what a legacy client set with logging/setLevel: the least
	// severe upstream log message relayed to it during a call. Empty until
	// it asks, and nothing is relayed until then.
	logLevel string
}

// clientReply is a JSON-RPC response from the client to a request we sent it.
type clientReply struct {
	Result json.RawMessage
	Error  *rpcError
}

func (s *Server) newConn(id string, send func(any) error) *Conn {
	c := &Conn{s: s, id: id, send: send,
		pending: map[int64]chan *clientReply{}, lastUsed: time.Now(),
		ended: make(chan struct{})}
	if send != nil {
		c.pushFn = func(method string, params any) {
			_ = send(map[string]any{"jsonrpc": "2.0", "method": method, "params": params})
		}
	}
	return c
}

// push sends a notification, if this transport can carry one.
func (c *Conn) push(method string, params any) {
	c.mu.Lock()
	fn := c.pushFn
	c.mu.Unlock()
	if fn != nil {
		fn(method, params)
	}
}

// canPush reports whether anything can reach this connection's client.
func (c *Conn) canPush() bool {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.pushFn != nil || c.send != nil
}

// Detached is a connection with no client behind it.
//
// Used by the in-process paths -- a test, the REST projection of a tool --
// where there is a request to answer and nothing to push back to.
func (s *Server) Detached() *Conn { return s.newConn("", nil) }

// SetCapabilities records what a legacy client declared.
func (c *Conn) SetCapabilities(caps map[string]json.RawMessage, version string) {
	c.mu.Lock()
	c.caps, c.version = caps, version
	c.mu.Unlock()
}

// setAdvertised snapshots the server-capabilities map an advertisement
// answer (initialize / server/discover) gave this connection's peer.
func (c *Conn) setAdvertised(caps map[string]any) {
	c.mu.Lock()
	c.advertised = caps
	c.mu.Unlock()
}

// advertisedCaps returns the snapshotted advertised capabilities, or
// nil when this connection has not been advertised to yet.
func (c *Conn) advertisedCaps() map[string]any {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.advertised
}

// Version is the revision this connection settled on, for a legacy client.
func (c *Conn) Version() string {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.version
}

// ---- what the client said it can do ----

// Peer is what mcpx may send one client, on one request.
//
// Built per request rather than per connection because the two eras disagree
// about where the answer comes from: legacy settles it once at initialize,
// modern restates it on every request and forbids a server from remembering
// the last one. Collapsing them into one value here is what lets everything
// downstream ask "may I send this?" without knowing which era it is in.
type Peer struct {
	// Version is the revision governing this request.
	Version string
	// Modern reports whether it is a per-request-metadata revision.
	Modern bool
	// Caps is what the client declared, in the modern shape.
	Caps map[string]json.RawMessage
}

// argumentErrorsAreResults reports whether this client's revision puts a tool
// argument that fails the tool's inputSchema in the result, with isError set,
// where the model can read it and try again. 2025-11-25 moved it there
// (SEP-1303); before that it was the protocol error -32602. An unknown tool and
// a malformed request are protocol errors in every revision.
//
// https://modelcontextprotocol.io/specification/2026-07-28/schema#invalidparamserror
func (p Peer) argumentErrorsAreResults() bool {
	return AtLeast(p.Version, "2025-11-25")
}

// peerFor resolves the capabilities governing one request.
func (c *Conn) peerFor(params json.RawMessage) Peer {
	if v := requestVersion(params); v != "" {
		return Peer{Version: v, Modern: Modern(v), Caps: requestCapabilities(params)}
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	v := c.version
	if v == "" {
		// No handshake and no _meta. The client told us nothing, so the
		// safest reading is the oldest revision mcpx serves: every shape it
		// defines is understood by everything newer.
		v = Oldest
	}
	return Peer{Version: v, Caps: c.caps}
}

// requestCapabilities reads the clientCapabilities a modern request carries.
func requestCapabilities(params json.RawMessage) map[string]json.RawMessage {
	var p struct {
		Meta map[string]json.RawMessage `json:"_meta"`
	}
	if json.Unmarshal(params, &p) != nil {
		return nil
	}
	raw, ok := p.Meta[MetaClientCapabilities]
	if !ok {
		return nil
	}
	var caps map[string]json.RawMessage
	if json.Unmarshal(raw, &caps) != nil {
		return nil
	}
	return caps
}

// The reserved _meta keys a 2026-07-28 request carries. Repeated here rather
// than imported from mcpclient so the two halves of mcpx do not depend on
// each other; a test asserts they agree.
const (
	MetaProtocolVersion    = "io.modelcontextprotocol/protocolVersion"
	MetaClientCapabilities = "io.modelcontextprotocol/clientCapabilities"
	MetaClientInfo         = "io.modelcontextprotocol/clientInfo"
)

// DeclaredExtension reports whether the client declared an extension in its
// capabilities -- which only a 2026-07-28 client can do, because no earlier
// ClientCapabilities has an extensions field. The tasks SEP says so
// directly: under 2025-11-25 the extension must be treated as undeclared.
func (p Peer) DeclaredExtension(name string) bool {
	if !Defines(p.Version, FeatExtensions) {
		return false
	}
	var ext map[string]json.RawMessage
	if json.Unmarshal(p.Caps["extensions"], &ext) != nil {
		return false
	}
	raw, ok := ext[name]
	return ok && declaredValue(raw)
}

// Declared reports whether the client declared a capability.
func (p Peer) Declared(name string) bool {
	_, ok := p.Caps[name]
	return ok
}

// declaredValue reports whether a raw capability value is a usable
// declaration: present and not JSON null. A client that serializes an
// unset capability as null has declared nothing, but Go reads the
// literal null into a struct as a no-op and stores it in a
// json.RawMessage as four non-empty bytes, so a bare presence or
// length check counts it as declared (#2474).
func declaredValue(raw json.RawMessage) bool {
	return len(raw) > 0 && strings.TrimSpace(string(raw)) != "null"
}

// CanElicit reports whether mcpx may send this client an elicitation in the
// given mode.
//
// Three gates, and all three are needed. The revision has to define
// elicitation at all -- 2025-03-26 does not. The client has to have declared
// it. And each mode has to be separately declared from 2025-11-25, when the
// declaration gained sub-keys: url mode because it arrived then and a client
// that knows only form mode receives a request with no `requestedSchema` and
// no way to render it, and form mode because a client that declared only
// url never agreed to a form -- {} remains the form-only declaration, and
// below 2025-11-25 presence of the capability is the form declaration.
func (p Peer) CanElicit(mode string) bool {
	if !AtLeast(p.Version, "2025-06-18") || !p.Declared("elicitation") {
		return false
	}
	if !declaredValue(p.Caps["elicitation"]) {
		return false
	}
	if mode != "url" {
		if !AtLeast(p.Version, "2025-11-25") {
			return true
		}
		var e map[string]json.RawMessage
		if json.Unmarshal(p.Caps["elicitation"], &e) != nil {
			return false
		}
		if raw, ok := e["form"]; ok {
			return declaredValue(raw)
		}
		_, hasURL := e["url"]
		return !hasURL
	}
	if !AtLeast(p.Version, "2025-11-25") {
		return false
	}
	var e struct {
		URL json.RawMessage `json:"url"`
	}
	if json.Unmarshal(p.Caps["elicitation"], &e) != nil {
		return false
	}
	return declaredValue(e.URL)
}

// CanSample reports whether mcpx may ask this client for a model completion.
// The root declaration itself must be a usable value: a client that
// serializes an unset sampling capability as JSON null has declared
// nothing (#2474 pattern, #9828) -- presence alone counted it.
func (p Peer) CanSample() bool { return declaredValue(p.Caps["sampling"]) }

// samplingSub reports whether the client's sampling declaration carries the
// named sub-capability ("tools" or "context"), parsing the declaration once
// per call. A malformed declaration reads as undeclared, mirroring the url
// branch of CanElicit: a declaration mcpx cannot parse grants nothing
// beyond the parent capability itself.
func (p Peer) samplingSub(name string) bool {
	var s struct {
		Tools   json.RawMessage `json:"tools"`
		Context json.RawMessage `json:"context"`
	}
	if json.Unmarshal(p.Caps["sampling"], &s) != nil {
		return false
	}
	switch name {
	case "tools":
		return declaredValue(s.Tools)
	case "context":
		return declaredValue(s.Context)
	}
	return false
}

// CanSampleTools reports whether the client declared sampling.tools, so a
// sampling question carrying tools may be relayed to it.
func (p Peer) CanSampleTools() bool { return p.samplingSub("tools") }

// CanSampleContext reports whether the client declared sampling.context, so
// a sampling question's includeContext may be relayed to it unchanged.
func (p Peer) CanSampleContext() bool { return p.samplingSub("context") }

// carriesSamplingTools reports whether a sampling question's params carry
// tools: a `tools` array or a `toolChoice` key. Presence is what matters --
// an empty tools array still asks the client to run a tool loop it may
// never have declared.
func (q Question) carriesSamplingTools() bool {
	var m map[string]json.RawMessage
	if json.Unmarshal(q.Params, &m) != nil {
		return false
	}
	_, tools := m["tools"]
	_, choice := m["toolChoice"]
	return tools || choice
}

// carriesMultiSelect reports whether an elicitation question's
// requestedSchema carries a multi-select property: type:array with an
// items.enum (untitled) or items.anyOf (titled). Presence is what
// matters, following carriesSamplingTools: the shape is what a
// pre-2025-11-25 host cannot be sent, whatever the values are (#2078).
func (q Question) carriesMultiSelect() bool {
	var m map[string]json.RawMessage
	if json.Unmarshal(q.Params, &m) != nil {
		return false
	}
	var schema struct {
		Properties map[string]json.RawMessage `json:"properties"`
	}
	if json.Unmarshal(m["requestedSchema"], &schema) != nil {
		return false
	}
	for _, raw := range schema.Properties {
		var prop map[string]json.RawMessage
		if json.Unmarshal(raw, &prop) != nil {
			continue
		}
		var typ string
		var types []string
		array := json.Unmarshal(prop["type"], &typ) == nil && typ == "array"
		if !array && json.Unmarshal(prop["type"], &types) == nil {
			for _, t := range types {
				if t == "array" {
					array = true
					break
				}
			}
		}
		if !array {
			continue
		}
		var items map[string]json.RawMessage
		if json.Unmarshal(prop["items"], &items) != nil {
			continue
		}
		if _, ok := items["enum"]; ok {
			return true
		}
		if _, ok := items["anyOf"]; ok {
			return true
		}
	}
	return false
}

// AnswersInline reports whether this client can answer a question raised
// mid-call, by either mechanism.
func (p Peer) AnswersInline() bool { return p.CanElicit("form") || p.CanSample() }

// ---- server-initiated requests, the legacy mechanism ----

// ErrNoPush means this connection cannot carry a request to its client.
var ErrNoPush = errors.New("this transport cannot send the client a request")

// Request sends the client a request and waits for its answer.
//
// This is the legacy mechanism: a genuine mid-flight request, sent while the
// client's own call is still open. A modern client is never sent one --
// there is no connection to send it on -- and gets an input_required result
// instead.
func (c *Conn) Request(ctx context.Context, method string, params any) (json.RawMessage, error) {
	send := senderFrom(ctx)
	if send == nil {
		c.mu.Lock()
		send = c.send
		c.mu.Unlock()
	}
	if send == nil {
		return nil, ErrNoPush
	}

	id := c.nextID.Add(1)
	// Negative, so a server-initiated id can never collide with a client's
	// own. JSON-RPC only requires uniqueness within a direction, but a
	// client that keys one table by id -- and several do -- would otherwise
	// see our request answer its own.
	wire := -id
	ch := make(chan *clientReply, 1)
	c.mu.Lock()
	c.pending[wire] = ch
	c.mu.Unlock()
	defer func() {
		c.mu.Lock()
		delete(c.pending, wire)
		c.mu.Unlock()
	}()

	if err := send(map[string]any{
		"jsonrpc": "2.0", "id": wire, "method": method, "params": params,
	}); err != nil {
		return nil, err
	}

	select {
	case <-ctx.Done():
		// Tell the client to stop rather than leaving it rendering a dialog
		// for an answer nobody will read.
		_ = send(map[string]any{"jsonrpc": "2.0", "method": "notifications/cancelled",
			"params": map[string]any{"requestId": wire, "reason": "timed out"}})
		return nil, ctx.Err()
	case reply := <-ch:
		if reply.Error != nil {
			return nil, reply.Error
		}
		return reply.Result, nil
	}
}

func (e *rpcError) Error() string {
	return fmt.Sprintf("mcp error %d: %s", e.Code, e.Message)
}

// deliver routes a JSON-RPC response the client sent us.
//
// Returns false when nothing was waiting for it, which is how a caller tells
// a reply to our request from a frame that only looks like one.
func (c *Conn) deliver(id int64, result json.RawMessage, rerr *rpcError) bool {
	c.mu.Lock()
	ch, ok := c.pending[id]
	if ok {
		delete(c.pending, id)
	}
	c.mu.Unlock()
	if !ok {
		return false
	}
	ch <- &clientReply{Result: result, Error: rerr}
	return true
}

// replyOf reads the result or error from a response frame.
func replyOf(raw []byte) (int64, json.RawMessage, *rpcError, bool) {
	var f struct {
		ID     *int64          `json:"id"`
		Result json.RawMessage `json:"result"`
		Error  *rpcError       `json:"error"`
		Method string          `json:"method"`
	}
	if json.Unmarshal(raw, &f) != nil || f.ID == nil || f.Method != "" {
		return 0, nil, nil, false
	}
	if f.Result == nil && f.Error == nil {
		return 0, nil, nil, false
	}
	return *f.ID, f.Result, f.Error, true
}

// ---- asking this connection's client ----

// sender is how a request in flight reaches this client, when the transport
// binds that to the exchange rather than to the connection.
//
// Streamable HTTP is why: the frame has to go out on the response stream of
// the request that is waiting for it, and a connection serving several
// requests at once has several of those.
type senderKey struct{}

func withSender(ctx context.Context, fn func(any) error) context.Context {
	return context.WithValue(ctx, senderKey{}, fn)
}

func senderFrom(ctx context.Context) func(any) error {
	fn, _ := ctx.Value(senderKey{}).(func(any) error)
	return fn
}

// askClient puts one question to the client over the wire and converts the
// answer into the shape the daemon's broker records.
func (c *Conn) askClient(ctx context.Context, p Peer, q Question) (json.RawMessage, error) {
	params, err := q.paramsFor(p)
	if err != nil {
		return nil, err
	}
	if taskID := tasks.IDFrom(ctx); taskID != "" && !p.Modern {
		// A 2025-11-25 task that needs its requestor's input shows it:
		// input_required while the question is out, working again once it
		// is answered, and the question itself names the task it belongs
		// to. The status is a SHOULD and the metadata a MUST, and neither
		// happened -- the task sat at working while its client was being
		// asked something in its name.
		// https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks#input-required-status
		if params, err = withRelatedTask(params, taskID); err != nil {
			return nil, err
		}
		st := c.s.tasks()
		st.SetStatus(taskID, tasks.InputRequired, "waiting on "+q.Method)
		defer st.SetStatus(taskID, tasks.Working, "")
	}
	ctx, cancel := context.WithTimeout(ctx, defaults.ElicitHandlerTimeout)
	defer cancel()
	return c.Request(ctx, q.Method, params)
}

// MetaRelatedTask ties a message to the 2025-11-25 task it serves.
const MetaRelatedTask = "io.modelcontextprotocol/related-task"

func withRelatedTask(params json.RawMessage, taskID string) (json.RawMessage, error) {
	m := map[string]any{}
	if err := json.Unmarshal(params, &m); err != nil {
		return nil, err
	}
	meta, _ := m["_meta"].(map[string]any)
	if meta == nil {
		meta = map[string]any{}
	}
	meta[MetaRelatedTask] = map[string]any{"taskId": taskID}
	m["_meta"] = meta
	return json.Marshal(m)
}

// Question is one thing a server asked mid-call.
type Question struct {
	ID     string          `json:"id"`
	Method string          `json:"method"`
	Params json.RawMessage `json:"params"`
	// Mode distinguishes form from url, which decides whether a given
	// client may be sent it at all.
	Mode string `json:"mode,omitempty"`
	// Server is which upstream server is asking. A client has to be told,
	// because "are you sure?" means different things from different servers.
	Server string `json:"server,omitempty"`
	// Key is the upstream's own name for the question, its inputRequests
	// key, when it asked in a 2026-07-28 result. Relayed as the key a modern
	// client sees, so a server's "user_name" is not renamed on the way.
	Key string `json:"key,omitempty"`
	// Round is how many questions the upstream asked in this result, when it
	// asked in a 2026-07-28 input_required. A relayed round is complete once
	// that many are open; see viaAsk.
	Round int `json:"round,omitempty"`
}

// Sendable reports whether this client may be asked this question.
func (q Question) Sendable(p Peer) bool {
	switch q.Method {
	case "elicitation/create":
		// A multi-select question goes only to a 2025-11-25-or-later
		// host. It is refused whole for an older host, never flattened
		// or downgraded: flattening would change the answer's type
		// (string[] to string) and the upstream would reject the
		// elicited answer. Unsendable questions stay with the broker
		// via sendableTo (#2078).
		return p.CanElicit(q.Mode) && (!q.carriesMultiSelect() || AtLeast(p.Version, "2025-11-25"))
	case "sampling/createMessage":
		// A tools-carrying question goes only to a client that declared
		// sampling.tools. It is refused whole, never stripped and
		// degraded: the upstream asked for a tool loop, and a plain
		// completion is not the answer to that question. Unsendable
		// questions stay with the broker via sendableTo.
		return p.CanSample() && (!q.carriesSamplingTools() || p.CanSampleTools())
	case "roots/list":
		// Same null rule as CanSample: {"roots":null} declares nothing.
		return declaredValue(p.Caps["roots"])
	}
	return false
}

// downgradeEnumSchemaForOldHost rewrites a requestedSchema in place
// into the shapes a pre-2025-11-25 host's schema defines (#2078,
// register ELI-04/ELI-05):
//
//   - a titled single-select property (oneOf of {const, title}) becomes
//     {type: string, enum: [const...], enumNames: [title...]} -- the
//     legacy titled shape the old host already understands. The host's
//     answer is the const string, the value in both eras, so no answer
//     back-mapping is needed. Untitled single-select (enum) and legacy
//     titled (enum+enumNames) properties are already old shapes and
//     pass through unchanged.
//   - the default key is stripped from every non-boolean property:
//     2025-06-18 allows default only on a boolean schema (ELI-05), so a
//     2025-11-25 string/enum/number default is a field a strict old
//     host rejects the whole request over. Boolean defaults stay.
func downgradeEnumSchemaForOldHost(schema map[string]any) {
	props, ok := schema["properties"].(map[string]any)
	if !ok {
		return
	}
	for _, raw := range props {
		prop, ok := raw.(map[string]any)
		if !ok {
			continue
		}
		downgradeTitledSingleSelect(prop)
		if prop["type"] != "boolean" {
			delete(prop, "default")
		}
	}
}

// downgradeTitledSingleSelect rewrites one property's titled
// single-select oneOf into enum+enumNames. A oneOf whose entries are
// not all {const: string, title: string} is not that shape and is left
// exactly as the upstream sent it.
func downgradeTitledSingleSelect(prop map[string]any) {
	arr, ok := prop["oneOf"].([]any)
	if !ok || len(arr) == 0 {
		return
	}
	enums := make([]any, 0, len(arr))
	names := make([]any, 0, len(arr))
	for _, e := range arr {
		entry, ok := e.(map[string]any)
		if !ok {
			return
		}
		c, cok := entry["const"].(string)
		title, tok := entry["title"].(string)
		if !cok || !tok {
			return
		}
		enums = append(enums, c)
		names = append(names, title)
	}
	delete(prop, "oneOf")
	prop["type"] = "string"
	prop["enum"] = enums
	prop["enumNames"] = names
}

// paramsFor renders a question into the shape the client's revision defines.
//
// Downgrading matters here more than anywhere: a 2025-06-18 client that
// receives `mode` has been sent a field its schema does not have, and a
// strict one rejects the whole request over it.
func (q Question) paramsFor(p Peer) (json.RawMessage, error) {
	m := map[string]any{}
	if len(q.Params) > 0 {
		if err := json.Unmarshal(q.Params, &m); err != nil {
			return nil, err
		}
	}
	if q.Method == "elicitation/create" {
		if msg, _ := m["message"].(string); q.Server != "" {
			// Name the originator. The client is being asked something by a
			// server three layers down, and "are you sure?" with no idea who
			// is asking is not a question anybody can answer.
			if !strings.Contains(msg, q.Server) {
				m["message"] = q.Server + " (via mcpx) asks: " + msg
			}
		}
		switch {
		case !AtLeast(p.Version, "2025-11-25"):
			// Neither field exists before 2025-11-25, and url mode itself
			// does not; a url question never reaches here, because Sendable
			// refused it.
			delete(m, "mode")
			delete(m, "elicitationId")
			if schema, ok := m["requestedSchema"].(map[string]any); ok {
				downgradeEnumSchemaForOldHost(schema)
			}
		case p.Modern:
			// 2026-07-28 dropped elicitationId along with the
			// notifications/elicitation/complete it correlated: a url
			// question is complete when the client retries.
			delete(m, "elicitationId")
		default:
			// 2025-11-25 makes elicitationId REQUIRED on a url-mode
			// request. An upstream server of another revision may not have
			// sent one, and relaying the question without it is sending a
			// request the client's schema rejects. The question's own id is
			// unique per call, which is what the field needs to be.
			if mode, _ := m["mode"].(string); mode == "url" {
				if id, _ := m["elicitationId"].(string); id == "" {
					m["elicitationId"] = "mcpx-" + q.ID
				}
			}
		}
	}
	if q.Method == "sampling/createMessage" && AtLeast(p.Version, "2025-11-25") && !p.CanSampleContext() {
		// From 2025-11-25, includeContext requires the sampling.context
		// sub-capability. Earlier schemas define the field without that gate.
		delete(m, "includeContext")
	}
	return json.Marshal(m)
}
