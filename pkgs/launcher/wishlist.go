package main

// In-package replacement for github.com/charmbracelet/wishlist (#17343).
//
// wishlist has no v2 module: charm.land/wishlist tops out at v0.15.x on the
// wish v1 stack, which kept pkgs/launcher pinned to the vulnerable
// github.com/charmbracelet/wish v1.4.7 (CVE-2026-41589, Dependabot alert
// #329 — dependency-presence only; launcher never registers the SCP
// middleware). This file carries the subset of wishlist's behaviour that
// pkgs/launcher's Config actually exercises, ported to the charm v2 stack
// (charm.land/wish/v2, charm.land/ssh, bubbletea v2), mirroring the
// in-package promwish replacement in pkgs/identity (PR #17410):
//
//   - Serve: port selection (first open of 22, 2222), the synthetic "list"
//     endpoint, per-endpoint servers for endpoints with middlewares,
//     incrementing ports for address-less endpoints, signal-driven
//     graceful shutdown.
//   - The listing TUI (bubbles list) over the valid endpoints, with
//     enter-to-connect and `ssh -t <name>` direct connect (cmdsMiddleware).
//   - The remote SSH client: forwarded-agent or generated client-key
//     publickey auth, keyboard-interactive auth, known_hosts verification
//     with trust-on-first-use append, optional agent forwarding.
//
// wishlist Config fields pkgs/launcher never sets (Users, Metrics, Hints,
// EndpointChan) are not carried over.

import (
	"context"
	"encoding/base64"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"os/signal"
	"path/filepath"
	"strings"
	"sync/atomic"
	"syscall"
	"time"

	"charm.land/bubbles/v2/key"
	"charm.land/bubbles/v2/list"
	tea "charm.land/bubbletea/v2"
	"charm.land/log/v2"
	"charm.land/ssh"
	"charm.land/wish/v2"
	"github.com/charmbracelet/keygen"
	"github.com/gobwas/glob"
	gossh "golang.org/x/crypto/ssh"
	"golang.org/x/crypto/ssh/agent"
	"golang.org/x/crypto/ssh/knownhosts"
	"golang.org/x/term"
)

const (
	authModePassword            = "password"
	authModePublicKey           = "publickey"
	authModeKeyboardInteractive = "keyboard-interactive"
)

// Endpoint represents an endpoint to list.
// If it has Middlewares, Serve will start an SSH server for it.
type Endpoint struct {
	Name                     string            // Endpoint name.
	Address                  string            // Endpoint address in the `host:port` format; if empty and the endpoint has middlewares, it is assigned the listen address with an incrementing port.
	User                     string            // User to authenticate as.
	ForwardAgent             bool              // ForwardAgent defines whether to forward the current agent. Analogous to SSH's config ForwardAgent.
	RequestTTY               bool              // RequestTTY defines whether to request a TTY. Analogous to SSH's config RequestTTY.
	RemoteCommand            string            // RemoteCommand is the command to run on the remote endpoint, if any.
	Desc                     string            // Description describes the item.
	ProxyJump                string            // Analogous to SSH's ProxyJump.
	SendEnv                  []string          // Analogous to SSH's SendEnv.
	SetEnv                   []string          // Analogous to SSH's SetEnv.
	PreferredAuthentications []string          // Analogous to SSH's PreferredAuthentications.
	IdentityFiles            []string          // IdentityFiles is only used when in local mode.
	Timeout                  time.Duration     // Connection timeout.
	Middlewares              []wish.Middleware // wish middlewares used by the factory method.
}

// Valid returns true if the endpoint is valid.
func (e Endpoint) Valid() bool {
	return e.Name != "" && (len(e.Middlewares) > 0 || e.Address != "")
}

// ShouldListen returns true if we should start a server for this endpoint.
func (e Endpoint) ShouldListen() bool {
	return len(e.Middlewares) > 0
}

// Authentications returns either the client preferred authentications or
// the default publickey,keyboard-interactive.
func (e Endpoint) Authentications() []string {
	if len(e.PreferredAuthentications) == 0 {
		return []string{authModePublicKey, authModeKeyboardInteractive}
	}
	return e.PreferredAuthentications
}

// Environment evaluates SendEnv and SetEnv into the env map that should be
// set into the session. Optionally pass existing environment variables
// (e.g. os.Environ()); the ones allowed by SendEnv will be set as well.
// As on OpenSSH, envs set via SetEnv take precedence.
func (e Endpoint) Environment(hostenv ...string) map[string]string {
	env := map[string]string{}

	for _, set := range hostenv {
		k, v, ok := strings.Cut(set, "=")
		if !ok || k == "" {
			continue
		}
		if e.shouldSend(k) {
			env[k] = v
		} else {
			log.Debug("ignored", "env", k)
		}
	}

	for _, set := range e.SetEnv {
		k, v, ok := strings.Cut(set, "=")
		if !ok || k == "" {
			continue
		}
		env[k] = v
	}

	return env
}

func (e Endpoint) shouldSend(k string) bool {
	for _, send := range append(e.SendEnv, "LC_*", "LANG") { // append default OpenSSH SendEnv's
		glob, err := glob.Compile(send)
		if err != nil {
			continue
		}
		if glob.Match(k) {
			return true
		}
	}
	return false
}

// String returns the endpoint in a friendly string format.
func (e *Endpoint) String() string {
	return fmt.Sprintf(`%q => "%s@%s"`, e.Name, e.User, e.Address)
}

// Config represents the wishlist configuration used by pkgs/launcher.
type Config struct {
	Listen    string                                        // Address to listen on.
	Port      int64                                         // Port to start the first server on.
	Endpoints []*Endpoint                                   // Endpoints to list.
	Factory   func(Endpoint) (*ssh.Server, error) // Factory creates the SSH server for an endpoint that should listen.
	lastPort  int64
}

// Serve serves the wishlist with the given config: it starts a server for
// the synthetic "list" endpoint plus every endpoint that should listen,
// and blocks until SIGINT/SIGTERM, then shuts all servers down.
func Serve(config *Config) error {
	var closes []func() error
	done := make(chan os.Signal, 1)
	signal.Notify(done, os.Interrupt, syscall.SIGINT, syscall.SIGTERM)

	if config.Port == 0 {
		port, err := getFirstOpenPort(config.Listen, 22, 2222)
		if err != nil {
			return fmt.Errorf("could not get an open port and none was provided: %w", err)
		}
		config.Port = port
	}

	if config.Listen == "" {
		config.Listen = "0.0.0.0"
	}

	if err := os.MkdirAll(".wishlist", 0o700); err != nil {
		return fmt.Errorf("could not create .wishlist dir: %w", err)
	}

	config.lastPort = config.Port
	for _, endpoint := range append([]*Endpoint{
		{
			Name:    "list",
			Address: toAddress(config.Listen, config.Port),
			Middlewares: []wish.Middleware{
				listingMiddleware(config),
				cmdsMiddleware(config.Endpoints),
			},
		},
	}, config.Endpoints...) {
		if !endpoint.Valid() || !endpoint.ShouldListen() {
			continue
		}

		if endpoint.Address == "" {
			endpoint.Address = toAddress(config.Listen, atomic.AddInt64(&config.lastPort, 1))
		}

		closer, err := listenAndServe(config, *endpoint)
		if closer != nil {
			closes = append(closes, closer)
		}
		if err != nil {
			if err2 := closeAll(closes); err2 != nil && !errors.Is(err2, ssh.ErrServerClosed) {
				return errors.Join(err, err2)
			}
			return err
		}
	}
	<-done
	log.Info("Stopping SSH servers")
	return closeAll(closes)
}

// listenAndServe starts a server for the given endpoint.
func listenAndServe(config *Config, endpoint Endpoint) (func() error, error) {
	s, err := config.Factory(endpoint)
	if err != nil {
		return nil, err
	}

	log.Info("Starting SSH server", "endpoint", endpoint.Name, "address", "ssh://"+endpoint.Address)
	ln, err := net.Listen("tcp", endpoint.Address)
	if err != nil {
		return nil, err
	}
	go func() {
		if err := s.Serve(ln); err != nil && !errors.Is(err, ssh.ErrServerClosed) {
			log.Error("SSH server failed", "err", err)
		}
	}()

	return func() error {
		ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
		defer func() { cancel() }()
		return s.Shutdown(ctx)
	}, nil
}

// runs all the close functions and returns all errors.
func closeAll(closes []func() error) error {
	var result error
	for _, close := range closes {
		if err := close(); err != nil && !errors.Is(err, ssh.ErrServerClosed) {
			result = errors.Join(result, err)
		}
	}
	return result
}

// returns `listen:port`.
func toAddress(listen string, port int64) string {
	return net.JoinHostPort(listen, fmt.Sprintf("%d", port))
}

func getFirstOpenPort(addr string, ports ...int64) (int64, error) {
	for _, port := range ports {
		ln, err := net.Listen("tcp", fmt.Sprintf("%s:%d", addr, port))
		if err != nil {
			continue
		}

		// port seems available
		if err := ln.Close(); err != nil {
			return 0, err
		}

		return port, nil
	}

	return 0, fmt.Errorf("all ports unavailable")
}

// firstNonEmpty returns the first non-empty string of the list.
func firstNonEmpty(ss ...string) string {
	for _, s := range ss {
		if s != "" {
			return s
		}
	}
	return ""
}

// --- listing ---

var (
	copyIPAddr = key.NewBinding(
		key.WithKeys("y"),
		key.WithHelp("y", "copy address"),
	)
	enterKey = key.NewBinding(
		key.WithKeys("enter", "o"),
		key.WithHelp("enter/o", "connect"),
	)
)

// listItem wraps an Endpoint for the bubbles list.
type listItem struct {
	endpoint *Endpoint
}

func (i listItem) Title() string { return i.endpoint.Name }

func (i listItem) Description() string {
	desc := i.endpoint.Desc
	url := "ssh://" + firstNonEmpty(i.endpoint.User+"@", "") + i.endpoint.Address
	if desc == "" {
		return url
	}
	return desc + " " + url
}

func (i listItem) FilterValue() string { return i.endpoint.Name }

// listModel is the directory listing model.
type listModel struct {
	list      list.Model
	endpoints []*Endpoint
	session   ssh.Session
	quitting  bool
	width     int
	err       error
}

func newListModel(endpoints []*Endpoint, s ssh.Session) *listModel {
	l := list.New(nil, list.NewDefaultDelegate(), 0, 0)
	l.Title = "Directory Listing"
	l.AdditionalFullHelpKeys = func() []key.Binding {
		return []key.Binding{copyIPAddr}
	}
	l.AdditionalShortHelpKeys = func() []key.Binding {
		return []key.Binding{enterKey}
	}
	m := &listModel{list: l, endpoints: endpoints, session: s}
	m.setItems(endpoints)
	return m
}

func (m *listModel) setItems(endpoints []*Endpoint) {
	var items []list.Item
	for _, e := range endpoints {
		if !e.Valid() {
			continue
		}
		items = append(items, listItem{endpoint: e})
	}
	_ = m.list.SetItems(items)
}

func (m *listModel) Init() tea.Cmd { return nil }

type errMsg struct{ err error }

func (m *listModel) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	switch msg := msg.(type) {
	case tea.KeyPressMsg:
		if m.err != nil {
			m.err = nil
			return m, nil
		}
		if key.Matches(msg, list.DefaultKeyMap().Quit) && !m.list.SettingFilter() && m.list.FilterState() != list.FilterApplied {
			m.quitting = true
		}
		if key.Matches(msg, copyIPAddr) && !m.list.SettingFilter() {
			if w := m.selected(); w != nil {
				host, _, _ := net.SplitHostPort(w.endpoint.Address)
				fmt.Fprintf(m.session, "\x1b]52;c;%s\a", base64Encode(host))
				return m, m.list.NewStatusMessage(fmt.Sprintf("copied %q to the clipboard", host))
			}
			return m, nil
		}
		if key.Matches(msg, enterKey) {
			if m.list.SettingFilter() {
				break
			}
			w := m.selected()
			if w == nil {
				return m, nil
			}
			cmd := (&remoteClient{session: m.session}).For(w.endpoint)
			return m, tea.Exec(cmd, func(err error) tea.Msg {
				return errMsg{err}
			})
		}
	case tea.WindowSizeMsg:
		m.width = msg.Width
		m.list.SetSize(msg.Width, msg.Height)
	case errMsg:
		if msg.err != nil {
			log.Warn("got an error", "err", msg.err)
			m.err = msg.err
			return m, nil
		}
	}

	var cmd tea.Cmd
	m.list, cmd = m.list.Update(msg)
	return m, cmd
}

func (m *listModel) selected() *listItem {
	selectedItem := m.list.SelectedItem()
	if selectedItem == nil {
		return nil
	}
	w, ok := selectedItem.(listItem)
	if !ok {
		return nil
	}
	return &w
}

func (m *listModel) View() tea.View {
	var content string
	if m.quitting {
		content = ""
	} else if m.err != nil {
		content = "Something went wrong:\n\n" +
			rootCause(m.err).Error() +
			"\n\nPress any key to go back to the list."
	} else {
		content = m.list.View()
	}
	v := tea.NewView(content)
	v.AltScreen = true
	return v
}

func rootCause(err error) error {
	for {
		e := errors.Unwrap(err)
		if e == nil {
			return err
		}
		err = e
	}
}

func base64Encode(s string) string {
	return base64.StdEncoding.EncodeToString([]byte(s))
}

// --- middlewares ---

// cmdsMiddleware handles `ssh -t <name>` direct connects.
func cmdsMiddleware(endpoints []*Endpoint) wish.Middleware {
	valid := []string{`"list"`}
	for _, e := range endpoints {
		valid = append(valid, fmt.Sprintf("%q", e.Name))
	}
	return func(h ssh.Handler) ssh.Handler {
		return func(s ssh.Session) {
			cmd := s.Command()

			if len(cmd) == 0 {
				h(s)
				return
			}

			if len(cmd) == 1 && cmd[0] != "list" {
				for _, e := range endpoints {
					if e.Name == cmd[0] {
						mustConnect(s, e)
						return
					}
				}
				wish.Fatal(s, fmt.Errorf("wishlist: command %q not found, valid commands are %s", cmd[0], strings.Join(valid, ", ")))
				return
			}
			h(s)
		}
	}
}

// listingMiddleware serves the directory listing for a session.
func listingMiddleware(config *Config) wish.Middleware {
	return func(ssh.Handler) ssh.Handler {
		return func(s ssh.Session) {
			model := newListModel(config.Endpoints, s)
			p := tea.NewProgram(
				model,
				tea.WithInput(s),
				tea.WithOutput(s),
			)
			_, winch, _ := s.Pty()
			done := make(chan bool, 1)
			go func() {
				for {
					select {
					case <-done:
						return
					case <-s.Context().Done():
						p.Quit()
						return
					case w := <-winch:
						p.Send(tea.WindowSizeMsg{Width: w.Width, Height: w.Height})
					}
				}
			}()
			if _, err := p.Run(); err != nil {
				log.Print("listing program error:", err)
			}
			done <- true
		}
	}
}

func mustConnect(session ssh.Session, e *Endpoint) {
	client := &remoteClient{session: session}
	cmd := client.For(e)
	cmd.SetStderr(session.Stderr())
	cmd.SetStdout(session)
	if err := cmd.Run(); err != nil {
		wish.Fatal(session, fmt.Errorf("wishlist: %w", err))
		return
	}
	fmt.Fprintf(session, "wishlist: closed connection to %q (%s)\n\r", e.Name, e.Address) //nolint:errcheck
	_ = session.Exit(0)
}

// --- remote SSH client ---

type remoteClient struct {
	session ssh.Session
}

func (c *remoteClient) For(e *Endpoint) tea.ExecCommand {
	return &remoteSession{
		endpoint:      e,
		parentSession: c.session,
	}
}

type remoteSession struct {
	endpoint      *Endpoint
	parentSession ssh.Session
}

func (s *remoteSession) SetStdin(_ io.Reader)  {}
func (s *remoteSession) SetStdout(_ io.Writer) {}
func (s *remoteSession) SetStderr(_ io.Writer) {}

func (s *remoteSession) Run() error {
	resetPty(s.parentSession)

	method, agt, closers, err := remoteBestAuthMethod(s.endpoint, s.parentSession, s.parentSession)
	if err != nil {
		return fmt.Errorf("failed to find an auth method: %w", err)
	}
	defer closers.close()

	conf := &gossh.ClientConfig{
		User:            firstNonEmpty(s.endpoint.User, s.parentSession.User()),
		HostKeyCallback: hostKeyCallback(s.endpoint, ".wishlist/known_hosts"),
		Auth:            method,
		Timeout:         s.endpoint.Timeout,
	}
	session, client, cl, err := createSession(conf, s.endpoint, s.parentSession.Environ()...)
	defer cl.close()
	if err != nil {
		return fmt.Errorf("failed to create session: %w", err)
	}

	log.Info(
		"connect",
		"user", s.parentSession.User(),
		"endpoint", s.endpoint.Name,
		"remote.addr", s.parentSession.RemoteAddr().String(),
	)

	session.Stdout = s.parentSession
	session.Stderr = s.parentSession.Stderr()
	session.Stdin = s.parentSession

	if s.endpoint.ForwardAgent {
		if err := forwardAgent(agt, session, client); err != nil {
			return err
		}
	}

	if s.endpoint.RemoteCommand == "" || s.endpoint.RequestTTY {
		log.Info("requesting tty")
		pty, winch, ok := s.parentSession.Pty()
		if !ok {
			return fmt.Errorf("requested a tty, but current session doesn't allow one")
		}
		w := pty.Window
		if err := session.RequestPty(pty.Term, w.Height, w.Width, nil); err != nil {
			return fmt.Errorf("failed to request pty: %w", err)
		}

		done := make(chan bool, 1)
		defer func() { done <- true }()
		go s.notifyWindowChanges(session, done, winch)
	}

	if s.endpoint.RemoteCommand == "" {
		return shellAndWait(session)
	}
	return runAndWait(session, s.endpoint.RemoteCommand)
}

func (s *remoteSession) notifyWindowChanges(session *gossh.Session, done <-chan bool, winch <-chan ssh.Window) {
	for {
		select {
		case <-done:
			return
		case w := <-winch:
			if w.Height == 0 && w.Width == 0 {
				// this only happens if the session is already dead
				return
			}
			if err := session.WindowChange(w.Height, w.Width); err != nil {
				log.Warn("failed to notify window change", "err", err)
				return
			}
		}
	}
}

func forwardAgent(agt agent.Agent, session *gossh.Session, client *gossh.Client) error {
	if agt == nil {
		log.Info("requested ForwardAgent, but no agent is available")
		return nil
	}
	if err := agent.RequestAgentForwarding(session); err != nil {
		return fmt.Errorf("failed to forward agent: %w", err)
	}
	if err := agent.ForwardToAgent(client, agt); err != nil {
		return fmt.Errorf("failed to forward agent: %w", err)
	}
	return nil
}

func createSession(conf *gossh.ClientConfig, e *Endpoint, env ...string) (*gossh.Session, *gossh.Client, closers, error) {
	var cl closers
	var conn *gossh.Client
	var err error

	if jump := e.ProxyJump; jump == "" {
		conn, err = gossh.Dial("tcp", e.Address, conf)
	} else {
		username, addr := splitJump(jump)
		jumpConf := &gossh.ClientConfig{
			User:            firstNonEmpty(username, conf.User),
			Auth:            conf.Auth,
			HostKeyCallback: conf.HostKeyCallback,
		}
		conn, cl, err = proxyJump(addr, e.Address, jumpConf, conf)
	}

	if err != nil {
		return nil, nil, cl, fmt.Errorf("connection failed: %w", err)
	}
	cl = append(cl, conn.Close)

	session, err := conn.NewSession()
	if err != nil {
		return nil, conn, cl, fmt.Errorf("failed to open session: %w", err)
	}
	cl = append(cl, session.Close)
	for k, v := range e.Environment(env...) {
		if err := session.Setenv(k, v); err != nil {
			log.Warn("could not set env", "key", k, "value", v, "err", err)
			continue
		}
		log.Info("setting env", "key", k, "value", v)
	}
	return session, conn, cl, nil
}

// splitJump splits a ProxyJump value of the form [user@]host[:port].
func splitJump(jump string) (username, addr string) {
	if u, a, ok := strings.Cut(jump, "@"); ok {
		username, addr = u, a
	} else {
		addr = jump
	}
	if _, _, err := net.SplitHostPort(addr); err != nil {
		addr = net.JoinHostPort(addr, "22")
	}
	return username, addr
}

func proxyJump(addr, target string, jumpConf, conf *gossh.ClientConfig) (*gossh.Client, closers, error) {
	var cl closers
	jumpClient, err := gossh.Dial("tcp", addr, jumpConf)
	if err != nil {
		return nil, cl, fmt.Errorf("failed to dial jump host: %w", err)
	}
	cl = append(cl, jumpClient.Close)

	netConn, err := jumpClient.Dial("tcp", target)
	if err != nil {
		return nil, cl, fmt.Errorf("failed to dial target through jump host: %w", err)
	}

	c, chans, reqs, err := gossh.NewClientConn(netConn, target, conf)
	if err != nil {
		return nil, cl, fmt.Errorf("failed to create client through jump host: %w", err)
	}
	return gossh.NewClient(c, chans, reqs), cl, nil
}

func shellAndWait(session *gossh.Session) error {
	log.Info("requesting shell")
	if err := session.Shell(); err != nil {
		return fmt.Errorf("failed to start shell: %w", err)
	}
	if err := session.Wait(); err != nil {
		var exitMissing *gossh.ExitMissingError
		if errors.As(err, &exitMissing) {
			log.Info("exit was missing, assuming exit 0")
			return nil
		}
		return fmt.Errorf("session failed: %w", err)
	}
	return nil
}

func runAndWait(session *gossh.Session, cmd string) error {
	log.Info("running", "command", cmd)
	if err := session.Run(cmd); err != nil {
		return fmt.Errorf("failed to run %q: %w", cmd, err)
	}
	return nil
}

type closers []func() error

func (c closers) close() {
	for _, closer := range c {
		if err := closer(); err != nil {
			if errors.Is(err, io.EOF) {
				continue
			}
			log.Warn("failed to close", "err", err)
		}
	}
}

// resetPty leaves the alternate screen and resets terminal attributes
// (the sequences wishlist emitted via termenv: ExitAltScreen, Reset, EraseDisplay).
func resetPty(w io.Writer) { //nolint:errcheck
	_, _ = fmt.Fprint(w, "\x1b[?1049l")
	_, _ = fmt.Fprint(w, "\x1b[0m")
	_, _ = fmt.Fprint(w, "\x1b[2J")
}

// --- remote auth ---

var errNoRemoteAgent = fmt.Errorf("no agent forwarded")

// remoteBestAuthMethod returns an auth method.
//
// It first tries to use ssh-agent; if that's not available, it creates and
// uses a new key pair.
func remoteBestAuthMethod(e *Endpoint, s ssh.Session, in io.Reader) ([]gossh.AuthMethod, agent.Agent, closers, error) {
	var methods []gossh.AuthMethod
	var agt agent.Agent
	var cls closers
	for _, m := range e.Authentications() {
		switch m {
		case authModePassword:
			method, err := passwordAuth(e, in, s)
			if err != nil {
				return nil, nil, cls, err
			}
			methods = append(methods, method)
		case authModeKeyboardInteractive:
			methods = append(methods, keyboardInteractiveAuth(in, s))
		case authModePublicKey:
			method, a, cl, err := tryRemoteAuthAgent(s)
			if err != nil {
				return nil, nil, cls, err
			}
			if method != nil {
				agt = a
				methods = append(methods, method)
				cls = append(cls, cl...)
			}
			newKey, err := tryNewKey()
			if err != nil {
				return nil, nil, nil, err
			}
			methods = append(methods, newKey)
		}
	}

	return methods, agt, cls, nil
}

func getRemoteAgent(s ssh.Session) (agent.Agent, closers, error) {
	_, _ = s.SendRequest("auth-agent-req@openssh.com", true, nil)
	if !ssh.AgentRequested(s) {
		return nil, nil, errNoRemoteAgent
	}

	l, err := ssh.NewAgentListener()
	if err != nil {
		return nil, nil, err
	}
	go ssh.ForwardAgentConnections(l, s)

	conn, err := net.Dial(l.Addr().Network(), l.Addr().String())
	if err != nil {
		return nil, closers{l.Close}, err
	}

	return agent.NewClient(conn), closers{l.Close, conn.Close}, nil
}

// tryRemoteAuthAgent will try to use an ssh-agent to authenticate.
func tryRemoteAuthAgent(s ssh.Session) (gossh.AuthMethod, agent.Agent, closers, error) {
	agt, cls, err := getRemoteAgent(s)
	if err != nil {
		if errors.Is(err, errNoRemoteAgent) {
			wish.Errorln(s, fmt.Errorf("wishlist: ssh agent not available"))
			return nil, nil, cls, nil
		}
		return nil, nil, cls, err
	}

	signers, _ := agt.Signers()
	for _, signer := range signers {
		log.Info(
			"offering public key via ssh agent",
			"key.type", signer.PublicKey().Type(),
			"key.fingerprint", gossh.FingerprintSHA256(signer.PublicKey()),
		)
	}
	return gossh.PublicKeysCallback(agt.Signers), agt, cls, nil
}

// tryNewKey will create a .wishlist/client_ed25519 keypair if one does not
// exist. It returns an auth method that uses the keypair.
func tryNewKey() (gossh.AuthMethod, error) {
	path, err := filepath.Abs(".wishlist/client_ed25519")
	if err != nil {
		return nil, fmt.Errorf("could not create client key: %w", err)
	}

	key, err := keygen.New(path, nil, keygen.WithKeyType(keygen.Ed25519))
	if err != nil {
		return nil, fmt.Errorf("could not create new client key at %q: %w", path, err)
	}

	signer := key.Signer()
	if signer == nil {
		return nil, fmt.Errorf("could not create new client key at %q: no signer", path)
	}
	log.Info(
		"offering public key",
		"key.path", path,
		"key.type", signer.PublicKey().Type(),
		"key.fingerprint", gossh.FingerprintSHA256(signer.PublicKey()),
	)

	if !key.KeyPairExists() {
		if err := key.WriteKeys(); err != nil {
			return nil, fmt.Errorf("could not write key: %w", err)
		}
	}

	return gossh.PublicKeys(signer), nil
}

// hostKeyCallback returns a callback that verifies the host key against
// the known_hosts file at the given path, appending unknown hosts
// (trust on first use), as plain old `ssh` does.
func hostKeyCallback(e *Endpoint, path string) gossh.HostKeyCallback {
	return func(hostname string, remote net.Addr, key gossh.PublicKey) error {
		kh, err := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_APPEND, 0o600)
		if err != nil {
			return fmt.Errorf("failed to open known_hosts: %w", err)
		}
		defer func() { _ = kh.Close() }()

		callback, err := knownhosts.New(kh.Name())
		if err != nil {
			return fmt.Errorf("failed to check known_hosts: %w", err)
		}

		if err := callback(hostname, remote, key); err != nil {
			var kerr *knownhosts.KeyError
			if errors.As(err, &kerr) {
				if len(kerr.Want) > 0 {
					return fmt.Errorf("possible man-in-the-middle attack: %w - if your host's key changed, you might need to edit %q", err, kh.Name())
				}
				// host not in the known_hosts file yet: add it.
				fmt.Fprintln(kh, knownhosts.Line([]string{e.Address}, key)) //nolint:errcheck
				return nil
			}
			return fmt.Errorf("failed to check known_hosts: %w", err)
		}
		return nil
	}
}

func askUser(in io.Reader, echo bool) (string, error) {
	if !echo {
		if f, ok := in.(*os.File); ok && term.IsTerminal(int(f.Fd())) {
			bts, err := term.ReadPassword(int(f.Fd()))
			if err != nil {
				return "", fmt.Errorf("could not scan: %w", err)
			}
			return string(bts), nil
		}
		log.Warn("stdin is not a terminal, can't disable echo")
	}

	var answer string
	if _, err := fmt.Fscan(in, &answer); err != nil {
		return "", fmt.Errorf("could not scan: %w", err)
	}
	return answer, nil
}

// keyboardInteractiveAuth implements keyboard interactive authentication.
func keyboardInteractiveAuth(in io.Reader, out io.Writer) gossh.AuthMethod {
	scan := func(q string, echo bool) (string, error) {
		fmt.Fprint(out, q+" ") //nolint:errcheck
		answer, err := askUser(in, echo)
		if err != nil {
			return "", err
		}
		fmt.Fprintln(out) //nolint:errcheck
		return answer, nil
	}
	return gossh.KeyboardInteractive(func(name, instruction string, questions []string, echos []bool) (answers []string, err error) {
		fmt.Fprintln(out, name)        //nolint:errcheck
		fmt.Fprintln(out, instruction) //nolint:errcheck
		for i, q := range questions {
			answer, err := scan(q, echos[i])
			if err != nil {
				return nil, err
			}
			answers = append(answers, answer)
		}
		return answers, nil
	})
}

func passwordAuth(e *Endpoint, in io.Reader, out io.Writer) (gossh.AuthMethod, error) {
	fmt.Fprintf(out, "%s password: ", e.Address) //nolint:errcheck
	secret, err := askUser(in, false)
	if err != nil {
		return nil, fmt.Errorf("could not read password: %w", err)
	}
	return gossh.Password(secret), nil
}
