// Package mcpclient is a minimal Model Context Protocol client.
//
// It implements only what a code-mode host needs: initialize, tools/list,
// tools/call, resources/list, resources/read and ping. Requests are
// id-multiplexed, so a single connection serves many concurrent callers.
package mcpclient

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"net/http"
	"net/url"
	"path/filepath"
	"sync"
	"sync/atomic"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpheaders"
	"github.com/developing-today/code/pkgs/mcpx/internal/spec"
)

// ProtocolVersion is the MCP revision mcpx negotiates.
const ProtocolVersion = "2025-11-25"

// ModernVersions are the per-request-metadata revisions mcpx can speak,
// newest first.
var ModernVersions = []string{"2026-07-28"}

// Transport moves JSON-RPC frames to and from a server.
type Transport interface {
	// Send writes one JSON-RPC message.
	Send(ctx context.Context, msg []byte) error
	// Recv returns the next JSON-RPC message, blocking until one arrives.
	Recv() ([]byte, error)
	// Close shuts the transport down.
	Close() error
	// Info describes the transport for diagnostics.
	Info() string
}

// legacySessionGate admits concurrent requests while allowing recovery to
// exclude sends for the complete forget-and-initialize transition. Waiters
// observe their contexts instead of blocking in sync.Mutex.Lock.
type legacySessionGate struct {
	mu             sync.Mutex
	readers        int
	writer         bool
	waitingWriters int
	changed        chan struct{}
}

func newLegacySessionGate() *legacySessionGate {
	return &legacySessionGate{changed: make(chan struct{})}
}

func (g *legacySessionGate) changedLocked() chan struct{} {
	if g.changed == nil {
		g.changed = make(chan struct{})
	}
	return g.changed
}

func (g *legacySessionGate) signalLocked() {
	if g.changed != nil {
		close(g.changed)
	}
	g.changed = make(chan struct{})
}

func (g *legacySessionGate) acquireRead(ctx context.Context) error {
	for {
		g.mu.Lock()
		if !g.writer && g.waitingWriters == 0 {
			g.readers++
			g.mu.Unlock()
			return nil
		}
		changed := g.changedLocked()
		g.mu.Unlock()
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-changed:
		}
	}
}

func (g *legacySessionGate) releaseRead() {
	g.mu.Lock()
	g.readers--
	if g.readers == 0 {
		g.signalLocked()
	}
	g.mu.Unlock()
}

func (g *legacySessionGate) acquireWrite(ctx context.Context) error {
	g.mu.Lock()
	g.waitingWriters++
	g.signalLocked()
	for {
		if !g.writer && g.readers == 0 {
			g.writer = true
			g.waitingWriters--
			g.mu.Unlock()
			return nil
		}
		changed := g.changedLocked()
		g.mu.Unlock()
		select {
		case <-ctx.Done():
			g.mu.Lock()
			g.waitingWriters--
			g.signalLocked()
			g.mu.Unlock()
			return ctx.Err()
		case <-changed:
			g.mu.Lock()
		}
	}
}

func (g *legacySessionGate) releaseWrite() {
	g.mu.Lock()
	g.writer = false
	g.signalLocked()
	g.mu.Unlock()
}

type rpcRequest struct {
	JSONRPC string          `json:"jsonrpc"`
	ID      *int64          `json:"id,omitempty"`
	Method  string          `json:"method"`
	Params  json.RawMessage `json:"params,omitempty"`
}

type rpcError struct {
	Code    int             `json:"code"`
	Message string          `json:"message"`
	Data    json.RawMessage `json:"data,omitempty"`
}

func (e *rpcError) Error() string {
	if len(e.Data) > 0 {
		return fmt.Sprintf("mcp error %d: %s (%s)", e.Code, e.Message, string(e.Data))
	}
	return fmt.Sprintf("mcp error %d: %s", e.Code, e.Message)
}

type rpcResponse struct {
	JSONRPC string          `json:"jsonrpc"`
	ID      *int64          `json:"id"`
	Result  json.RawMessage `json:"result,omitempty"`
	Error   *rpcError       `json:"error,omitempty"`
	Method  string          `json:"method,omitempty"`
	// sendErr is set, instead of a reply, when the request never reached
	// the server; see begin.
	sendErr error
}

// ClientMetadata is one settled handshake's metadata. Read it with
// Client.Metadata so recovery cannot expose a mixture of handshakes.
type ClientMetadata struct {
	Era          Era
	Negotiated   string
	ServerInfo   ServerInfo
	Capabilities map[string]json.RawMessage
	Instructions string
	MetaVersion  string
}

// Client is a connected MCP session.
type Client struct {
	t      Transport
	nextID atomic.Int64
	// recorder is the RecordTransport wrapping t when the client was
	// dialed with Options.TraceCapture, and nil otherwise. It is set
	// once before the read loop starts and never reassigned.
	recorder *RecordTransport

	mu         sync.Mutex
	metadataMu sync.RWMutex
	pending    map[int64]chan *rpcResponse
	closed     bool
	closeCh    chan struct{}
	recvErr    error

	ServerInfo   ServerInfo
	Capabilities map[string]json.RawMessage
	// Era is which protocol generation this connection settled on.
	Era Era
	// detaching is set while Detach has the transport; the read loop then
	// ends without failing the session.
	detaching atomic.Bool
	// loopDone is closed when the read loop returns.
	loopDone chan struct{}
	// Negotiated is the version actually in use.
	Negotiated string
	// toolValidators holds each listed tool's compiled input/output
	// schema validators (schemacheck.go), keyed by tool name.
	toolValidators map[string]*toolSchemas
	// onElicit answers server-initiated requests.
	onElicit ElicitHandler
	// Rate limits on server-initiated requests (ratelimit.go): the
	// resolved limits, this session's sampling counter, and the shared
	// per-server counters (nil when the session names no server).
	reqLimits       RequestLimits
	serverName      string
	reqMu           sync.Mutex
	sessionSampling *windowCounter
	server          *ServerRequestLimiter

	// onURLElicitationRequired opens the URL elicitations a -32042
	// tools/call error names, when something (the daemon broker) can.
	onURLElicitationRequired URLElicitationHandler
	// onSessionSettled, when set, runs after a legacy session recovery
	// has fully reinitialised -- new session id AND the protocol state
	// finishLegacy installed from its answer. The transport's
	// session-adopted hook fires earlier, when the initialize response
	// headers arrive, so a consumer persisting session state (the
	// pool's upstream-session record) must read it from here, not from
	// the adoption moment, or it saves the old session's state against
	// the new id.
	onSessionSettled func()
	// notif holds notification handlers.
	notif Notifications
	// roots are the directories servers may work within.
	roots []Root
	// root is the scope-resolved workspace root this instance serves, named
	// at initialize when non-empty (decision 0004 §5).
	root string
	// clientName and clientVersion identify mcpx on every modern request.
	clientName, clientVersion string
	// metaVersion is the version stamped into each request's _meta. Empty
	// for a legacy connection, whose version was settled by the handshake.
	metaVersion string
	// Source says how Era was settled: SourceProbe, SourceCache or
	// SourceForced.
	Source string
	// CachedEraWrong is set when a cached era was tried first and the server
	// turned out to speak the other one.
	CachedEraWrong bool
	// modernVersions are the modern revisions this client offers, newest
	// first; ModernVersions unless a caller narrowed them.
	modernVersions []string
	// probeTimeout is how long server/discover may go unanswered on stdio
	// before initialize is sent alongside it.
	probeTimeout time.Duration
	// logLevel is the level stamped into each modern request's _meta; empty
	// means none, and a modern server then sends no log messages.
	logLevel       string
	legacyLogLevel string
	// relays are the calls in flight whose host asked for progress or log
	// messages, each with the progress token mcpx sent upstream for it.
	relays map[*Relay]*relayState
	// asked are the server's requests to us still being answered, by id
	// (compact JSON), so an inbound notifications/cancelled can stop one.
	asked    map[string]*askedReq
	relaySeq atomic.Int64
	// reinitGen counts completed legacy session recoveries so stale
	// server-initiated requests from a dead session are retired (#26626).
	reinitGen atomic.Uint64
	// reinitGate admits concurrent legacy sends and singleflights recovery.
	reinitGate legacySessionGate
	// resumedSession limits the cold-resume recovery to the first
	// application request. resumedFirstRequest stays set until that request
	// succeeds or its one recovery attempt is consumed.
	resumedSession      atomic.Bool
	resumedFirstRequest atomic.Bool
	// toolHeaders are each tool's x-mcp-header annotations, learned from
	// tools/list, for a modern connection over HTTP.
	toolHeaders map[string][]mcpheaders.Param
	// toolHints are each tool's readOnlyHint/idempotentHint annotations,
	// learned from tools/list, for the modern broken-stream re-issue
	// gate on tools/call: a call may be re-issued only when its tool
	// declared itself safe to repeat. Unlike toolHeaders this is not
	// gated on mirrorsHeaders -- the gate must work whether or not
	// header mirroring is on, and over every transport.
	toolHints map[string]toolHint
	// toolExec is each tool's execution.taskSupport declaration, learned
	// from the same tools/list snapshot as toolHints, for CallTool's
	// taskSupport "required" handling (tasks.go). A nil map means this
	// client has never listed, and its calls take the plain path.
	toolExec map[string]string
	// toolExecSeeded holds taskSupport declarations seeded from the
	// pool's cached catalogue (SeedToolExec) for tools this client has
	// not listed itself. It is tracked separately from toolExec so a
	// refreshed catalogue can replace earlier seeds -- a tool that
	// changed from optional to required must not keep the stale seeded
	// value -- while never overriding the client's own list, which
	// resolveTaskSupport consults first.
	toolExecSeeded map[string]string
	// invalidTools are tools excluded for invalid annotations, with why.
	invalidTools map[string]string
	// listen is the subscriptions/listen stream of a modern connection.
	listen *listener
	// Instructions is the free-text guidance a server returns from
	// initialize. Servers use it to explain conventions their schemas cannot:
	// chrome-devtools-mcp, for instance, describes how page ids are obtained.
	Instructions string
}

// Metadata returns one coherent, detached snapshot of the settled handshake.
func (c *Client) Metadata() ClientMetadata {
	c.metadataMu.RLock()
	defer c.metadataMu.RUnlock()
	return ClientMetadata{
		Era:          c.Era,
		Negotiated:   c.Negotiated,
		ServerInfo:   c.ServerInfo,
		Capabilities: cloneCapabilities(c.Capabilities),
		Instructions: c.Instructions,
		MetaVersion:  c.metaVersion,
	}
}

// publishMetadata replaces every handshake field while holding the lock used
// by Metadata, so readers see either the previous or the new handshake.
func (c *Client) publishMetadata(m ClientMetadata) {
	c.metadataMu.Lock()
	c.Era = m.Era
	c.Negotiated = m.Negotiated
	c.ServerInfo = m.ServerInfo
	c.Capabilities = cloneCapabilities(m.Capabilities)
	c.Instructions = m.Instructions
	c.metaVersion = m.MetaVersion
	c.metadataMu.Unlock()
}

func cloneCapabilities(in map[string]json.RawMessage) map[string]json.RawMessage {
	if in == nil {
		return nil
	}
	out := make(map[string]json.RawMessage, len(in))
	for name, value := range in {
		out[name] = append(json.RawMessage(nil), value...)
	}
	return out
}

// ServerInfo is the identity a server reports during initialize.
type ServerInfo struct {
	Name    string `json:"name"`
	Version string `json:"version"`
	Title   string `json:"title,omitempty"`
	// Instance is the serving process's unique instance identity, when
	// it reports one (mcpx does, in serverInfo.instance; #1877). It is
	// what lets a client tell "mcpx itself, this very daemon" apart
	// from "a different mcpx daemon" -- the name alone cannot.
	Instance string `json:"instance,omitempty"`
}

type initResult struct {
	ProtocolVersion string                     `json:"protocolVersion"`
	ServerInfo      ServerInfo                 `json:"serverInfo"`
	Capabilities    map[string]json.RawMessage `json:"capabilities"`
	Instructions    string                     `json:"instructions,omitempty"`
}

// Tool is one entry from tools/list.
type Tool struct {
	Name         string          `json:"name"`
	Title        string          `json:"title,omitempty"`
	Description  string          `json:"description,omitempty"`
	InputSchema  json.RawMessage `json:"inputSchema,omitempty"`
	OutputSchema json.RawMessage `json:"outputSchema,omitempty"`
	// Annotations are the behaviour hints a server attaches to a tool:
	// readOnlyHint, destructiveHint, idempotentHint, openWorldHint. They are
	// kept raw because mcpx forwards them unchanged and reads only the one
	// it acts on. Without them a client has nothing but the description to
	// decide whether a call is worth confirming.
	Annotations json.RawMessage `json:"annotations,omitempty"`
	// Execution carries taskSupport ("forbidden", "optional", "required"):
	// whether the tool may be run as a task. Kept raw and forwarded, so a
	// pass-through client sees what the upstream declared.
	Execution json.RawMessage `json:"execution,omitempty"`
	// Icons and Meta are carried, not read, so a host listing an upstream
	// through mcpx sees what the server published (#207).
	Icons json.RawMessage `json:"icons,omitempty"`
	Meta  json.RawMessage `json:"_meta,omitempty"`
}

// CacheHints is what a list result said about how long it may be cached
// (2026-07-28 ttlMs/cacheScope), aggregated across the list's pages.
//
// TTLMs is the minimum effective ttlMs across pages; an absent, zero, or
// negative value contributes zero. HasTTL reports whether any page was
// observed. FreshUntil is the earliest absolute per-page expiry. Private is
// true when any page declared cacheScope "private".
type CacheHints struct {
	TTLMs      int64
	HasTTL     bool
	Private    bool
	FreshUntil time.Time
}

// merge folds one page's hints into the aggregate. Every page contributes a
// freshness deadline: an absent, zero, or negative TTL expires at receipt.
func (h *CacheHints) merge(ttlMs *int64, cacheScope string, receivedAt time.Time) {
	effectiveTTL := int64(0)
	if ttlMs != nil && *ttlMs > 0 {
		effectiveTTL = *ttlMs
	}
	if !h.HasTTL || effectiveTTL < h.TTLMs {
		h.TTLMs = effectiveTTL
	}
	h.HasTTL = true
	deadline := receivedAt
	if effectiveTTL > 0 {
		maxMillis := int64((1<<63 - 1) / int64(time.Millisecond))
		if effectiveTTL > maxMillis {
			deadline = time.Unix(1<<62, 0)
		} else {
			deadline = receivedAt.Add(time.Duration(effectiveTTL) * time.Millisecond)
		}
	}
	if h.FreshUntil.IsZero() || deadline.Before(h.FreshUntil) {
		h.FreshUntil = deadline
	}
	if cacheScope == "private" {
		h.Private = true
	}
}

type toolsListResult struct {
	Tools      []Tool  `json:"tools"`
	NextCursor *string `json:"nextCursor,omitempty"`
	TTLMs      *int64  `json:"ttlMs,omitempty"`
	CacheScope string  `json:"cacheScope,omitempty"`
}

// toolHint is the pair of a tool's behaviour annotations the broken-stream
// re-issue gate reads: a tools/call may be repeated only when the tool
// declared itself read-only or idempotent.
type toolHint struct {
	readOnly   bool
	idempotent bool
}

// parseToolHint reads the hints out of a tool's raw Annotations. Anything
// unparseable or absent is no hint at all, which closes the gate.
func parseToolHint(raw json.RawMessage) toolHint {
	var a struct {
		ReadOnly   bool `json:"readOnlyHint"`
		Idempotent bool `json:"idempotentHint"`
	}
	_ = json.Unmarshal(raw, &a)
	return toolHint{readOnly: a.ReadOnly, idempotent: a.Idempotent}
}

// Resource is one entry from resources/list.
type Resource struct {
	URI         string `json:"uri,omitempty"`
	URITemplate string `json:"uriTemplate,omitempty"`
	Name        string `json:"name"`
	Description string `json:"description,omitempty"`
	MimeType    string `json:"mimeType,omitempty"`
	// The optional fields, carried rather than read: they were dropped on
	// parse, so no later layer could pass them on (#207).
	Title       string          `json:"title,omitempty"`
	Size        *int64          `json:"size,omitempty"`
	Annotations json.RawMessage `json:"annotations,omitempty"`
	Icons       json.RawMessage `json:"icons,omitempty"`
	Meta        json.RawMessage `json:"_meta,omitempty"`
}

type resourcesListResult struct {
	Resources  []Resource `json:"resources"`
	NextCursor *string    `json:"nextCursor,omitempty"`
	TTLMs      *int64     `json:"ttlMs,omitempty"`
	CacheScope string     `json:"cacheScope,omitempty"`
}

type resourceTemplatesListResult struct {
	ResourceTemplates []Resource `json:"resourceTemplates"`
	NextCursor        *string    `json:"nextCursor,omitempty"`
	TTLMs             *int64     `json:"ttlMs,omitempty"`
	CacheScope        string     `json:"cacheScope,omitempty"`
}

// Era is which protocol generation a server speaks.
type Era string

const (
	// EraLegacy establishes a session with an initialize handshake.
	// Everything published today.
	EraLegacy Era = "legacy"
	// EraModern carries the version on every request and has no handshake.
	EraModern Era = "modern"
)

// Preference controls which era to try first. The values are the canonical
// names of the upstream.protocol setting, which normalises its aliases
// (modern, legacy, force-legacy, ...) before a Preference is ever built.
type Preference string

const (
	// PreferLegacy tries initialize first and probes server/discover only
	// if that fails. Kept for a server known to be legacy but not worth
	// forcing: it saves the probe's round trip on every start.
	PreferLegacy Preference = "prefer-initialize"
	// PreferModern probes server/discover first and falls back to
	// initialize. The default, because it is what the 2026-07-28 transport
	// pages prescribe for a dual-era client, and because the era cache makes
	// its cost a one-time one per server configuration.
	PreferModern Preference = "prefer-discover"
	// ForceLegacy and ForceModern skip the fallback, for a server known to
	// be one or the other, or to diagnose which it is.
	ForceLegacy Preference = "force-initialize"
	ForceModern Preference = "force-discover"
	// PreferFollow is PreferModern for the server's own session, plus a
	// separate legacy session for callers that speak a legacy revision, so
	// a server that can only push requests to a legacy client still can.
	// The pool implements it; to NewWithOptions it means PreferModern.
	PreferFollow Preference = "follow"
)

// Where an era determination came from, as reported on Client.Source.
const (
	SourceProbe  = "probe"
	SourceCache  = "cache"
	SourceForced = "forced"
)

// New connects, discovering which era the server speaks.
func New(ctx context.Context, t Transport, clientName, clientVersion string) (*Client, error) {
	return NewWithPreference(ctx, t, clientName, clientVersion, PreferModern)
}

// NewWithPreference connects, trying the given era first.
//
// The fallback is what makes mcpx dual-era. A modern client against a legacy
// server fails, and a legacy client against a modern server fails; only
// something that can do both reaches the whole ecosystem.
func NewWithPreference(ctx context.Context, t Transport, clientName, clientVersion string, pref Preference) (*Client, error) {
	return newClient(ctx, t, Options{ClientName: clientName, ClientVersion: clientVersion, Preference: pref})
}

func newClient(ctx context.Context, t Transport, o Options) (*Client, error) {
	// A supervised child survives daemon attachments and may replay replies
	// buffered for the previous Client. Continue above every complete request
	// ID delivered to that child so no old reply can satisfy a fresh call.
	var requestIDBase int64
	if seeded, ok := t.(interface{ initialRequestID() int64 }); ok {
		requestIDBase = seeded.initialRequestID()
	}
	// Opt-in capture wraps the transport before the handshake, so the
	// recorded session starts at the first frame. Off by default, t
	// passes through untouched.
	t, rec := wrapCapture(t, o.TraceCapture)
	c := &Client{
		t:                        t,
		recorder:                 rec,
		pending:                  map[int64]chan *rpcResponse{},
		closeCh:                  make(chan struct{}),
		clientName:               o.ClientName,
		clientVersion:            o.ClientVersion,
		onElicit:                 o.OnServerRequest,
		onURLElicitationRequired: o.OnURLElicitationRequired,
		roots:                    append([]Root(nil), o.Roots...),
		root:                     o.Root,
		modernVersions:           o.ModernVersions,
		probeTimeout:             o.ProbeTimeout,
		loopDone:                 make(chan struct{}),
	}
	c.nextID.Store(requestIDBase)
	if len(c.modernVersions) == 0 {
		c.modernVersions = ModernVersions
	}
	if c.probeTimeout <= 0 {
		c.probeTimeout = defaults.UpstreamProbeTimeout
	}
	c.setupRequestLimits(o)
	go c.recvLoop()

	pref := o.Preference
	if pref == "" {
		pref = PreferModern
	}
	cached := o.Cached
	if pref == ForceLegacy || pref == ForceModern {
		// A forced era is an instruction, not a guess, so nothing learned
		// earlier may override it.
		cached = ""
	}
	// A cached era replaces the preference's order, not its fallback: the
	// cache is only ever a better first guess.
	switch cached {
	case EraLegacy:
		pref = PreferLegacy
	case EraModern:
		pref = PreferModern
	}

	var err error
	switch pref {
	case ForceLegacy:
		err = c.initializeLegacy(ctx, c.clientName, c.clientVersion)
	case ForceModern:
		err = c.probe(ctx, false)
	case PreferLegacy:
		err = c.legacyFirst(ctx)
	default:
		err = c.probe(ctx, true)
	}
	if err != nil {
		_ = c.Close()
		return nil, err
	}
	metadata := c.Metadata()
	if metadata.Era == EraModern {
		c.startListen()
	}
	switch {
	case o.Preference == ForceLegacy || o.Preference == ForceModern:
		c.Source = SourceForced
	case cached != "" && cached == metadata.Era:
		c.Source = SourceCache
	default:
		c.Source = SourceProbe
		c.CachedEraWrong = cached != ""
	}
	return c, nil
}

func (c *Client) initializeLegacy(ctx context.Context, clientName, clientVersion string) error {
	var ir initResult
	if err := c.call(ctx, "initialize", c.initializeParams(), &ir); err != nil {
		return fmt.Errorf("initialize: %w", legacyHTTPRefusal(err))
	}
	return c.finishLegacy(ctx, ir)
}

func (c *Client) initializeParams() json.RawMessage {
	params := map[string]any{
		"protocolVersion": ProtocolVersion,
		// Declared only where mcpx can actually deliver; see capabilities.
		"capabilities": c.capabilities(false),
		"clientInfo":   map[string]any{"name": c.clientName, "version": c.clientVersion},
	}
	// A scope-resolved instance tells the server which workspace it serves.
	// initialize params are extensible in every era, so both get the same
	// fields rather than growing per-server quirks (decision 0004 §5). An
	// instance with no root -- global scope, or a degraded resolution --
	// sends nothing and its initialize stays what it always was.
	if uri, name, ok := c.workspaceRoot(); ok {
		params["rootUri"] = uri
		params["workspaceFolders"] = []map[string]any{{"uri": uri, "name": name}}
	}
	raw, _ := json.Marshal(params)
	return raw
}

// workspaceRoot renders the instance root as the file:// URI and folder name
// initialize carries. ok is false when the instance serves no root.
func (c *Client) workspaceRoot() (uri, name string, ok bool) {
	if c.root == "" {
		return "", "", false
	}
	u := url.URL{Scheme: "file", Path: filepath.ToSlash(c.root)}
	return u.String(), filepath.Base(c.root), true
}

// finishLegacy records an initialize result and completes the handshake.
func (c *Client) finishLegacy(ctx context.Context, ir initResult) error {
	// Every legacy revision: if the client does not support the version
	// the server answered with, it SHOULD disconnect. Carrying on would mean
	// speaking a revision nobody agreed to.
	// https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#version-negotiation
	if !legacyVersion(ir.ProtocolVersion) {
		return &UnsupportedVersionError{Version: ir.ProtocolVersion, Supported: LegacyVersions}
	}
	c.publishMetadata(ClientMetadata{
		Era:          EraLegacy,
		Negotiated:   ir.ProtocolVersion,
		ServerInfo:   ir.ServerInfo,
		Capabilities: ir.Capabilities,
		Instructions: ir.Instructions,
	})

	if h, ok := c.t.(interface{ setNegotiated(string) }); ok {
		h.setNegotiated(ir.ProtocolVersion)
	}
	if err := c.notify(ctx, "notifications/initialized", json.RawMessage(`{}`)); err != nil {
		return fmt.Errorf("initialized notification: %w", err)
	}
	// The standalone GET stream arrived with Streamable HTTP (2025-03-26).
	if h, ok := c.t.(interface{ listen() }); ok && spec.AtOrAfter("2025-03-26")(ir.ProtocolVersion) {
		h.listen()
	}
	return nil
}

// LegacyVersions are the initialize-era revisions mcpx speaks as a client,
// oldest first.
var LegacyVersions = []string{"2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"}

func legacyVersion(v string) bool {
	for _, s := range LegacyVersions {
		if s == v {
			return true
		}
	}
	return false
}

// UnsupportedVersionError is an initialize answered with a version mcpx
// does not speak.
type UnsupportedVersionError struct {
	Version   string
	Supported []string
}

func (e *UnsupportedVersionError) Error() string {
	return fmt.Sprintf("the server chose protocol version %q, which mcpx does not speak (it speaks %v); disconnecting",
		e.Version, e.Supported)
}

// Supports reports whether the server advertised a capability.
func (c *Client) Supports(cap string) bool {
	_, ok := c.Metadata().Capabilities[cap]
	return ok
}

// contextReceiver is a transport that knows which request a frame arrived
// in answer to; see HTTPTransport.RecvContext.
type contextReceiver interface {
	RecvContext() ([]byte, context.Context, error)
}

func (c *Client) recvLoop() {
	defer close(c.loopDone)
	cr, _ := c.t.(contextReceiver)
	for {
		var (
			raw    []byte
			origin context.Context
			err    error
		)
		if cr != nil {
			raw, origin, err = cr.RecvContext()
		} else {
			raw, err = c.t.Recv()
		}
		if err != nil {
			if c.detaching.Load() {
				return
			}
			c.fail(err)
			return
		}
		// A 2025-03-26 server may batch; stdio hands the array over as one
		// line, and a line starting with '[' used to be dropped whole.
		if trimmed := bytes.TrimSpace(raw); len(trimmed) > 0 && trimmed[0] == '[' {
			var batch []json.RawMessage
			if json.Unmarshal(trimmed, &batch) == nil {
				for _, m := range batch {
					c.dispatch(origin, m)
				}
			}
			continue
		}
		c.dispatch(origin, raw)
	}
}

// dispatch routes one received message.
func (c *Client) dispatch(origin context.Context, raw []byte) {
	// A server-initiated request has an id AND a method. Matching only on
	// the id made such a frame look like a reply to nothing and dropped it,
	// so the server waited until the call timed out. The id is kept raw:
	// a server's ids are its own, and a string id is as valid as a number.
	var probe struct {
		ID     json.RawMessage `json:"id"`
		Method string          `json:"method"`
		Params json.RawMessage `json:"params"`
	}
	if json.Unmarshal(raw, &probe) == nil && probe.Method != "" {
		if len(probe.ID) > 0 && string(probe.ID) != "null" {
			// 2026-07-28 forbids answering a server's request; the earlier
			// revisions require it. Dropped only when 2026-07-28's rule
			// governs (see spec.Governs).
			if c.modernEra() == EraModern && spec.Current().Governs("2026-07-28") {
				// 2026-07-28 has no server-to-client requests: a server
				// asks through input_required results instead (SEP-2260,
				// SEP-2322). The stdio transport page says the client
				// MUST NOT answer one, so it is dropped unanswered --
				// while 2026-07-28 is held strictly (spec.lenient, #307).
				// Lenient, it is answered like any legacy server's, for
				// a server that has not caught up with its own revision.
				return
			}
			c.handleServerRequest(origin, probe.ID, probe.Method, probe.Params)
		} else {
			c.handleNotification(probe.Method, probe.Params)
		}
		return
	}

	var resp rpcResponse
	if err := json.Unmarshal(raw, &resp); err != nil {
		return // ignore malformed frames rather than killing the session
	}
	if resp.ID == nil {
		return
	}
	c.mu.Lock()
	ch, ok := c.pending[*resp.ID]
	if ok {
		delete(c.pending, *resp.ID)
	}
	c.mu.Unlock()
	if ok {
		ch <- &resp
	}
}

// ElicitHandler is called when a server asks a question. Nil means mcpx answers
// on the server's behalf, which it must do rather than ignore: a server that
// asks into silence waits until the call times out.
type ElicitHandler func(ctx context.Context, method string, params json.RawMessage) (any, error)

// SetElicitHandler installs the handler for server-initiated requests.
func (c *Client) SetElicitHandler(h ElicitHandler) {
	c.mu.Lock()
	c.onElicit = h
	c.mu.Unlock()
}

// URLElicitation is one entry of a -32042 (UrlElicitationRequired)
// error's data.elicitations: a URL-mode elicitation the server needs
// opened before the failed tool call can proceed (2025-11-25).
type URLElicitation struct {
	Mode          string `json:"mode"`
	URL           string `json:"url"`
	ElicitationID string `json:"elicitationId"`
	Message       string `json:"message"`
}

// URLElicitationHandler opens the URL elicitations a -32042 names. It
// reports true only when every entry was accepted; false or an error
// fails the call with no retry. A nil handler (the default) means
// -32042 propagates untouched, exactly as a client with nobody to open
// URLs behaved before this existed.
type URLElicitationHandler func(ctx context.Context, elicitations []URLElicitation) (bool, error)

// SetURLElicitationHandler installs the -32042 handler after connect.
func (c *Client) SetURLElicitationHandler(h URLElicitationHandler) {
	c.mu.Lock()
	c.onURLElicitationRequired = h
	c.mu.Unlock()
}

// SetSessionSettledHook installs the hook run after a legacy session
// recovery has fully reinitialised (see onSessionSettled).
func (c *Client) SetSessionSettledHook(fn func()) {
	c.mu.Lock()
	c.onSessionSettled = fn
	c.mu.Unlock()
}

// requestStateOf returns the requestState a -32042 error's data carries,
// the server's handle for the still-suspended call (#2897), or "".
func requestStateOf(err error) string {
	var re *rpcError
	if !errors.As(err, &re) {
		return ""
	}
	var d struct {
		RequestState string `json:"requestState"`
	}
	if json.Unmarshal(re.Data, &d) != nil {
		return ""
	}
	return d.RequestState
}

// MetaRequestState is the _meta key a -32042 requestState is echoed
// under on the retry (#2897). Repeated here rather than imported from
// mcpserver so the two halves of mcpx do not depend on each other.
// 2025-11-25 defines no requestState request parameter, so the token
// travels in _meta, the open extension object: a top-level field would
// fail strict schema validation of the retry frame.
const MetaRequestState = "dev.mcpx/requestState"

// withRequestState adds the requestState to a request's params _meta so
// the retry resumes the original call rather than starting a second
// one. A server that sent none (or params that are not an object) is
// left as is.
func withRequestState(params json.RawMessage, state string) json.RawMessage {
	if state == "" {
		return params
	}
	m := map[string]json.RawMessage{}
	if json.Unmarshal(params, &m) != nil {
		return params
	}
	b, err := json.Marshal(state)
	if err != nil {
		return params
	}
	meta := map[string]json.RawMessage{}
	if raw, ok := m["_meta"]; ok {
		_ = json.Unmarshal(raw, &meta)
	}
	meta[MetaRequestState] = b
	mb, err := json.Marshal(meta)
	if err != nil {
		return params
	}
	m["_meta"] = mb
	out, err := json.Marshal(m)
	if err != nil {
		return params
	}
	return out
}

// parseURLElicitations reads a -32042 error's data. ok is false for any
// malformed shape: unparseable data, an empty list, a non-url entry, or
// an entry with no elicitationId. In every such case the caller returns
// the original error unmodified, because guessing at a server's
// question is worse than failing its call.
func parseURLElicitations(data json.RawMessage) ([]URLElicitation, bool) {
	var d struct {
		Elicitations []URLElicitation `json:"elicitations"`
	}
	if len(data) == 0 || json.Unmarshal(data, &d) != nil || len(d.Elicitations) == 0 {
		return nil, false
	}
	for _, e := range d.Elicitations {
		if e.Mode != "url" || e.ElicitationID == "" {
			return nil, false
		}
	}
	return d.Elicitations, true
}

// handleServerRequest answers a request the server sent to us.
//
// Always answers a legacy server; a 2026-07-28 one has no business sending
// requests and is never answered (see dispatch). The alternative -- dropping what we do not understand --
// is what the old code did by accident, and it is indistinguishable from a
// hung server.
//
// origin is the context of the request the server asked in the course of,
// when the transport knows it; the handler sees its values (which call this
// is), not its deadline -- the answer has its own.
func (c *Client) handleServerRequest(origin context.Context, id json.RawMessage, method string, params json.RawMessage) {
	base := context.Background()
	if origin != nil {
		base = context.WithoutCancel(origin)
	}
	key := idKey(id)
	ctx, cancel := context.WithTimeout(base, defaults.ElicitHandlerTimeout)
	q := &askedReq{cancel: cancel, gen: c.reinitGen.Load()}
	c.mu.Lock()
	if c.asked == nil {
		c.asked = map[string]*askedReq{}
	}
	c.asked[key] = q
	c.mu.Unlock()
	go func() {
		defer cancel()

		result, rpcErr := c.answer(ctx, method, params)

		c.mu.Lock()
		if c.asked[key] == q {
			delete(c.asked, key)
		}
		cancelled := q.cancelled
		c.mu.Unlock()
		if cancelled {
			// The server withdrew the question: it expects no answer.
			return
		}
		if q.gen != c.reinitGen.Load() {
			// The session this question arrived on was replaced while
			// it was being answered (#26626). Sending the reply now
			// would put it on the replacement session, where the same
			// request id may already name a different question.
			return
		}

		reply := map[string]any{"jsonrpc": "2.0", "id": id}
		if rpcErr != nil {
			reply["error"] = rpcErr
		} else {
			reply["result"] = result
		}
		b, err := json.Marshal(reply)
		if err != nil {
			return
		}
		sctx, scancel := context.WithTimeout(context.Background(), defaults.UpstreamElicitReplyTimeout)
		defer scancel()
		_ = c.t.Send(sctx, b)
	}()
}

// askedReq is one server request being answered.
type askedReq struct {
	cancel    context.CancelFunc
	cancelled bool
	// gen is the legacy session generation the request arrived on
	// (Client.reinitGen at arrival). A recovery replaces the session
	// and retires every askedReq from an older generation, so a late
	// reply can never be sent on the replacement session, where the
	// server may already have reused the request id (#26626).
	gen uint64
}

// retireAsked cancels every server request still being answered from
// before the current session generation. Their handlers see their
// contexts end, they are marked cancelled so a handler that finishes
// anyway sends nothing, and they leave the asked map, so a
// notifications/cancelled for the old session's request cannot reach
// into the new session's bookkeeping.
func (c *Client) retireAsked() {
	gen := c.reinitGen.Load()
	c.mu.Lock()
	var stale []*askedReq
	for key, q := range c.asked {
		if q.gen != gen {
			q.cancelled = true
			delete(c.asked, key)
			stale = append(stale, q)
		}
	}
	c.mu.Unlock()
	for _, q := range stale {
		q.cancel()
	}
}

// idKey is a JSON-RPC id in a form two spellings of the same id share.
func idKey(id json.RawMessage) string {
	var v any
	if json.Unmarshal(id, &v) != nil {
		return string(id)
	}
	b, _ := json.Marshal(v)
	return string(b)
}

// cancelAsked stops the answer to a server request the server cancelled:
// the handler's context ends, and no response is sent. A cancellation for
// no request being answered -- unknown, already answered, or malformed -- is
// ignored, as the spec allows. The reason, if any, goes to OnWarning so it
// is logged.
func (c *Client) cancelAsked(params json.RawMessage) {
	var p struct {
		RequestID json.RawMessage `json:"requestId"`
		Reason    string          `json:"reason"`
	}
	if json.Unmarshal(params, &p) != nil || len(p.RequestID) == 0 {
		return
	}
	key := idKey(p.RequestID)
	c.mu.Lock()
	q := c.asked[key]
	if q != nil {
		q.cancelled = true
		delete(c.asked, key)
	}
	c.mu.Unlock()
	if q == nil {
		return
	}
	q.cancel()
	reason := "the server cancelled its request " + key
	if p.Reason != "" {
		reason += ": " + p.Reason
	}
	c.warn(Warning{Reason: reason})
}

// ServerMessage is a log line a server sent us.
//
// Servers emit these to explain what they are doing, and mcpx dropped every
// one. A server that logs "retrying against the replica" is telling you
// exactly why a call was slow, and losing it means diagnosing from the
// outside what was explained from the inside.
type ServerMessage struct {
	Level  string          `json:"level"`
	Logger string          `json:"logger,omitempty"`
	Data   json.RawMessage `json:"data,omitempty"`
}

// Progress is an update on a long operation.
type Progress struct {
	Token    any     `json:"progressToken"`
	Progress float64 `json:"progress"`
	Total    float64 `json:"total,omitempty"`
	Message  string  `json:"message,omitempty"`
}

// Notifications a caller may subscribe to.
type Notifications struct {
	// OnMessage receives a server's log lines.
	OnMessage func(ServerMessage)
	// OnProgress receives progress on a long call.
	OnProgress func(Progress)
	// OnListChanged fires when the server says its tools, resources or
	// prompts have changed. The kind is "tools", "resources" or "prompts".
	OnListChanged func(kind string)
	// OnResourceUpdated fires when a subscribed resource changes.
	OnResourceUpdated func(uri string)
	// OnElicitationComplete fires when a url-mode elicitation finishes out
	// of band -- the person came back from the browser. Without it the
	// caller waits for the deadline to find out something already happened.
	OnElicitationComplete func(id string)
	// OnWarning receives what mcpx noticed about a server that is not an
	// error: a tool excluded for invalid annotations, a listen stream the
	// server narrowed.
	OnWarning func(Warning)
}

// Subscribe installs notification handlers.
func (c *Client) Subscribe(n Notifications) {
	c.mu.Lock()
	c.notif = n
	c.mu.Unlock()
}

// handleNotification routes a server-initiated notification.
//
// Every one of these was previously discarded. They are the server
// explaining itself, and throwing that away means every diagnosis starts
// from the outside.
func (c *Client) handleNotification(method string, params json.RawMessage) {
	c.mu.Lock()
	n := c.notif
	l := c.listen
	c.mu.Unlock()
	if l != nil && !l.accepts(method, params) {
		return
	}
	if !c.relayNotification(method, params) {
		// Progress for no request in flight, or out of order, or too soon.
		return
	}

	switch method {
	case "notifications/cancelled":
		c.cancelAsked(params)
	case "notifications/message":
		if n.OnMessage == nil {
			return
		}
		var m ServerMessage
		if json.Unmarshal(params, &m) == nil {
			n.OnMessage(m)
		}
	case "notifications/progress":
		if n.OnProgress == nil {
			return
		}
		var p Progress
		if json.Unmarshal(params, &p) == nil {
			n.OnProgress(p)
		}
	case "notifications/tools/list_changed":
		c.invalidate("tools", n)
	case "notifications/resources/list_changed":
		c.invalidate("resources", n)
	case "notifications/prompts/list_changed":
		c.invalidate("prompts", n)
	case "notifications/elicitation/complete":
		if n.OnElicitationComplete == nil {
			return
		}
		var d struct {
			ElicitationID string `json:"elicitationId"`
		}
		if json.Unmarshal(params, &d) == nil && d.ElicitationID != "" {
			n.OnElicitationComplete(d.ElicitationID)
		}
	case "notifications/resources/updated":
		if n.OnResourceUpdated == nil {
			return
		}
		var u struct {
			URI string `json:"uri"`
		}
		if json.Unmarshal(params, &u) == nil && u.URI != "" {
			n.OnResourceUpdated(u.URI)
		}
	}
}

func (c *Client) invalidate(kind string, n Notifications) {
	if n.OnListChanged != nil {
		n.OnListChanged(kind)
	}
}

// CanSubscribeResources reports whether the server declared
// resources.subscribe. Without it neither era's mechanism does anything: a
// legacy server has no resources/subscribe to answer, and a modern one is
// never sent resourceSubscriptions it did not declare (see listener.filter).
func (c *Client) CanSubscribeResources() bool {
	return declares(c.Metadata().Capabilities, "resources", "subscribe")
}

// declares reports whether a capability object sets a boolean flag.
func declares(caps map[string]json.RawMessage, capability, flag string) bool {
	var v map[string]json.RawMessage
	if json.Unmarshal(caps[capability], &v) != nil {
		return false
	}
	var b bool
	_ = json.Unmarshal(v[flag], &b)
	return b
}

// SubscribeResource asks for notifications when a resource changes.
//
// The legacy revisions do this with resources/subscribe per URI. The modern
// one replaced it with the resourceSubscriptions filter of
// subscriptions/listen, so against a modern server this adds the URI to the
// connection's listen stream, which is reopened with the new filter.
func (c *Client) SubscribeResource(ctx context.Context, uri string) error {
	if c.modernEra() == EraModern {
		c.mu.Lock()
		l := c.listen
		c.mu.Unlock()
		if l != nil {
			l.set(uri, true)
		}
		return nil
	}
	params, _ := json.Marshal(map[string]string{"uri": uri})
	var out json.RawMessage
	return c.call(ctx, "resources/subscribe", params, &out)
}

// SubscribeResourceAfterRecovery sends one subscription request without
// attempting another session recovery. Pool recovery hooks use it while the
// recovered session is being settled, where recursively recovering would
// deadlock the in-progress recovery.
func (c *Client) SubscribeResourceAfterRecovery(ctx context.Context, uri string) error {
	if c.modernEra() == EraModern {
		c.mu.Lock()
		l := c.listen
		c.mu.Unlock()
		if l != nil {
			l.set(uri, true)
		}
		return nil
	}
	params, _ := json.Marshal(map[string]string{"uri": uri})
	_, _, err := c.roundTripOnceWithAdmission(ctx, "resources/subscribe", params, false)
	return err
}

// UnsubscribeResource stops notifications for a resource.
func (c *Client) UnsubscribeResource(ctx context.Context, uri string) error {
	if c.modernEra() == EraModern {
		c.mu.Lock()
		l := c.listen
		c.mu.Unlock()
		if l != nil {
			l.set(uri, false)
		}
		return nil
	}
	params, _ := json.Marshal(map[string]string{"uri": uri})
	var out json.RawMessage
	return c.call(ctx, "resources/unsubscribe", params, &out)
}

// ListResourceTemplates returns the server's parameterised resources.
func (c *Client) ListResourceTemplates(ctx context.Context) ([]Resource, error) {
	all, _, err := c.ListResourceTemplatesWithHints(ctx)
	return all, err
}

// ListResourceTemplatesWithHints is ListResourceTemplates plus the cache
// hints the server declared on the pages it returned. It pages like the
// other list calls (PG-07, #1924): templates past page 1 used to be
// silently dropped by the single unpaginated call this replaces.
func (c *Client) ListResourceTemplatesWithHints(ctx context.Context) ([]Resource, CacheHints, error) {
	var all []Resource
	var hints CacheHints
	var cursor *string
	for i := 0; i < defaults.ListPageLimit; i++ {
		var tres resourceTemplatesListResult
		if err := c.call(ctx, "resources/templates/list", pageParams(cursor), &tres); err != nil {
			return all, hints, err
		}
		hints.merge(tres.TTLMs, tres.CacheScope, time.Now())
		all = append(all, tres.ResourceTemplates...)
		next, more := c.nextPage(tres.NextCursor, cursor)
		if !more {
			break
		}
		cursor = &next
	}
	return all, hints, nil
}

// SetLogLevel asks the server to send messages at or above a level.
//
// Servers send nothing until asked, so a client that never calls this sees
// no log messages and concludes the server does not emit any.
//
// 2026-07-28 removed logging/setLevel: the level travels in each request's
// _meta, and a server MUST NOT log for a request that did not ask. So against
// a modern server this only records the level, and every later request
// carries it.
func (c *Client) SetLogLevel(ctx context.Context, level string) error {
	if c.modernEra() == EraModern {
		c.mu.Lock()
		c.logLevel = level
		c.mu.Unlock()
		return nil
	}
	if !c.Supports("logging") {
		return nil
	}
	params, _ := json.Marshal(map[string]string{"level": level})
	var out json.RawMessage
	if err := c.call(ctx, "logging/setLevel", params, &out); err != nil {
		return err
	}
	c.mu.Lock()
	c.legacyLogLevel = level
	c.mu.Unlock()
	return nil
}

// Root is a directory a server may work within.
type Root struct {
	URI  string `json:"uri"`
	Name string `json:"name,omitempty"`
}

// SetRoots declares the directories servers may operate on.
//
// Without this a filesystem server has no idea what it is allowed to touch
// and must be told through its own configuration, separately, in a second
// place that drifts from the first.
func (c *Client) SetRoots(roots []Root) {
	c.mu.Lock()
	c.roots = roots
	c.mu.Unlock()
}

func (c *Client) fail(err error) {
	c.mu.Lock()
	if c.closed {
		c.mu.Unlock()
		return
	}
	c.closed = true
	c.recvErr = err
	pending := c.pending
	c.pending = map[int64]chan *rpcResponse{}
	close(c.closeCh)
	c.mu.Unlock()

	for _, ch := range pending {
		ch <- &rpcResponse{Error: &rpcError{Code: -32000, Message: "connection closed: " + err.Error()}}
	}
}

// Done is closed when the session dies.
func (c *Client) Done() <-chan struct{} { return c.closeCh }

// Err returns the error that terminated the session, if any.
func (c *Client) Err() error {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.recvErr
}

// Alive reports whether the session is still usable.
func (c *Client) Alive() bool {
	select {
	case <-c.closeCh:
		return false
	default:
		return true
	}
}

func (c *Client) notify(ctx context.Context, method string, params json.RawMessage) error {
	b, err := json.Marshal(rpcRequest{JSONRPC: "2.0", Method: method, Params: params})
	if err != nil {
		return err
	}
	if c.modernEra() != EraModern && method != "notifications/initialized" {
		if err := c.reinitGate.acquireRead(ctx); err != nil {
			return err
		}
		var releaseOnce sync.Once
		release := func(legacySessionIdentity) {
			releaseOnce.Do(func() {
				c.reinitGate.releaseRead()
			})
		}
		defer release(legacySessionIdentity{})
		if admitted, ok := c.t.(interface {
			sendAdmitted(context.Context, []byte, func(legacySessionIdentity)) error
		}); ok {
			return admitted.sendAdmitted(ctx, b, release)
		}
		release(legacySessionIdentity{})
	}
	return c.t.Send(ctx, b)
}

func (c *Client) call(ctx context.Context, method string, params json.RawMessage, out any) error {
	return c.callReissue(ctx, method, params, out, true)
}

// callReissue is call with the caller's broken-stream re-issue policy:
// allowReissue says a modern request whose response stream broke
// unanswered may be sent once more with a fresh id. Every method allows
// it except a tools/call whose tool has not declared itself safe to
// repeat (see CallTool).
func (c *Client) callReissue(ctx context.Context, method string, params json.RawMessage, out any, allowReissue bool) error {
	version := c.Metadata().MetaVersion
	if version == "" {
		raw, err := c.roundTrip(ctx, method, params, allowReissue)
		if err != nil || out == nil {
			return err
		}
		return json.Unmarshal(raw, out)
	}

	// Modern: every request carries its own version and capabilities, and a
	// result may come back input_required -- answered here and retried, so
	// callers see only the final result, exactly as they would from a
	// legacy server that asked its questions on the wire.
	for round := 0; ; round++ {
		withMeta, err := c.withMeta(ctx, params, version)
		if err != nil {
			return err
		}
		raw, err := c.roundTrip(ctx, method, withMeta, allowReissue)
		if err != nil {
			return err
		}
		var ir inputRequired
		_ = json.Unmarshal(raw, &ir)
		switch {
		case ir.ResultType == "" || ir.ResultType == "complete" ||
			(ir.ResultType == "task" && method == "tools/call"):
			// "task" is a tools/call answer in the 2026-07-28 tasks
			// extension: a handle, returned raw so CallTool can poll
			// it (tasks.go). For every other method it stays invalid.
			// Absent means complete: an earlier revision's result, or a
			// server that left it out.
			if out == nil {
				return nil
			}
			return json.Unmarshal(raw, out)
		case ir.ResultType == "input_required":
		default:
			// "A resultType of any value unrecognized by the client MUST
			// be considered invalid." Treating it as complete would hand a
			// caller a result that means something mcpx does not know.
			// https://modelcontextprotocol.io/specification/2026-07-28/basic/index#resulttype
			return &InvalidResultError{Method: method, ResultType: ir.ResultType}
		}
		if round+1 >= maxInputRounds {
			return fmt.Errorf("%s: the server was still asking for input after %d rounds", method, maxInputRounds)
		}
		if params, err = c.resolveInput(ctx, params, ir); err != nil {
			return fmt.Errorf("%s: %w", method, err)
		}
	}
}

// isStreamLost reports whether err is the synthesized stream-lost error:
// codeStreamLost carrying the mcpxStreamLost data marker lost() stamps on
// it. The code alone does not identify it -- the receive loop's own
// -32000 "connection closed" (see fail) and any server-sent -32000 share
// the code and carry no marker, and neither may be re-issued: transport
// death is a different mechanism, and a server's own error is an answer.
// No message matching anywhere.
func isStreamLost(err error) bool {
	var re *rpcError
	if !errors.As(err, &re) || re.Code != codeStreamLost {
		return false
	}
	var data struct {
		StreamLost bool `json:"mcpxStreamLost"`
	}
	return json.Unmarshal(re.Data, &data) == nil && data.StreamLost
}

// roundTrip sends one request and returns its raw result.
//
// A legacy HTTP session the upstream has forgotten -- it restarted, and
// now answers a session-carrying request with 404 -- is recovered here,
// once: the dead session is forgotten, the client re-initializes, and the
// request is retried exactly once on the new session. The legacy
// revisions require exactly this: a client receiving 404 for a session
// MUST start a new session with an initialize carrying no session id.
// https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#session-management
// (#1637, Phase 1 of #1634.) Every other failure -- a 404 with no session
// held, a modern-era 404, a second 404 after recovery -- surfaces as it
// always has.
//
// On a modern connection a request whose response stream broke
// unanswered (isStreamLost) is re-issued exactly once with a fresh id,
// when allowReissue holds: 2026-07-28 has no resumption, so the broken
// request is the client's to send again or lose. A second stream-lost
// surfaces. Legacy keeps its resume() mechanism in the transport, and
// a caller cancellation is never re-issued. Each input_required round
// is its own call to roundTrip, so each round re-issues independently.
func (c *Client) roundTrip(ctx context.Context, method string, params json.RawMessage, allowReissue bool) (json.RawMessage, error) {
	resumedFirst := c.resumedFirstRequest.Load()
	recovered := false
	for attempt := 0; ; attempt++ {
		raw, usedSession, err := c.roundTripOnceWithIdentity(ctx, method, params)
		if err == nil {
			if resumedFirst {
				c.resumedFirstRequest.CompareAndSwap(true, false)
			}
			return raw, err
		}
		if c.sessionGone(err, method, resumedFirst) || (resumedFirst && c.sessionRejected(err)) {
			retry, didRecover, recoveryErr := c.reinitializeLegacy(ctx, usedSession, resumedFirst, !recovered)
			if recoveryErr != nil {
				return nil, recoveryErr
			}
			if !retry {
				return raw, err
			}
			recovered = recovered || didRecover
			if resumedFirst {
				c.resumedFirstRequest.CompareAndSwap(true, false)
				resumedFirst = false
			}
			continue
		}
		if resumedFirst {
			c.resumedFirstRequest.CompareAndSwap(true, false)
		}
		if attempt > 0 || !allowReissue || c.modernEra() != EraModern || ctx.Err() != nil || !isStreamLost(err) {
			return raw, err
		}
	}
}

// sessionGone reports whether err is the narrow recovery trigger: a
// request (never initialize itself; notifications never reach roundTrip)
// failed with HTTP 404 on a legacy-era connection.
func (c *Client) sessionGone(err error, method string, resumedFirst bool) bool {
	// Use the synchronized snapshot: a recovery may replace the handshake
	// while this check runs on a failed call.
	if method == "initialize" || c.modernEra() == EraModern {
		return false
	}
	if c.resumedSession.Load() && !resumedFirst {
		return false
	}
	var he *HTTPStatusError
	return errors.As(err, &he) && he.Status == http.StatusNotFound
}

func (c *Client) sessionRejected(err error) bool {
	var he *HTTPStatusError
	return errors.As(err, &he) && (he.Status == http.StatusUnauthorized || he.Status == http.StatusForbidden)
}

type legacySessionIdentity struct {
	id         string
	generation uint64
}

type legacySessionIdentityProvider interface {
	sessionIdentity() legacySessionIdentity
}

// reinitializeLegacy replaces a forgotten legacy session, singleflight
// across concurrent calls. The failed attempt's session identity, rather
// than a generation sampled before the request, decides whether another
// caller has already replaced it. The wait uses ctx so each caller can
// leave independently while another request initializes the replacement.
func (c *Client) reinitializeLegacy(ctx context.Context, used legacySessionIdentity, resumedFirst, allowInitialize bool) (bool, bool, error) {
	ft, ok := c.t.(interface{ forgetSession() bool })
	if !ok {
		return false, false, nil // stdio transports have no session to forget
	}
	if err := c.reinitGate.acquireWrite(ctx); err != nil {
		return false, false, err
	}
	defer c.reinitGate.releaseWrite()
	provider, ok := c.t.(legacySessionIdentityProvider)
	if !ok || used.id == "" {
		return false, false, nil
	}
	if provider.sessionIdentity() != used {
		return true, false, nil
	}
	if !allowInitialize {
		return false, false, nil
	}
	if c.resumedSession.Load() {
		if !resumedFirst || !c.resumedFirstRequest.CompareAndSwap(true, false) {
			return false, false, nil
		}
	}
	if !ft.forgetSession() {
		return false, false, nil
	}
	if err := c.initializeLegacy(ctx, c.clientName, c.clientVersion); err != nil {
		if ctx.Err() != nil {
			return false, false, ctx.Err()
		}
		return false, false, nil
	}
	c.mu.Lock()
	legacyLogLevel := c.legacyLogLevel
	loggingSupported := c.Supports("logging")
	c.mu.Unlock()
	if legacyLogLevel != "" && loggingSupported {
		params, _ := json.Marshal(map[string]string{"level": legacyLogLevel})
		if _, _, err := c.roundTripOnceWithAdmission(ctx, "logging/setLevel", params, false); err != nil {
			if ctx.Err() != nil {
				return false, false, ctx.Err()
			}
			return false, false, nil
		}
	}
	c.reinitGen.Add(1)
	// The replaced session's outstanding server requests are retired:
	// an old-generation answer must not cross into the new session
	// (#26626).
	c.retireAsked()
	c.resumedSession.Store(false)
	c.resumedFirstRequest.Store(false)
	// The recovery has settled: the new session's id and protocol state
	// are both installed, so a persistence consumer reading the session
	// now gets the pair that belongs together.
	c.mu.Lock()
	settled := c.onSessionSettled
	c.mu.Unlock()
	if settled != nil {
		settled()
	}
	// A restarted upstream's catalogue is not the cached one.
	c.mu.Lock()
	n := c.notif
	c.mu.Unlock()
	for _, kind := range []string{"tools", "resources", "prompts"} {
		c.invalidate(kind, n)
	}
	return true, true, nil
}

// allocateRequestID is shared by probes, subscriptions and ordinary calls.
func (c *Client) allocateRequestID() (int64, error) {
	// A supervised successor can inherit a child-supplied numeric watermark.
	// Never wrap it into negative IDs: another attachment would inherit the
	// same maximum and could reuse an ID still present in a delayed reply.
	var id int64
	for {
		base := c.nextID.Load()
		if base < 0 || base == math.MaxInt64 {
			return 0, errors.New("request ID space exhausted; restart supervised child")
		}
		id = base + 1
		if c.nextID.CompareAndSwap(base, id) {
			return id, nil
		}
	}
}

// roundTripOnce sends one request once and returns its raw result, with no
// recovery: both recoveries live in roundTrip, and the retries they make
// go through here so a call is never recovered twice.
func (c *Client) roundTripOnce(ctx context.Context, method string, params json.RawMessage) (json.RawMessage, error) {
	raw, _, err := c.roundTripOnceWithIdentity(ctx, method, params)
	return raw, err
}

func (c *Client) roundTripOnceWithIdentity(ctx context.Context, method string, params json.RawMessage) (json.RawMessage, legacySessionIdentity, error) {
	return c.roundTripOnceWithAdmission(ctx, method, params, method != "initialize")
}

func (c *Client) roundTripOnceWithAdmission(ctx context.Context, method string, params json.RawMessage, admit bool) (json.RawMessage, legacySessionIdentity, error) {
	var usedSession legacySessionIdentity
	legacyAdmission := admit && c.modernEra() != EraModern
	if legacyAdmission {
		if err := c.reinitGate.acquireRead(ctx); err != nil {
			return nil, usedSession, err
		}
		if provider, ok := c.t.(legacySessionIdentityProvider); ok {
			usedSession = provider.sessionIdentity()
		}
	}
	var releaseOnce sync.Once
	releaseGate := func() {
		if legacyAdmission {
			releaseOnce.Do(func() {
				c.reinitGate.releaseRead()
			})
		}
	}
	defer releaseGate()
	id, err := c.allocateRequestID()
	if err != nil {
		return nil, usedSession, err
	}
	ch := make(chan *rpcResponse, 1)

	c.mu.Lock()
	if c.closed {
		err := c.recvErr
		c.mu.Unlock()
		if err == nil {
			err = errors.New("client closed")
		}
		return nil, usedSession, err
	}
	c.pending[id] = ch
	c.mu.Unlock()

	b, err := json.Marshal(rpcRequest{JSONRPC: "2.0", ID: &id, Method: method, Params: params})
	if err != nil {
		return nil, usedSession, err
	}
	if legacyAdmission {
		if admitted, ok := c.t.(interface {
			sendAdmitted(context.Context, []byte, func(legacySessionIdentity)) error
		}); ok {
			err = admitted.sendAdmitted(ctx, b, func(identity legacySessionIdentity) {
				usedSession = identity
				releaseGate()
			})
		} else {
			releaseGate()
			err = c.t.Send(ctx, b)
		}
	} else {
		err = c.t.Send(ctx, b)
	}
	releaseGate()
	if err != nil {
		c.mu.Lock()
		delete(c.pending, id)
		c.mu.Unlock()
		if ctx.Err() != nil {
			// The HTTP transport's Send lasts until the response headers
			// arrive, so a server that is slow to start answering is timed
			// out here, not below -- and was never told.
			c.cancelled(method, id, ctx.Err())
		}
		return nil, usedSession, err
	}

	select {
	case <-ctx.Done():
		c.mu.Lock()
		delete(c.pending, id)
		c.mu.Unlock()
		c.cancelled(method, id, ctx.Err())
		return nil, usedSession, ctx.Err()
	case resp := <-ch:
		if resp.Error != nil {
			if ctx.Err() != nil && isStreamLost(resp.Error) {
				// The caller cancelled while the stream broke:
				// cancellation is the truthful outcome, and a
				// cancelled request is never re-issued.
				return nil, usedSession, ctx.Err()
			}
			return nil, usedSession, resp.Error
		}
		return resp.Result, usedSession, nil
	}
}

// Ping issues an MCP ping, used as a liveness probe.
//
// 2026-07-28 removed ping. Against a modern server the probe is
// server/discover instead, which every modern server MUST implement and
// which, like ping, does nothing but answer.
func (c *Client) Ping(ctx context.Context) error {
	if c.modernEra() == EraModern {
		return c.call(ctx, "server/discover", json.RawMessage(`{}`), nil)
	}
	return c.call(ctx, "ping", json.RawMessage(`{}`), nil)
}

// nextPage decides whether a list continues, and with which cursor.
//
// Every revision says a missing nextCursor is the end. 2026-07-28 adds that
// an empty string is a valid cursor -- "don't make any determination based
// on cursor value other than whether a non-null value was provided" -- so a
// modern server's "" means "ask again with ”". The legacy pages never said
// so, and a legacy server that serialises an unset cursor as "" means the
// end; asking again would loop until the page bound. A cursor that repeats
// the one just sent is also the end: following it is a loop by definition.
//
// https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/pagination#implementation-guidelines
func (c *Client) nextPage(next *string, sent *string) (string, bool) {
	if next == nil {
		return "", false
	}
	if *next == "" && c.modernEra() != EraModern {
		return "", false
	}
	if sent != nil && *sent == *next {
		return "", false
	}
	return *next, true
}

func pageParams(cursor *string) json.RawMessage {
	if cursor == nil {
		return json.RawMessage(`{}`)
	}
	b, _ := json.Marshal(map[string]string{"cursor": *cursor})
	return b
}

// ListTools returns every tool, following pagination cursors.
//
// On a modern connection over HTTP, a tool whose x-mcp-header annotations
// are invalid is left out: the transport page says a client MUST exclude it
// and SHOULD warn, so one bad definition cannot make its headers -- and so
// every call to it -- wrong.
func (c *Client) ListTools(ctx context.Context) ([]Tool, error) {
	all, _, err := c.ListToolsWithHints(ctx)
	return all, err
}

// ListToolsWithHints is ListTools plus the cache hints the server declared
// on the pages it returned.
func (c *Client) ListToolsWithHints(ctx context.Context) ([]Tool, CacheHints, error) {
	var all []Tool
	var hints CacheHints
	var cursor *string
	for i := 0; i < defaults.ListPageLimit; i++ {
		var res toolsListResult
		if err := c.call(ctx, "tools/list", pageParams(cursor), &res); err != nil {
			return all, hints, err
		}
		hints.merge(res.TTLMs, res.CacheScope, time.Now())
		all = append(all, res.Tools...)
		next, more := c.nextPage(res.NextCursor, cursor)
		if !more {
			break
		}
		cursor = &next
	}
	c.recordToolHints(all)
	checked := c.checkToolHeaders(c.checkToolSchemas(all))
	return checked, hints, nil
}

// recordToolHints retains each listed tool's behaviour annotations for
// the tools/call re-issue gate, replacing the previous snapshot whole,
// as checkToolHeaders does for toolHeaders -- but in every era and over
// every transport, since the gate is not a header-mirroring concern.
func (c *Client) recordToolHints(tools []Tool) {
	hints := make(map[string]toolHint, len(tools))
	execs := make(map[string]string, len(tools))
	for _, t := range tools {
		hints[t.Name] = parseToolHint(t.Annotations)
		execs[t.Name] = parseTaskSupport(t.Execution)
	}
	c.mu.Lock()
	c.toolHints = hints
	c.toolExec = execs
	c.mu.Unlock()
}

// SeedToolExec records taskSupport declarations learned elsewhere --
// the pool's cached catalogue -- for names the client has not listed
// itself. Pool.refreshSchemas lists on whichever instance the schema
// lease happens to hold; a session- or call-scoped serving client, or
// a restarted global instance behind a retained catalogue, may never
// have listed, and its snapshot would otherwise stay empty so a
// taskSupport-"required" tool silently took the plain path (#1556
// Codex review). The seeds live in their own map, replaced whole on
// every call as recordToolHints replaces the listed snapshot: the
// pool re-seeds from its current catalogue before every pooled call,
// so a refreshed catalogue must be able to replace an earlier seed (a
// tool redeclared from optional to required), while the client's own
// list -- consulted first by resolveTaskSupport -- is never touched.
func (c *Client) SeedToolExec(tools []Tool) {
	if len(tools) == 0 {
		return
	}
	seeded := make(map[string]string, len(tools))
	for _, t := range tools {
		seeded[t.Name] = parseTaskSupport(t.Execution)
	}
	c.mu.Lock()
	c.toolExecSeeded = seeded
	c.mu.Unlock()
}

// ListResources returns static resources plus resource templates.
func (c *Client) ListResources(ctx context.Context) ([]Resource, error) {
	all, _, err := c.ListResourcesWithHints(ctx)
	return all, err
}

// ListResourcesWithHints is ListResources plus the cache hints declared
// across BOTH lists it reads: resources/list pages and -- now paged, so
// templates past page 1 are no longer dropped -- resources/templates/list
// pages. A templates failure stays swallowed, as before, and a swallowed
// list contributes no hints.
func (c *Client) ListResourcesWithHints(ctx context.Context) ([]Resource, CacheHints, error) {
	var all []Resource
	var hints CacheHints
	var cursor *string
	for i := 0; i < defaults.ListPageLimit; i++ {
		var res resourcesListResult
		if err := c.call(ctx, "resources/list", pageParams(cursor), &res); err != nil {
			return all, hints, err
		}
		hints.merge(res.TTLMs, res.CacheScope, time.Now())
		all = append(all, res.Resources...)
		next, more := c.nextPage(res.NextCursor, cursor)
		if !more {
			break
		}
		cursor = &next
	}
	var tcursor *string
	for i := 0; i < defaults.ListPageLimit; i++ {
		var tres resourceTemplatesListResult
		if err := c.call(ctx, "resources/templates/list", pageParams(tcursor), &tres); err != nil {
			break
		}
		hints.merge(tres.TTLMs, tres.CacheScope, time.Now())
		all = append(all, tres.ResourceTemplates...)
		next, more := c.nextPage(tres.NextCursor, tcursor)
		if !more {
			break
		}
		tcursor = &next
	}
	return all, hints, nil
}

// Prompt is a reusable template a server offers.
//
// Prompts are the part of MCP that is not tools: a server saying "here is the
// wording that works for this" rather than "here is a function". A server
// that publishes a good one has encoded expertise that would otherwise have
// to be rediscovered by whoever writes the request.
type Prompt struct {
	Name        string           `json:"name"`
	Title       string           `json:"title,omitempty"`
	Description string           `json:"description,omitempty"`
	Arguments   []PromptArgument `json:"arguments,omitempty"`
	Icons       json.RawMessage  `json:"icons,omitempty"`
	Meta        json.RawMessage  `json:"_meta,omitempty"`
}

// PromptArgument is one substitution a prompt takes.
type PromptArgument struct {
	Name        string `json:"name"`
	Title       string `json:"title,omitempty"`
	Description string `json:"description,omitempty"`
	Required    bool   `json:"required,omitempty"`
}

type promptsListResult struct {
	Prompts    []Prompt `json:"prompts"`
	NextCursor *string  `json:"nextCursor"`
	TTLMs      *int64   `json:"ttlMs,omitempty"`
	CacheScope string   `json:"cacheScope,omitempty"`
}

// ListPrompts returns every prompt a server offers.
func (c *Client) ListPrompts(ctx context.Context) ([]Prompt, error) {
	all, _, err := c.ListPromptsWithHints(ctx)
	return all, err
}

// ListPromptsWithHints is ListPrompts plus the cache hints the server
// declared on the pages it returned.
func (c *Client) ListPromptsWithHints(ctx context.Context) ([]Prompt, CacheHints, error) {
	var all []Prompt
	var hints CacheHints
	var cursor *string
	for i := 0; i < defaults.ListPageLimit; i++ {
		var res promptsListResult
		if err := c.call(ctx, "prompts/list", pageParams(cursor), &res); err != nil {
			// A server without prompts answers method-not-found, which is an
			// absence rather than a failure. Treating it as an error would
			// make every listing fail on the majority of servers. Every
			// OTHER error is a real failure and surfaces (PG-07, #1924):
			// swallowing it made a broken server look prompt-less.
			var re *rpcError
			if errors.As(err, &re) && re.Code == -32601 {
				return all, hints, nil
			}
			return all, hints, err
		}
		hints.merge(res.TTLMs, res.CacheScope, time.Now())
		all = append(all, res.Prompts...)
		next, more := c.nextPage(res.NextCursor, cursor)
		if !more {
			break
		}
		cursor = &next
	}
	return all, hints, nil
}

// GetPrompt renders one prompt with its arguments filled in.
func (c *Client) GetPrompt(ctx context.Context, name string, args map[string]string) (json.RawMessage, error) {
	if args == nil {
		args = map[string]string{}
	}
	params, err := json.Marshal(map[string]any{"name": name, "arguments": args})
	if err != nil {
		return nil, err
	}
	var raw json.RawMessage
	if err := c.call(ctx, "prompts/get", params, &raw); err != nil {
		return nil, err
	}
	if err := ValidatePromptResult(raw); err != nil {
		return nil, fmt.Errorf("prompts/get %q: invalid result from upstream: %w", name, err)
	}
	return raw, nil
}

// toolCallReissueAllowed reports whether a broken tools/call to name may
// be re-issued: only when the tool's retained list-time annotations
// declare readOnlyHint or idempotentHint. It reads only what ListTools
// retained -- a client that has never listed has no retained annotations
// and does not re-issue, and an unknown or unannotated tool closes the
// gate too: re-issuing could execute the tool twice. (Deliberately no
// lazy list here: CallTool must not grow a tools/list round trip on
// servers that may never answer one. toolCallHeaders already lists on
// a modern HTTP connection before the first attempt, so the gate is
// computed after it.)
func (c *Client) toolCallReissueAllowed(name string) bool {
	c.mu.Lock()
	h, ok := c.toolHints[name]
	c.mu.Unlock()
	return ok && (h.readOnly || h.idempotent)
}

// urlElicitationRetry applies the bounded -32042 URL-elicitation
// recovery to one failed call (#2079): on a 2025-11-25 connection, a
// well-formed -32042 names URL elicitations the installed handler opens
// before the call can proceed. It reports retry=true when the handler
// accepted and the call should be re-issued once. Every other outcome
// returns the error to surface: the original error untouched when the
// fault is not a recoverable -32042 (wrong version, malformed data, no
// handler installed), the handler's own error when it fails, and a
// declined error when the elicitations were refused or expired.
func (c *Client) urlElicitationRetry(ctx context.Context, name string, err error) (bool, error) {
	var re *rpcError
	if err == nil || c.negotiatedVersion() != "2025-11-25" ||
		!errors.As(err, &re) || re.Code != codeURLElicitationRequired {
		return false, err
	}
	els, wellFormed := parseURLElicitations(re.Data)
	c.mu.Lock()
	h := c.onURLElicitationRequired
	c.mu.Unlock()
	if !wellFormed || h == nil {
		return false, err
	}
	accepted, herr := h(ctx, els)
	if herr != nil {
		return false, herr
	}
	if !accepted {
		return false, fmt.Errorf("mcpx: the URL elicitations required by tool %s were declined or expired", name)
	}
	return true, nil
}

// CallTool invokes a tool and returns the raw CallToolResult.
//
// A broken response stream re-issues the call once only when the tool's
// list-time annotations declare it read-only or idempotent (see
// toolCallReissueAllowed); every other method re-issues automatically.
//
// On a modern HTTP connection the tool's x-mcp-header parameters are
// mirrored into Mcp-Param-* headers. A -32020 HeaderMismatch then most
// likely means the tool's schema changed since it was listed, so the list is
// read again and the call retried once -- the transport page's SHOULD.
func (c *Client) CallTool(ctx context.Context, name string, args any) (json.RawMessage, error) {
	if args == nil {
		args = map[string]any{}
	}
	argsJSON, err := json.Marshal(args)
	if err != nil {
		return nil, err
	}
	if err := c.validateToolArgs(ctx, name, argsJSON); err != nil {
		return nil, err
	}
	// A tool that declared taskSupport "required" cannot be called the
	// plain way (tasks.go): legacy is task-augmented from the start;
	// modern is server-directed, so the plain call below runs and a
	// task answer is polled to its terminal result before returning.
	support := c.resolveTaskSupport(name)
	if support == taskSupportRequired && c.modernEra() == EraLegacy {
		raw, err := c.callToolAsLegacyTask(ctx, name, args)
		if err != nil {
			// A -32042 can surface from the task-augmented call itself
			// or from tasks/result at the end of the poll; it gets the
			// same one-shot URL-elicitation recovery as the plain path
			// below (#1556 Codex review).
			if retry, rerr := c.urlElicitationRetry(ctx, name, err); retry {
				raw, err = c.callToolAsLegacyTask(ctx, name, args)
			} else {
				err = rerr
			}
		}
		return raw, err
	}
	params, err := json.Marshal(map[string]any{"name": name, "arguments": args})
	if err != nil {
		return nil, err
	}
	params, done, err := c.beginRelay(relayFrom(ctx), params)
	if err != nil {
		return nil, err
	}
	defer done()
	// Fleet context (build 4/5, #14190): the originating queue task id
	// rides the legacy-era request's _meta directly (callReissue sends
	// legacy params without withMeta); on modern connections withMeta
	// repeats the same set-if-absent merge idempotently.
	params = withFleetMetaParams(params, ctx)
	var raw json.RawMessage
	allowReissue := false
	retried32042 := false
	for attempt := 0; ; attempt++ {
		hctx, err := c.toolCallHeaders(ctx, name, args, attempt > 0)
		if err != nil {
			return nil, err
		}
		// Fleet headers ride Streamable HTTP above the Mcp-Param-*
		// headers toolCallHeaders just set; withFleetHeaders merges,
		// never overwriting an explicit per-request header.
		hctx = withFleetHeaders(hctx)
		// Re-evaluate after toolCallHeaders on every attempt. A
		// header-mismatch retry refreshes tools/list and may replace the
		// annotations that determine whether re-issuing is safe.
		allowReissue = c.toolCallReissueAllowed(name)
		err = c.callReissue(hctx, "tools/call", params, &raw, allowReissue)
		var re *rpcError
		if attempt == 0 && errors.As(err, &re) && re.Code == codeHeaderMismatch && c.mirrorsHeaders() {
			continue
		}
		// A -32042 on a 2025-11-25 connection names URL elicitations to
		// open before the call can proceed (#2079). The retry is gated
		// on its own flag, not the attempt index: the -32020 continue
		// above already spends attempts, and the -32042 retry must
		// happen exactly once regardless.
		if !retried32042 && err != nil {
			retry, rerr := c.urlElicitationRetry(ctx, name, err)
			if retry {
				retried32042 = true
				params = withRequestState(params, requestStateOf(err))
				continue
			}
			err = rerr
		}
		if err != nil {
			return nil, err
		}
		// Any modern task answer is polled to its terminal result, not
		// only a required tool's: advertising the tasks extension lets
		// the server answer an optional tool with a task past its eager
		// window, and the handle is not the tool's result.
		if c.modernEra() == EraModern && isTaskResult(raw) {
			raw, err = c.finishModernTask(ctx, name, raw)
			if err != nil {
				return nil, err
			}
		}
		c.checkToolOutput(ctx, name, raw)
		return raw, nil
	}
}

// ReadResource reads a resource URI.
//
// A missing resource is -32002 in the legacy revisions and -32602 in
// 2026-07-28, where clients SHOULD also accept -32002. Either is returned as
// a ResourceNotFoundError so a caller can tell "no such thing"
// from "the server failed".
func (c *Client) ReadResource(ctx context.Context, uri string) (json.RawMessage, error) {
	params, _ := json.Marshal(map[string]string{"uri": uri})
	var raw json.RawMessage
	if err := c.call(ctx, "resources/read", params, &raw); err != nil {
		var re *rpcError
		if errors.As(err, &re) && (re.Code == codeResourceNotFound || (re.Code == codeInvalidParams && c.modernEra() == EraModern)) {
			return nil, &ResourceNotFoundError{URI: uri, err: re}
		}
		return nil, err
	}
	if err := ValidateResourceResult(raw); err != nil {
		return nil, fmt.Errorf("resources/read %q: invalid result from upstream: %w", uri, err)
	}
	return raw, nil
}

const (
	// codeURLElicitationRequired is -32042 UrlElicitationRequired
	// (2025-11-25): the tool call needs the URL-mode elicitations in
	// the error's data opened before it can proceed.
	codeURLElicitationRequired = -32042
	codeResourceNotFound       = -32002
	// codeMissingCapability is MissingRequiredClientCapability,
	// 2026-07-28. The ask seam mints it when no answerer is present for
	// the audience a question routes to (#2438): the request cannot be
	// served without an audience, so the server learns that instead of
	// waiting out a TTL.
	codeMissingCapability = -32021
	codeInvalidParams     = -32602
	codeInternalError     = -32603
	// codeUserRejected is the code the sampling error table assigns to a
	// person refusing a sampling request (2025-11-25 client/sampling
	// error handling: "User rejected sampling request: -1"). It is not a
	// JSON-RPC reserved code; the specification spends it on exactly
	// this refusal, so an upstream can tell "the user said no" apart
	// from an internal failure and not retry.
	codeUserRejected = -1
)

// CodedError is a handler error that carries the JSON-RPC code it must
// reach the upstream as. Client.answer recognises it (errors.As, so a
// wrapped CodedError counts) and relays its code and message instead of
// flattening every handler failure to -32603. Producers that know which
// spec-assigned code their failure is -- the daemon's sampling broker
// path, Phase 2's content validator -- return this type; everything
// untyped keeps the -32603 wrap.
type CodedError struct {
	Code    int
	Message string
	// Data is the JSON-RPC error data member, when the code has one the
	// client acts on -- a -32021's requiredCapabilities (#2438). Empty
	// for every code that carries only a sentence.
	Data json.RawMessage
}

func (e *CodedError) Error() string { return e.Message }

// RPCCode is the JSON-RPC error code this failure stands for, matching
// the InvalidParamsError precedent: surfaces that translate generic
// errors check for it by interface, with no import cycle.
func (e *CodedError) RPCCode() int { return e.Code }

// RPCData is the error's data member, for the codes that carry one.
func (e *CodedError) RPCData() json.RawMessage { return e.Data }

// MissingCapabilityError is -32021 MissingRequiredClientCapability,
// naming the capabilities the request cannot be served without. The ask
// seam uses it when no answerer is present for the audience a question
// routes to: an unmade request the server should not wait on (#2438).
func MissingCapabilityError(message string, required map[string]any) *CodedError {
	data, _ := json.Marshal(map[string]any{"requiredCapabilities": required})
	return &CodedError{Code: codeMissingCapability, Message: message, Data: data}
}

// NewCodedError builds a CodedError for a spec-assigned code with no
// dedicated constructor below.
func NewCodedError(code int, message string) *CodedError {
	return &CodedError{Code: code, Message: message}
}

// UserRejectedError is a sampling request refused by the person or
// agent answering it (decline or cancel): code -1, per the 2025-11-25
// sampling error table.
func UserRejectedError(message string) *CodedError {
	return &CodedError{Code: codeUserRejected, Message: message}
}

// ToolShapeError is a sampling message or result whose content breaks
// the tool-use/tool-result shape rules: code -32602 (Invalid params),
// per the same table. Defined here for Phase 2 of #1834 (#1836), whose
// validator raises it; Phase 1 adds no content checks.
func ToolShapeError(message string) *CodedError {
	return &CodedError{Code: codeInvalidParams, Message: message}
}

// InternalError is a failure that is mcpx's own: code -32603, but as a
// typed error so the message wording (e.g. naming a broker expiry) is
// chosen by the producer, not reconstructed downstream.
func InternalError(message string) *CodedError {
	return &CodedError{Code: codeInternalError, Message: message}
}

// ResourceNotFoundError is a resources/read of a URI the server does not
// have.
type ResourceNotFoundError struct {
	URI string
	err *rpcError
}

func (e *ResourceNotFoundError) Error() string {
	return fmt.Sprintf("resource not found: %s (%v)", e.URI, e.err)
}

func (e *ResourceNotFoundError) Unwrap() error { return e.err }

// InvalidResultError is a modern result whose resultType mcpx does not
// recognise.
type InvalidResultError struct {
	Method, ResultType string
}

func (e *InvalidResultError) Error() string {
	return fmt.Sprintf("%s: the server returned resultType %q, which mcpx does not recognise; the result is invalid",
		e.Method, e.ResultType)
}

// Close terminates the session.
func (c *Client) Close() error {
	// Through fail, so what is in flight is answered. Close used to mark the
	// client closed on its own, and fail -- the only thing that answers
	// pending requests -- then saw it closed and returned early: every call
	// waiting on a server being shut down sat until its own deadline.
	c.fail(errors.New("closed by client"))
	return c.t.Close()
}

// MarkRestartIntent marks this client's transport as closing for a daemon
// restart rather than an explicit session end (#1414). A transport that can
// resume its upstream session then keeps it alive for the next daemon process
// instead of ending it in Close.
func (c *Client) MarkRestartIntent() {
	if m, ok := c.t.(interface{ MarkRestartIntent() }); ok {
		m.MarkRestartIntent()
	}
}

// CallTimeout is a convenience wrapper applying a deadline.
func (c *Client) CallTimeout(parent context.Context, d time.Duration, name string, args any) (json.RawMessage, error) {
	ctx, cancel := context.WithTimeout(parent, d)
	defer cancel()
	return c.CallTool(ctx, name, args)
}
