// Package cli implements the mcpx command line.
package cli

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/events"
	"io"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/daemon"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// Client talks to the daemon over its unix socket, starting one if needed.
type Client struct {
	paths daemon.Paths
	hc    *http.Client
	cfg   string
	// endpoint is empty for the local socket, or a base URL for a daemon
	// somewhere else.
	endpoint string
	// ssh, when set, is the ssh:// endpoint this client dials; sshURL is
	// the endpoint as the user wrote it, which is what errors report (the
	// http URL the transport uses is an internal placeholder).
	ssh    *daemon.SSHEndpoint
	sshURL string
	// lazySocket, for an in-process (inline) client, opens the daemon's
	// socket on first use and returns its path. Inline mode creates no
	// socket for its own calls; only a script — a child process, which
	// cannot share the in-process transport — needs one, so the socket
	// is opened lazily by Socket.
	lazySocket func() (string, error)
	socketOnce sync.Once
	socketPath string
	// dialSocket is the socket the local transport actually dials,
	// resolved once at construction through the info record
	// (Paths.ClientSocket, #1886): the computed Paths.Socket is only a
	// hint, and a daemon whose state path was too long for sun_path
	// bound somewhere else and wrote the real path in its record.
	dialSocket string
	// resolveSocket marks a client built for its own daemon with no
	// explicit endpoint: both its transport and Socket() re-resolve
	// through ClientSocket at use time, so a replacement daemon
	// EnsureDaemon spawns on a different socket is followed, not just
	// dialled (Codex round 2 on PR #2561). Explicit unix:// endpoints
	// leave it false — that target was chosen by the caller (e.g. a
	// record-targeted client in stop --all) and must not be overridden
	// by MCPX_SOCKET or a later record.
	resolveSocket bool
	// set is this process's resolved configuration.
	set *settings.Set
	// authToken, when authResolved is true, is the bearer token of THIS
	// client's target daemon, resolved from the target's own
	// configuration (targetBearerToken). Record-targeted clients
	// (stop --all, daemons) talk to daemons other projects configured;
	// their token is that daemon's, not the invoking project's.
	authToken    string
	authResolved bool
	// callSettings is the JSON header carrying whatever call-scoped settings
	// this invocation actually chose. Computed once: it cannot change within
	// a run, and recomputing it per request would put a schema walk on the
	// path of every call.
	callSettings string
}

// clientSettings is the resolved configuration a client should use.
//
// Read through the package-level App the script resolver already uses,
// because a client is built from several places that do not carry one and
// threading it through every call site would be a wide change for one map
// lookup. A process that never set one -- a test -- gets the declared
// defaults, which is the right answer rather than a nil dereference.
func clientSettings() *settings.Set {
	if plumbingApp != nil {
		return plumbingApp.Settings()
	}
	sch, err := settings.New(settings.Registry())
	if err != nil {
		panic("mcpx: settings registry is invalid: " + err.Error())
	}
	return settings.NewSet(sch)
}

// callHeader is the call-scoped settings this client should send.
//
// Only what somebody actually set: sending a default would make it
// indistinguishable, at the daemon, from a deliberate choice, and the daemon
// would then prefer a client's inherited default over its own configured
// value.
func callHeader(set *settings.Set) string {
	ov := map[string]string{}
	for _, decl := range set.Schema().All() {
		// CallRequest settings ride along too: pool.callTimeout is the
		// daemon's ceiling, but a caller may ask for a shorter call
		// (#1864 item 4); the daemon clamps the request to its own value.
		if decl.Scope != settings.ScopeCall && !decl.CallRequest {
			continue
		}
		v, ok := set.Value(decl.Path)
		if !ok || v.Origin.Layer == settings.LayerDefault {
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

// authorize attaches the configured daemon bearer token to a request
// (#1975): the same transport.bearerToken setting the daemon checks,
// resolved from this client's own settings (environment or config), so
// a caller and its daemon agree by construction. A daemon-authenticated
// /mcp request can carry its validated key for a nested local call, keeping
// the caller's ceiling across that boundary. Unset, no header -- the
// request is byte-for-byte what it was before the setting existed.
func (c *Client) authorize(req *http.Request) {
	tok := daemon.BearerToken(c.set)
	if c.authResolved {
		tok = c.authToken
	}
	if delegated, ok := daemon.KeyCredentialFrom(req.Context()); ok {
		// A keyed /mcp request that calls back through this local daemon
		// client must keep the same identity; otherwise the nested /v1
		// request would inherit the daemon's broader transport token.
		tok = delegated
	}
	if tok != "" {
		req.Header.Set("Authorization", "Bearer "+tok)
	}
}

// targetBearerToken resolves the bearer token of the daemon a client
// targets through configPath (#1975, Codex on PR #2711). Clients built
// for a recorded daemon -- stop --all, daemons -- construct through
// NewClientAt with that daemon's config path, but a token resolved
// from the invoking project's settings is the wrong credential for
// another project's daemon: the probe 401s, stop silently skips a
// live daemon, and daemons reports it stopped.
//
// Resolution mirrors the daemon's own: the target's configuration
// CHAIN, then the environment. The chain matters: a daemon started
// with ordinary discovery inherits the setting from a parent or user
// config when its nearest file does not carry it, so resolving only
// the recorded file would miss the inherited token and 401 the
// daemon's own ordinary clients (Codex on PR #2711, round on
// d02a018d). An invocation-scoped token in the client's own settings
// (environment, preset, flag or runtime layer -- anything but a
// file) still wins: it is the token this process was told to use. A
// token only the invoking project's file carries is NOT sent: the
// target daemon never saw it.
//
// Best effort by design: an unreadable target file resolves to no
// token rather than failing a fleet-wide listing or stop.
func targetBearerToken(configPath string, own *settings.Set) (string, bool) {
	if v, ok := own.Value(daemon.BearerTokenSetting); ok &&
		v.Origin.Layer != settings.LayerFile && v.Origin.Layer != settings.LayerDefault {
		return v.Raw, true
	}
	sch, err := settings.New(settings.Registry())
	if err != nil {
		return "", false
	}
	set := settings.NewSet(sch)
	files := targetConfigFiles(configPath)
	for i, path := range files {
		doc, rerr := readJSONFile(path)
		if rerr != nil {
			continue
		}
		if aerr := sch.ApplyFile(set, doc, path, i); aerr != nil {
			return "", false
		}
	}
	if eerr := sch.ApplyEnv(set, settings.Environ()); eerr != nil {
		return "", false
	}
	return daemon.BearerToken(set), true
}

// targetConfigFiles is the farthest-first file list a target daemon's
// settings resolve from: the discovery chain of the recorded file's
// directory (the walk the daemon itself was found by), with the
// recorded file appended as the nearest layer when discovery cannot
// see it (an MCPX_CONFIG bypass names a file outside the walk).
func targetConfigFiles(configPath string) []string {
	var files []string
	if chain, _, err := config.ResolveChainFrom(filepath.Dir(configPath)); err == nil {
		for i := len(chain) - 1; i >= 0; i-- {
			if _, serr := os.Stat(chain[i]); serr == nil {
				files = append(files, chain[i])
			}
		}
	}
	found := false
	for _, f := range files {
		if f == configPath {
			found = true
		}
	}
	if !found {
		files = append(files, configPath)
	}
	return files
}

// NewClient builds a socket-backed API client.
func NewClient(paths daemon.Paths, configPath string) *Client {
	return NewClientAt(paths, configPath, "")
}

// NewClientAt targets a specific daemon.
//
// An empty endpoint means the local unix socket, which is the case that
// matters for speed: no network stack, no port, and the filesystem
// permissions are the access control.
//
// A URL points somewhere else -- another machine on a VPN, a container, a
// shared daemon for a team. The whole API is already HTTP over that socket,
// so pointing it at a real address costs nothing in code and was only ever
// prevented by the dialler being hardcoded.
func NewClientAt(paths daemon.Paths, configPath, endpoint string) *Client {
	return NewClientAtWithSettings(paths, configPath, endpoint, clientSettings())
}

// NewClientAtWithSettings targets a specific daemon with an explicit setting
// view. It is also the seam for callers that already resolved client settings.
func NewClientAtWithSettings(paths daemon.Paths, configPath, endpoint string, set *settings.Set) *Client {
	c := &Client{paths: paths, cfg: configPath, set: set,
		callSettings: callHeader(set),
		endpoint:     strings.TrimRight(endpoint, "/")}
	if configPath != "" {
		c.authToken, c.authResolved = targetBearerToken(configPath, set)
	}
	timeout := set.Duration("http.requestTimeout")
	idle := set.Duration("http.idleConnTimeout")

	if c.endpoint == "" {
		c.dialSocket = paths.ClientSocket()
		c.resolveSocket = true
		c.hc = &http.Client{
			Timeout: timeout,
			Transport: &http.Transport{
				DialContext: func(ctx context.Context, _, _ string) (net.Conn, error) {
					// Resolve at dial time, not once at construction
					// (#1886, Codex on PR #2561): a client built while
					// a stale info record names a dead daemon's socket
					// must follow the replacement EnsureDaemon starts,
					// which binds the computed path and republishes the
					// record. ClientSocket's fast path costs one stat
					// when the computed socket is already live.
					sock := paths.ClientSocket()
					var d net.Dialer
					return d.DialContext(ctx, "unix", sock)
				},
				// No connection is kept between calls. A takeover closes
				// the old daemon's idle connections; a client that reused
				// one could send into it just as it closed, and a POST is
				// not retried by the transport once its bytes are written.
				// A fresh connection is queued for the successor instead.
				DisableKeepAlives: true,
				MaxIdleConns:      set.Int("http.idleConns"),
				IdleConnTimeout:   idle,
			},
		}
		return c
	}

	// A remote endpoint may also be a socket path, written as a URL, because
	// "which socket" is a question somebody will have on a machine running
	// two daemons.
	if sock, ok := strings.CutPrefix(c.endpoint, "unix://"); ok {
		c.endpoint = ""
		c.dialSocket = sock
		c.hc = &http.Client{
			Timeout: timeout,
			Transport: &http.Transport{
				DialContext: func(ctx context.Context, _, _ string) (net.Conn, error) {
					var d net.Dialer
					return d.DialContext(ctx, "unix", sock)
				},
				MaxIdleConns: set.Int("http.idleConns"), IdleConnTimeout: idle,
			},
		}
		return c
	}
	// An ssh:// endpoint (issue #1880) tunnels the same HTTP API through
	// the operator's own ssh, so a remote daemon needs no listening port
	// and no new credential. The system ssh binary is the transport: its
	// agent, ssh_config, known_hosts and bastion rules already describe
	// who may reach that host.
	if ep, isSSH, perr := daemon.ParseSSHEndpoint(c.endpoint); isSSH {
		c.ssh = &ep
		c.sshURL = ep.String()
		dialer := daemon.NewSSHDialer(ep)
		var dial func(context.Context, string, string) (net.Conn, error)
		if perr != nil {
			dial = func(context.Context, string, string) (net.Conn, error) { return nil, perr }
		} else {
			dial = dialer.DialContext
		}
		c.endpoint = "http://" + dialer.Address()
		c.hc = &http.Client{
			Timeout: timeout,
			Transport: &http.Transport{
				DialContext: dial,
				// One ssh process per connection, reused while it lives:
				// starting ssh costs a handshake, so it is worth keeping
				// an idle one exactly as a VPN endpoint is.
				MaxIdleConns:        set.Int("http.remoteIdleConns"),
				MaxIdleConnsPerHost: set.Int("http.remoteIdleConns"),
				IdleConnTimeout:     idle,
			},
		}
		return c
	}
	// A tsnet:// endpoint names a daemon by tailnet identity (#1967). The
	// client joins the tailnet as an ephemeral node to dial it; there is
	// no address to fall back to, and the dialer says so when it cannot
	// join (no TS_AUTHKEY) instead of retrying the name as plain TCP.
	if host, port, isTSNet, perr := daemon.ParseTSNetEndpoint(c.endpoint); isTSNet {
		dialer := daemon.NewTSNetDialer("mcpx-client", set.Duration("daemon.tsnetUpTimeout"))
		dial := dialer.DialContext
		if perr != nil {
			dial = func(context.Context, string, string) (net.Conn, error) { return nil, perr }
		}
		c.endpoint = "http://" + net.JoinHostPort(host, strconv.Itoa(port))
		c.hc = &http.Client{
			Timeout: timeout,
			Transport: &http.Transport{
				DialContext:         dial,
				MaxIdleConns:        set.Int("http.remoteIdleConns"),
				MaxIdleConnsPerHost: set.Int("http.remoteIdleConns"),
				IdleConnTimeout:     idle,
			},
		}
		return c
	}
	c.hc = &http.Client{
		Timeout: timeout,
		Transport: &http.Transport{
			// Keep-alive matters far more over a network than it does over a
			// socket: without it every call pays a handshake, which on a VPN
			// is most of the latency.
			MaxIdleConns:        set.Int("http.remoteIdleConns"),
			MaxIdleConnsPerHost: set.Int("http.remoteIdleConns"),
			IdleConnTimeout:     idle,
			ForceAttemptHTTP2:   true,
		},
	}
	return c
}

// NewInProcessClient builds a client whose daemon is hosted in this
// process: rt carries its requests to the daemon's handler directly, so
// no connection is dialled and no socket exists for the client's own
// calls. lazySocket opens the daemon's real socket if something — a
// script — asks for it through Socket.
func NewInProcessClient(paths daemon.Paths, configPath string, rt http.RoundTripper, lazySocket func() (string, error)) *Client {
	c := NewClient(paths, configPath)
	c.hc.Transport = rt
	c.lazySocket = lazySocket
	return c
}

// Socket is the unix socket this client is actually using, or "" when the
// daemon is somewhere else.
//
// Remote reports whether this client talks to a daemon it cannot start.
//
// Asked of the connection rather than recomputed from the configuration.
// Inline mode listens on a private temporary socket, so deriving the path
// from the config key gave the wrong answer -- and an empty one, which the
// generated client turned into "cannot reach the mcpx daemon at ".
func (c *Client) Socket() string {
	if c.lazySocket != nil {
		c.socketOnce.Do(func() {
			if p, err := c.lazySocket(); err == nil {
				c.socketPath = p
			}
		})
		return c.socketPath
	}
	if c.endpoint != "" {
		return ""
	}
	if c.resolveSocket {
		// Re-resolve, like the transport does at dial time: a stale
		// record may have named a dead daemon whose replacement bound
		// a different socket, and commands.go exports this value as
		// MCPX_SOCKET for scripts — a cached construction-time path
		// would send them to the dead socket (Codex round 2, #2561).
		if s := c.paths.ClientSocket(); s != "" {
			return s
		}
	}
	if c.dialSocket != "" {
		return c.dialSocket
	}
	return c.paths.Socket
}

func (c *Client) Remote() bool { return c.endpoint != "" }

// ErrNoDaemon means nothing is listening on the socket.
var ErrNoDaemon = errors.New("mcpx daemon is not running")

func (c *Client) do(ctx context.Context, method, path string, body any) ([]byte, error) {
	if body == nil {
		return c.send(ctx, method, path, nil, "")
	}
	b, err := json.Marshal(body)
	if err != nil {
		return nil, err
	}
	return c.send(ctx, method, path, b, "application/json")
}

// send is do for a body that is already bytes, which is what an artifact
// is: marshalling a file into JSON to have the daemon unmarshal it again
// would cost a base64 pass in each direction for nothing.
func (c *Client) send(ctx context.Context, method, path string, body []byte, contentType string) ([]byte, error) {
	b, _, err := c.sendWith(ctx, method, path, body, contentType, nil)
	return b, err
}

// sendWith is send with extra request headers, also returning the status so
// a caller can tell one 2xx answer from another.
func (c *Client) sendWith(ctx context.Context, method, path string, body []byte, contentType string, headers map[string]string) ([]byte, int, error) {
	resp, err := c.open(ctx, method, path, body, contentType, headers)
	if err != nil {
		return nil, 0, err
	}
	return c.readReply(resp)
}

// open sends a request and returns the response unread, for a caller that
// consumes it as a stream.
func (c *Client) open(ctx context.Context, method, path string, body []byte, contentType string, headers map[string]string) (*http.Response, error) {
	var rdr io.Reader
	if body != nil {
		rdr = bytes.NewReader(body)
	}
	base := c.endpoint
	if base == "" {
		// Any host works over a unix socket; the dialler ignores it. "mcpx"
		// reads better in a log than "localhost" when no host was involved.
		base = "http://mcpx"
	}
	req, err := http.NewRequestWithContext(ctx, method, base+path, rdr)
	if err != nil {
		return nil, err
	}
	if body != nil && contentType != "" {
		req.Header.Set("Content-Type", contentType)
	}
	for k, v := range headers {
		req.Header.Set(k, v)
	}
	if c.callSettings != "" {
		req.Header.Set(daemon.CallSettingsHeader, c.callSettings)
	}
	if caps := mcpclient.ClientCapabilitiesFrom(ctx); len(caps) > 0 {
		req.Header.Set(daemon.ClientCapsHeader, string(caps))
	}
	if v := mcpclient.CallerVersionFrom(ctx); v != "" {
		req.Header.Set(daemon.CallerVersionHeader, v)
	}
	c.authorize(req)
	if mcpclient.TaskExecutionFrom(ctx) {
		req.Header.Set(daemon.TaskExecutionHeader, "1")
	}
	resp, err := c.hc.Do(req)
	if err != nil {
		if isDialErr(err) {
			return nil, ErrNoDaemon
		}
		return nil, err
	}
	return resp, nil
}

// readReply reads a whole response, turning a non-2xx status into an
// *HTTPError.
func (c *Client) readReply(resp *http.Response) ([]byte, int, error) {
	defer func() { _ = resp.Body.Close() }()
	b, err := io.ReadAll(resp.Body)
	if err != nil {
		return nil, 0, err
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		var e struct {
			Error           string `json:"error"`
			Code            string `json:"code"`
			Message         string `json:"message"`
			RequestID       string `json:"requestId"`
			ClientFaultCode int    `json:"clientFaultCode"`
		}
		msg := fmt.Sprintf("http %d: %s", resp.StatusCode, strings.TrimSpace(string(b)))
		if json.Unmarshal(b, &e) == nil {
			switch {
			case e.Error != "":
				msg = e.Error
			case e.Code == "secret_required" && e.Message != "":
				// A refusal for a missing secret says what is missing and
				// which request answers it; the raw body says the same in JSON.
				msg = e.Message + " (request " + e.RequestID + ")"
			}
		}
		return nil, resp.StatusCode, &HTTPError{Status: resp.StatusCode, Body: b, Msg: msg, ClientFaultCode: e.ClientFaultCode}
	}
	return b, resp.StatusCode, nil
}

// HTTPError is a refusal from the daemon, with the body kept.
//
// The body matters for the routes whose failure is itself an answer: a
// recipe that could not be filled in is telling the caller what it needed,
// and collapsing that to a string would throw the useful half away.
type HTTPError struct {
	Status          int
	Body            []byte
	Msg             string
	ClientFaultCode int
}

func (e *HTTPError) Error() string { return e.Msg }

// HTTPStatus lets a caller one hop further -- /v1/tools, relaying a tool
// that made a daemon call -- answer with the status the daemon gave.
func (e *HTTPError) HTTPStatus() int { return e.Status }

// RPCCode lets protocol callers preserve a local validation failure that
// crossed the daemon HTTP boundary. Zero means this was not such a failure.
func (e *HTTPError) RPCCode() int { return e.ClientFaultCode }

func isDialErr(err error) bool {
	var oe *net.OpError
	if errors.As(err, &oe) && oe.Op == "dial" {
		return true
	}
	return errors.Is(err, syscall.ENOENT) || errors.Is(err, syscall.ECONNREFUSED)
}

// Ping reports whether a daemon is reachable.
func (c *Client) Ping(ctx context.Context) bool {
	cctx, cancel := context.WithTimeout(ctx, c.set.Duration("autostart.pingTimeout"))
	defer cancel()
	_, err := c.do(cctx, http.MethodGet, "/v1/health", nil)
	return err == nil
}

// reachable is Ping with the ssh:// fallback EnsureDaemon has always had:
// an ssh handshake can legitimately take longer than
// autostart.pingTimeout, so a timed-out Ping is retried once as a plain
// health request bounded only by the caller's ctx before the daemon is
// declared unreachable. Non-ssh endpoints get Ping exactly.
func (c *Client) reachable(ctx context.Context) bool {
	if c.Ping(ctx) {
		return true
	}
	if c.ssh == nil {
		return false
	}
	_, err := c.do(ctx, http.MethodGet, "/v1/health", nil)
	return err == nil
}

// EnsureDaemon starts a background daemon if one is not already running and
// waits for it to become reachable. This is what makes every command work with
// no setup step.
func (c *Client) EnsureDaemon(ctx context.Context) error {
	// A cancelled caller wants nothing started and nothing waited for:
	// without this check a failed Ping (which a cancelled context always
	// produces) is read as "no daemon", so a daemon gets spawned and the
	// poll below waits out the whole connect timeout (#284).
	if err := ctx.Err(); err != nil {
		return err
	}
	if c.Remote() {
		// Starting a local daemon because a remote one is unreachable would
		// silently answer from the wrong machine, which is worse than
		// failing.
		if c.reachable(ctx) {
			return nil
		}
		if err := ctx.Err(); err != nil {
			return err
		}
		if c.ssh != nil {
			// Say what was tried. Over ssh the interesting failure is
			// usually on the far side -- no daemon on that socket, or no
			// mcpx on that PATH -- and "unreachable" alone sends the
			// reader looking at the wrong machine.
			// A successful health request here — after a Ping that
			// timed out on a slow handshake — means the daemon IS
			// reachable; accept it instead of reporting ErrNoDaemon.
			if _, derr := c.do(ctx, http.MethodGet, "/v1/health", nil); derr == nil {
				return nil
			} else {
				return fmt.Errorf("no Developing MCP daemon at %s (remote command: %s): %v; it is not started from here",
					c.sshURL, strings.Join(c.ssh.RemoteCommand(), " "), derr)
			}
		}
		return fmt.Errorf("no Developing MCP daemon at %s; it is not started from here", c.endpoint)
	}
	if c.Ping(ctx) {
		return nil
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	if !c.set.Bool("daemon.autostart") {
		return fmt.Errorf("%w and daemon.autostart is off, so mcpx will not start one",
			ErrNoDaemon)
	}
	exe := c.set.String("autostart.bin")
	if exe == "" {
		var err error
		if exe, err = os.Executable(); err != nil {
			return err
		}
	}
	// An auto-started daemon shuts itself down once a repo stops being used,
	// so visiting many projects does not accumulate idle processes. A daemon
	// started deliberately (launchd, `mcpx daemon`) has no idle timer.
	args := append([]string{}, c.set.List("autostart.args")...)
	if idle := c.set.Duration("autostart.idleExit"); idle > 0 {
		args = append(args, "--idle-exit", idle.String())
	}
	if c.cfg != "" {
		args = append(args, "--config", c.cfg)
	}
	logPath := c.paths.State + "/daemon.log"
	if err := c.paths.EnsureDirs(); err != nil {
		return err
	}
	logFile, err := os.OpenFile(logPath, os.O_CREATE|os.O_WRONLY|os.O_APPEND, defaults.PrivateMode)
	if err != nil {
		return err
	}
	defer func() { _ = logFile.Close() }()

	cmd := exec.Command(exe, args...)
	// A daemon auto-started by this invocation must resolve the
	// same chain this process did. A --paths-config seed lives only
	// in this process's memory, so forward it as the child's
	// MCPX_PATHS_CONFIG (PR #2477 finding); an environment seed
	// needs no forwarding, as the child inherits the environment.
	if seed, ok := config.PathsConfigSeedEnv(); ok {
		cmd.Env = append(os.Environ(), "MCPX_PATHS_CONFIG="+seed)
	}
	cmd.Stdout = logFile
	cmd.Stderr = logFile
	cmd.Stdin = nil
	cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	// The log is append-only across daemons in this state directory, so
	// remember where this spawn's output begins: the fast-fail below may
	// only act on lines this child wrote, never a predecessor's.
	var logOffset int64
	if st, err := logFile.Stat(); err == nil {
		logOffset = st.Size()
	}
	if err := cmd.Start(); err != nil {
		return fmt.Errorf("start daemon: %w", err)
	}
	pid := cmd.Process.Pid
	_ = cmd.Process.Release()

	deadline := time.Now().Add(c.set.Duration("autostart.connectTimeout"))
	for time.Now().Before(deadline) {
		if c.Ping(ctx) {
			return nil
		}
		// A daemon that has already exited can never become ready, and
		// when it said why on its way out (an invalid config, a refused
		// collision) the whole connect timeout is pure wait: the two
		// e2e config-rejection tests each paid the full 20s for this
		// (#10471). Fail fast on that evidence. A child that exited
		// silently proves nothing — a wrapper may have handed the
		// daemon to a grandchild that is still starting — so with no
		// new log output the wait runs to the deadline as before.
		if !daemon.ProcessAlive(pid) {
			if tail := c.logTailSince(logPath, logOffset); tail != "" && !strings.Contains(tail, "a daemon is already listening on") {
				return fmt.Errorf("the Developing MCP daemon did not become ready; see %s\n%s", logPath, tail)
			}
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(c.set.Duration("autostart.pollInterval")):
		}
	}
	// A cancellation that only becomes visible as the loop exits on the
	// deadline (Done not yet fired, Err already set) is the caller's
	// cancellation, not a daemon failure (#328; the dezren39/nix copy has
	// had this post-loop check since its #233 fix).
	if err := ctx.Err(); err != nil {
		return err
	}
	return fmt.Errorf("the Developing MCP daemon did not become ready; see %s\n%s", logPath, c.logTailSince(logPath, 0))
}

// logTailSince returns the daemon log's content from byte offset on,
// trimmed and capped at the autostart.logTail setting. EnsureDaemon's
// fast-fail passes the offset recorded at spawn so it only ever acts on
// (or quotes) lines the child it started wrote.
func (c *Client) logTailSince(logPath string, offset int64) string {
	b, err := os.ReadFile(logPath)
	if err != nil || int64(len(b)) <= offset {
		return ""
	}
	tail := b[offset:]
	if max := c.set.Bytes("autostart.logTail"); int64(len(tail)) > max {
		tail = tail[int64(len(tail))-max:]
	}
	return strings.TrimSpace(string(tail))
}

// Profile is the caller's profile selection, threaded onto every discovery
// request so a request sees the same server set the CLI does.
type Profile struct {
	Names       []string
	SkipDefault bool
	All         bool
}

func (p Profile) query() string {
	q := ""
	if len(p.Names) > 0 {
		q += "&profile=" + urlEscape(strings.Join(p.Names, ","))
	}
	if p.SkipDefault {
		q += "&skipDefault=1"
	}
	if p.All {
		q += "&allProfiles=1"
	}
	return q
}

// Namespaces lists configured namespaces within a profile.
func (c *Client) Namespaces(ctx context.Context, prof Profile) ([]daemon.NamespaceInfo, error) {
	b, err := c.do(ctx, http.MethodGet, "/v1/namespaces?_"+prof.query(), nil)
	if err != nil {
		return nil, err
	}
	var out []daemon.NamespaceInfo
	return out, json.Unmarshal(b, &out)
}

// Types returns TypeScript declarations for the given namespaces.
func (c *Client) Types(ctx context.Context, ns []string, instructions bool, prof Profile) (string, error) {
	q := "?instructions=" + boolParam(instructions) + prof.query()
	if len(ns) > 0 {
		q += "&ns=" + strings.Join(ns, ",")
	}
	b, err := c.do(ctx, http.MethodGet, "/v1/types"+q, nil)
	return string(b), err
}

// Catalog returns a budgeted listing across namespaces.
func (c *Client) Catalog(ctx context.Context, ns []string, budget int, bias string, prof Profile) (string, error) {
	q := fmt.Sprintf("?budget=%d", budget) + prof.query()
	if len(ns) > 0 {
		q += "&ns=" + strings.Join(ns, ",")
	}
	if bias != "" {
		q += "&bias=" + urlEscape(bias)
	}
	b, err := c.do(ctx, http.MethodGet, "/v1/catalog"+q, nil)
	return string(b), err
}

func boolParam(b bool) string {
	if b {
		return "1"
	}
	return "0"
}

// ClientModule returns the generated script client source.
func (c *Client) ClientModule(ctx context.Context, ns []string, session string, prof Profile) (string, error) {
	return c.ClientModuleLanguage(ctx, "", ns, session, prof)
}

// ClientModuleLanguage is ClientModule for a named script language (#1917
// Phase 2). Empty names the default target, whose route and bytes are
// unchanged; any other name is asked for on the same route.
func (c *Client) ClientModuleLanguage(ctx context.Context, language string, ns []string, session string, prof Profile) (string, error) {
	q := "?session=" + session + prof.query()
	if len(ns) > 0 {
		q += "&ns=" + strings.Join(ns, ",")
	}
	if language != "" {
		q += "&language=" + urlEscape(language)
	}
	b, err := c.do(ctx, http.MethodGet, "/v1/client.ts"+q, nil)
	return string(b), err
}

// Globals returns the ambient declarations for the installed globals.
func (c *Client) Globals(ctx context.Context, ns []string, prof Profile) (string, error) {
	return c.GlobalsLanguage(ctx, "", ns, prof)
}

// GlobalsLanguage is Globals for a named script language (#1917 Phase 2).
func (c *Client) GlobalsLanguage(ctx context.Context, language string, ns []string, prof Profile) (string, error) {
	q := "?_" + prof.query()
	if len(ns) > 0 {
		q += "&ns=" + strings.Join(ns, ",")
	}
	if language != "" {
		q += "&language=" + urlEscape(language)
	}
	b, err := c.do(ctx, http.MethodGet, "/v1/globals.d.ts"+q, nil)
	return string(b), err
}

// Search ranks tools against a query.
func (c *Client) Search(ctx context.Context, q string, limit int, semantic ...bool) ([]daemon.ToolInfo, error) {
	return c.SearchOpts(ctx, q, limit, len(semantic) > 0 && semantic[0], "", false)
}

// SearchOpts is Search with the #1923 options: an exact tag filter and
// per-term score explanations.
func (c *Client) SearchOpts(ctx context.Context, q string, limit int, semantic bool, tag string, explain bool) ([]daemon.ToolInfo, error) {
	semQ := ""
	if semantic {
		semQ = "&semantic=true"
	}
	if tag != "" {
		semQ += "&tag=" + urlEscape(tag)
	}
	if explain {
		semQ += "&explain=true"
	}
	b, err := c.do(ctx, http.MethodGet, fmt.Sprintf("/v1/search?q=%s&limit=%d%s", urlEscape(q), limit, semQ), nil)
	if err != nil {
		return nil, err
	}
	var out []daemon.ToolInfo
	return out, json.Unmarshal(b, &out)
}

// Tools lists tools for the given namespaces.
func (c *Client) Tools(ctx context.Context, ns []string) ([]daemon.ToolInfo, error) {
	q := ""
	if len(ns) > 0 {
		q = "?ns=" + strings.Join(ns, ",")
	}
	b, err := c.do(ctx, http.MethodGet, "/v1/tools"+q, nil)
	if err != nil {
		return nil, err
	}
	var out []daemon.ToolInfo
	return out, json.Unmarshal(b, &out)
}

// CallResult is a raw tools/call response.
type CallResult struct {
	Result     json.RawMessage `json:"result"`
	DurationMs int64           `json:"durationMs"`
}

// Call invokes a tool, sending the caller's context so the daemon can resolve
// whatever scope the server is configured for.
func (c *Client) Call(ctx context.Context, server, tool string, cc config.CallContext, args json.RawMessage) (*CallResult, error) {
	b, err := c.do(ctx, http.MethodPost, "/v1/call", map[string]any{
		"server": server, "tool": tool, "args": args, "context": cc,
	})
	if err != nil {
		return nil, err
	}
	var out CallResult
	return &out, json.Unmarshal(b, &out)
}

// BatchCallItem is one call to be executed in a batch.
type BatchCallItem struct {
	Server    string          `json:"server,omitempty"`
	Namespace string          `json:"namespace,omitempty"`
	Tool      string          `json:"tool"`
	Name      string          `json:"name,omitempty"`
	Args      json.RawMessage `json:"args,omitempty"`
}

// BatchResultItem is the result of one call in a batch.
type BatchResultItem struct {
	Index      int             `json:"index"`
	Server     string          `json:"server,omitempty"`
	Tool       string          `json:"tool"`
	Status     string          `json:"status"`
	Result     json.RawMessage `json:"result,omitempty"`
	Error      string          `json:"error,omitempty"`
	IsError    bool            `json:"isError,omitempty"`
	DurationMs int64           `json:"durationMs,omitempty"`
	// Skipped marks an item a safe-prefix batch did not run, with
	// the reason it stopped (#1927).
	Skipped bool   `json:"skipped,omitempty"`
	Reason  string `json:"reason,omitempty"`
}

// BatchResponse is the response to /v1/batch.
type BatchResponse struct {
	Results []BatchResultItem `json:"results"`
	// SafePrefix is present when a safe-prefix batch stopped:
	// where, and why (#1927).
	SafePrefix *BatchSafePrefix `json:"safePrefix,omitempty"`
}

// BatchSafePrefix reports a safe-prefix stop.
type BatchSafePrefix struct {
	StoppedAt int    `json:"stoppedAt"`
	Reason    string `json:"reason"`
}

// Batch invokes multiple tools in a single turn.
func (c *Client) Batch(ctx context.Context, calls []BatchCallItem, stopOnError bool, parallel bool, safePrefix bool, cc config.CallContext) (*BatchResponse, error) {
	b, err := c.do(ctx, http.MethodPost, "/v1/batch", map[string]any{
		"calls":       calls,
		"stopOnError": stopOnError,
		"parallel":    parallel,
		"safePrefix":  safePrefix,
		"context":     cc,
	})
	if err != nil {
		return nil, err
	}
	var out BatchResponse
	return &out, json.Unmarshal(b, &out)
}

// CallRelayed is Call for mcpx's MCP server, relaying what its client asked
// of the call to the upstream and handing the upstream's progress and log
// messages to notify as they arrive. A call that produced none is answered
// as plain JSON, exactly as Call is.
func (c *Client) CallRelayed(ctx context.Context, server, tool string, cc config.CallContext, args json.RawMessage, relay daemon.CallRelay, notify func(method string, params json.RawMessage)) (*CallResult, error) {
	body, err := json.Marshal(map[string]any{
		"server": server, "tool": tool, "args": args, "context": cc, "relay": relay,
	})
	if err != nil {
		return nil, err
	}
	resp, err := c.open(ctx, http.MethodPost, "/v1/call", body, "application/json", nil)
	if err != nil {
		return nil, err
	}
	if !strings.HasPrefix(resp.Header.Get("Content-Type"), daemon.RelayContentType) {
		b, _, err := c.readReply(resp)
		if err != nil {
			return nil, err
		}
		var out CallResult
		return &out, json.Unmarshal(b, &out)
	}
	defer func() { _ = resp.Body.Close() }()
	dec := json.NewDecoder(resp.Body)
	for {
		var f daemon.RelayFrame
		if err := dec.Decode(&f); err != nil {
			return nil, fmt.Errorf("/v1/call: relayed stream ended without a result: %w", err)
		}
		if f.Method != "" {
			notify(f.Method, f.Params)
			continue
		}
		// The last line: the reply the call would have had as plain JSON.
		fake := &http.Response{StatusCode: f.Status, Body: io.NopCloser(bytes.NewReader(f.Body))}
		b, _, err := c.readReply(fake)
		if err != nil {
			return nil, err
		}
		var out CallResult
		return &out, json.Unmarshal(b, &out)
	}
}

// InputRequiredError is a call that stopped to ask something nobody here
// can answer. The call is still running on the daemon; the error carries
// the question and how to answer it.
type InputRequiredError struct {
	Doc daemon.InputRequired
}

func (e *InputRequiredError) Error() string { return strings.TrimRight(e.Doc.Text, "\n") }

// ExitCode is ExitInputRequired, so main exits with it.
func (e *InputRequiredError) ExitCode() int { return ExitInputRequired }

// CallReporting is Call for a caller that cannot answer a question mid-call.
// A question comes back as *InputRequiredError instead of holding the call
// open until it expires.
func (c *Client) CallReporting(ctx context.Context, server, tool string, cc config.CallContext, args json.RawMessage) (*CallResult, error) {
	body, err := json.Marshal(map[string]any{
		"server": server, "tool": tool, "args": args, "context": cc,
	})
	if err != nil {
		return nil, err
	}
	b, status, err := c.sendWith(ctx, http.MethodPost, "/v1/call", body, "application/json",
		map[string]string{daemon.InputHeader: daemon.InputReport})
	if err != nil {
		return nil, err
	}
	if status == http.StatusAccepted {
		var ir struct {
			InputRequired *daemon.InputRequired `json:"inputRequired"`
		}
		if json.Unmarshal(b, &ir) == nil && ir.InputRequired != nil {
			return nil, &InputRequiredError{Doc: *ir.InputRequired}
		}
	}
	var out CallResult
	return &out, json.Unmarshal(b, &out)
}

// ReleaseCaller frees instances a finished caller created.
func (c *Client) ReleaseCaller(ctx context.Context, callID string) error {
	_, err := c.do(ctx, http.MethodPost, "/v1/session/release", map[string]string{"session": callID})
	return err
}

// KillCaller ends the instances a session created, even when they are busy
// (#1931 slice 2). Release detaches and stops only what is already idle;
// kill is the force path for the same session handle. The operation is
// declared destructive, so MCP clients scope it through destructiveHint and
// the caller's confirmation policy like every other destructive operation.
func (c *Client) KillCaller(ctx context.Context, callID string) error {
	_, err := c.do(ctx, http.MethodPost, "/v1/session/kill", map[string]string{"session": callID})
	return err
}

// Status returns the daemon status document.
func (c *Client) Status(ctx context.Context) (map[string]any, error) {
	b, err := c.do(ctx, http.MethodGet, "/v1/status", nil)
	if err != nil {
		return nil, err
	}
	var out map[string]any
	return out, json.Unmarshal(b, &out)
}

// Refresh re-reads every server's schemas.
func (c *Client) Refresh(ctx context.Context) (map[string]any, error) {
	b, err := c.do(ctx, http.MethodPost, "/v1/refresh", nil)
	if err != nil {
		return nil, err
	}
	var out map[string]any
	return out, json.Unmarshal(b, &out)
}

// Reload tells the running daemon to reload its configuration without restarting unchanged servers.
func (c *Client) Reload(ctx context.Context) (map[string]any, error) {
	b, err := c.do(ctx, http.MethodPost, "/v1/reload", nil)
	if err != nil {
		return nil, err
	}
	var out map[string]any
	return out, json.Unmarshal(b, &out)
}

// RestartReply is what POST /v1/restart answers.
type RestartReply struct {
	Stopped int  `json:"stopped"`
	Started int  `json:"started"`
	Failed  int  `json:"failed"`
	Lazy    bool `json:"lazy"`
	Servers []struct {
		Server  string   `json:"server"`
		Stopped int      `json:"stopped"`
		Started []string `json:"started"`
		Failed  []struct {
			Key   string `json:"key"`
			Error string `json:"error"`
		} `json:"failed"`
		Skipped []struct {
			Key   string `json:"key"`
			Error string `json:"error"`
		} `json:"skipped"`
		Note string `json:"note"`
	} `json:"servers"`
}

// Restart restarts a server (or all when empty); lazy does not wait for calls in flight.
func (c *Client) Restart(ctx context.Context, server string, lazy bool) (RestartReply, error) {
	var out RestartReply
	b, err := c.do(ctx, http.MethodPost, "/v1/restart", map[string]any{"server": server, "lazy": lazy})
	if err != nil {
		return out, err
	}
	return out, json.Unmarshal(b, &out)
}

// Shutdown asks the daemon to exit.
func (c *Client) Shutdown(ctx context.Context) error {
	_, err := c.do(ctx, http.MethodPost, "/v1/shutdown", nil)
	return err
}

// Upgrade asks the running daemon to hand over to the binary at path, started
// through start (the unit's start command ahead of it, or none). The answer is
// "current" when that is the binary it already runs.
func (c *Client) Upgrade(ctx context.Context, binary string, start []string) (map[string]any, error) {
	b, err := c.do(ctx, http.MethodPost, "/v1/upgrade", map[string]any{"binary": binary, "start": start})
	if err != nil {
		return nil, err
	}
	var out map[string]any
	return out, json.Unmarshal(b, &out)
}

// RestartDaemon asks the daemon to restart itself.
func (c *Client) RestartDaemon(ctx context.Context) error {
	_, err := c.do(ctx, http.MethodPost, "/v1/daemon/restart", nil)
	return err
}

// DaemonVersion returns the version the daemon reports for itself, from
// the same health answer Ping already asks for. An older daemon that does
// not report one yields an empty string and no error: absence is not a
// mismatch, it is just nothing to compare (#265).
func (c *Client) DaemonVersion(ctx context.Context) (string, error) {
	b, err := c.do(ctx, http.MethodGet, "/v1/health", nil)
	if err != nil {
		return "", err
	}
	var out struct {
		Version string `json:"version"`
	}
	if err := json.Unmarshal(b, &out); err != nil {
		return "", err
	}
	return out.Version, nil
}

// Endpoint returns the daemon's loopback base URL.
func (c *Client) Endpoint(ctx context.Context) (string, error) {
	b, err := c.do(ctx, http.MethodGet, "/v1/health", nil)
	if err != nil {
		return "", err
	}
	var out struct {
		Endpoint string `json:"endpoint"`
	}
	if err := json.Unmarshal(b, &out); err != nil {
		return "", err
	}
	return out.Endpoint, nil
}

func urlEscape(s string) string {
	var b strings.Builder
	for _, r := range s {
		switch {
		case r >= 'a' && r <= 'z', r >= 'A' && r <= 'Z', r >= '0' && r <= '9', r == '-', r == '_', r == '.', r == '~':
			b.WriteRune(r)
		default:
			for _, by := range []byte(string(r)) {
				fmt.Fprintf(&b, "%%%02X", by)
			}
		}
	}
	return b.String()
}

// Prompts lists every prompt the configured servers offer.
//
// Prompts are the part of MCP that is not tools: a server saying "here is the
// wording that works for this" rather than "here is a function". mcpx used to
// report none, which threw away everything a server published that was not a
// tool.
func (c *Client) Prompts(ctx context.Context, ns []string) ([]daemon.PromptInfo, error) {
	q := ""
	if len(ns) > 0 {
		q = "?ns=" + strings.Join(ns, ",")
	}
	b, err := c.do(ctx, http.MethodGet, "/v1/prompts"+q, nil)
	if err != nil {
		return nil, err
	}
	var out struct {
		Prompts []daemon.PromptInfo `json:"prompts"`
	}
	return out.Prompts, json.Unmarshal(b, &out)
}

// Resources lists every resource the configured servers offer.
func (c *Client) Resources(ctx context.Context, ns []string) ([]daemon.ResourceInfo, error) {
	q := ""
	if len(ns) > 0 {
		q = "?ns=" + strings.Join(ns, ",")
	}
	b, err := c.do(ctx, http.MethodGet, "/v1/resources"+q, nil)
	if err != nil {
		return nil, err
	}
	var out struct {
		Resources []daemon.ResourceInfo `json:"resources"`
	}
	return out.Resources, json.Unmarshal(b, &out)
}

// GetPrompt renders one prompt with its arguments filled in.
func (c *Client) GetPrompt(ctx context.Context, server, name string, args map[string]string, cc config.CallContext) (json.RawMessage, error) {
	b, err := c.do(ctx, http.MethodPost, "/v1/prompt", map[string]any{
		"server": server, "name": name, "arguments": args,
		"sessionId": cc.SessionID, "callId": cc.CallID,
	})
	if err != nil {
		return nil, err
	}
	var out struct {
		Result json.RawMessage `json:"result"`
		Error  string          `json:"error"`
	}
	if err := json.Unmarshal(b, &out); err != nil {
		return nil, err
	}
	if out.Error != "" {
		return nil, errors.New(out.Error)
	}
	return out.Result, nil
}

// ReadResource reads one resource from a namespace.
func (c *Client) ReadResource(ctx context.Context, server, uri string, cc config.CallContext) (json.RawMessage, error) {
	// "context", which is what /v1/resource reads. This sent sessionId and
	// callId, which it does not, so every read landed in a fresh anonymous
	// scope whatever session the caller named.
	b, err := c.do(ctx, http.MethodPost, "/v1/resource", map[string]any{
		"server": server, "uri": uri, "context": cc,
	})
	if err != nil {
		return nil, err
	}
	var out struct {
		Result json.RawMessage `json:"result"`
		Error  string          `json:"error"`
	}
	if err := json.Unmarshal(b, &out); err != nil {
		return nil, err
	}
	if out.Error != "" {
		return nil, errors.New(out.Error)
	}
	return out.Result, nil
}

// ResourceTemplates lists every templated resource.
func (c *Client) ResourceTemplates(ctx context.Context) ([]daemon.ResourceInfo, error) {
	return c.ResourceTemplatesIn(ctx, nil)
}

// ResourceTemplatesIn lists the templated resources of some namespaces.
func (c *Client) ResourceTemplatesIn(ctx context.Context, ns []string) ([]daemon.ResourceInfo, error) {
	path := "/v1/resource-templates"
	if len(ns) > 0 {
		path += "?ns=" + url.QueryEscape(strings.Join(ns, ","))
	}
	b, err := c.do(ctx, http.MethodGet, path, nil)
	if err != nil {
		return nil, err
	}
	var out struct {
		ResourceTemplates []daemon.ResourceInfo `json:"resourceTemplates"`
	}
	return out.ResourceTemplates, json.Unmarshal(b, &out)
}

// Stream reads the daemon's event stream until the context ends, calling fn
// for each event.
//
// Server-sent events over the same connection everything else uses, so a
// remote daemon streams exactly as a local one does. Resumes from the last
// sequence seen when the connection drops, which is what makes a flaky
// network lossless rather than merely reconnecting.
func (c *Client) Stream(ctx context.Context, f events.Filter, fn func(events.Event)) error {
	var last uint64
	for ctx.Err() == nil {
		q := url.Values{}
		if len(f.Kinds) > 0 {
			q.Set("kinds", strings.Join(f.Kinds, ","))
		}
		if f.Session != "" {
			q.Set("session", f.Session)
		}
		if f.Server != "" {
			q.Set("server", f.Server)
		}
		if len(f.URIs) > 0 {
			q.Set("uri", strings.Join(f.URIs, ","))
		}
		if last > 0 {
			q.Set("since", strconv.FormatUint(last, 10))
		}
		base := c.endpoint
		if base == "" {
			base = "http://mcpx"
		}
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, base+"/v1/events?"+q.Encode(), nil)
		if err != nil {
			return err
		}
		req.Header.Set("Accept", "text/event-stream")
		c.authorize(req)
		// No timeout on a stream; the context bounds it instead. The
		// client's ordinary timeout would cut a healthy stream off.
		streamClient := &http.Client{Transport: c.hc.Transport}
		resp, err := streamClient.Do(req)
		if err != nil {
			if !waitForEventReconnect(ctx, c.set.Duration("events.reconnect")) {
				return ctx.Err()
			}
			continue
		}
		sc := newStreamScanner(resp.Body, c.set.Bytes("http.streamBufferInit"), c.set.Bytes("http.streamBufferMax"))
		var data strings.Builder
		for sc.Scan() {
			line := sc.Text()
			switch {
			case strings.HasPrefix(line, "data: "):
				data.WriteString(strings.TrimPrefix(line, "data: "))
			case line == "":
				if data.Len() > 0 {
					var e events.Event
					if json.Unmarshal([]byte(data.String()), &e) == nil && e.Kind != "" {
						if e.Seq > last {
							last = e.Seq
						}
						fn(e)
					}
					data.Reset()
				}
			}
		}
		_ = resp.Body.Close()
		if !waitForEventReconnect(ctx, c.set.Duration("events.reconnect")) {
			return ctx.Err()
		}
	}
	return ctx.Err()
}

func waitForEventReconnect(ctx context.Context, delay time.Duration) bool {
	timer := time.NewTimer(delay)
	defer timer.Stop()
	select {
	case <-ctx.Done():
		return false
	case <-timer.C:
		return true
	}
}
