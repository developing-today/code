package pool

import (
	"context"
	"errors"
	"fmt"
	"strings"
	"sync"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

// resumeProbeTimeout bounds the check that a handed-on upstream session is
// still live. Attach runs before the listeners serve, so the bound is also how
// long a takeover can be held up by an upstream that has gone quiet.
const resumeProbeTimeout = 5 * time.Second

// InstanceHandoff is a live instance in transit to a successor. A stdio child's
// pipes travel beside it as file descriptors, not in the JSON. A streamable
// HTTP instance carries only its upstream session.
type InstanceHandoff struct {
	ID    string `json:"id"`
	Trace string `json:"trace"`
	Key   string `json:"key"`
	Root  string `json:"root,omitempty"`
	// Cwd is the creating caller's cwd, carried for the same reason
	// Root is: a successor replacing this instance must re-substitute
	// ${mcpx.cwd} from the caller that created it.
	Cwd string `json:"cwd,omitempty"`
	// ExecStamp and ExecIdentity are the executable identity the instance
	// was started with, resolved from its effective spawn cwd. They travel
	// with the handoff so a successor's exec watch compares the adopted
	// child against the executable it is actually running: without them a
	// resumed instance reads as zero-valued, and the first check treats
	// its unchanged executable as newly changed and restarts it.
	ExecStamp    config.ExecStamp        `json:"execStamp"`
	ExecIdentity string                  `json:"execIdentity,omitempty"`
	StartedAt    time.Time               `json:"startedAt"`
	LastUsed     time.Time               `json:"lastUsed"`
	Calls        int64                   `json:"calls"`
	EraSource    string                  `json:"eraSource,omitempty"`
	LegacyLane   bool                    `json:"legacyLane,omitempty"`
	Subscribed   []string                `json:"subscribed,omitempty"`
	Stdio        *mcpclient.StdioHandoff `json:"stdio"`
	HTTP         *mcpclient.HTTPHandoff  `json:"http,omitempty"`
	Session      mcpclient.Session       `json:"session"`
	// Supervised marks an instance whose child lives under a supervisor
	// (#9963), not under the daemon: it travels as metadata only, with
	// no pipes beside it. The successor attaches to the supervisor per
	// key after commit (see AdoptSupervisedAfterTakeover), so every
	// lane — not just the default — survives the takeover.
	Supervised bool `json:"supervised,omitempty"`
}

// PoolHandoff is one pool's children in transit. PoolID names the process
// definition, so a successor matches it to its own pool of the same identity.
// Server is the pool's server name, carried so a successor can name the
// server in what it reports about a handed session it cannot adopt.
type PoolHandoff struct {
	PoolID    string            `json:"poolId"`
	Server    string            `json:"server,omitempty"`
	Seq       int               `json:"seq"`
	Instances []InstanceHandoff `json:"instances"`
}

// ErrBusy is returned by Detach while calls are in flight or a child is still
// starting. Nothing has changed when it is returned, so the caller may retry.
var ErrBusy = errors.New("calls in flight")

// Detach takes the pool out of service so a successor can serve its live
// stdio children and HTTP sessions. Every other instance stays parked until
// Commit closes it or Restore puts it back.
func (p *Pool) Detach() (*PoolHandoff, error) {
	p.mu.Lock()
	if p.closed {
		p.mu.Unlock()
		return nil, errors.New("pool is closed")
	}
	if p.starting > 0 {
		p.mu.Unlock()
		return nil, fmt.Errorf("server %q: a child is starting: %w", p.cfg.Name, ErrBusy)
	}
	for _, in := range p.instances {
		if in.holders > 0 {
			p.mu.Unlock()
			return nil, fmt.Errorf("server %q: %w", p.cfg.Name, ErrBusy)
		}
	}
	p.closed = true
	parked := p.instances
	p.parked = parked
	p.instances = nil
	seq := p.seq
	metas := make([]InstanceHandoff, len(parked))
	for i, in := range parked {
		metas[i] = in.describe(p)
	}
	p.cond.Broadcast()
	p.mu.Unlock()

	var handed []*Instance
	var out []InstanceHandoff
	for i, in := range parked {
		if !in.Client.Alive() {
			continue
		}
		meta := metas[i]
		switch in.transport.(type) {
		case *mcpclient.StdioTransport:
			h, err := in.Client.Detach()
			if err != nil {
				p.restore(handed)
				return nil, fmt.Errorf("server %q: %w", p.cfg.Name, err)
			}
			meta.Stdio = h.Stdio
			meta.Session = h.Session
		case *mcpclient.HTTPTransport:
			hs, ok := in.Client.HTTPSession()
			if !ok || hs.SessionID == "" {
				continue
			}
			meta.HTTP = &hs
			meta.Session = in.Client.SessionState()
		case *mcpclient.SupervisedTransport:
			// The child belongs to its supervisor, not to this daemon,
			// so there are no pipes to hand over: the metadata alone
			// tells the successor which lanes to attach per key after
			// commit. The meta is emitted but the instance is NOT
			// added to handed, so Commit closes this daemon's
			// supervisor connection promptly (EOF clears the
			// attachment) instead of holding it until process exit.
			meta.Supervised = true
			meta.Session = in.Client.SessionState()
			out = append(out, meta)
			continue
		default:
			continue
		}
		out = append(out, meta)
		handed = append(handed, in)
	}
	p.mu.Lock()
	p.handed = handed
	p.mu.Unlock()
	return &PoolHandoff{PoolID: p.PoolID(), Server: p.cfg.Name, Seq: seq, Instances: out}, nil
}

// Commit finishes a detach the successor accepted: handed children now belong
// to the successor, and everything else parked is closed.
func (p *Pool) Commit() {
	p.mu.Lock()
	parked, handed := p.parked, p.handed
	p.parked, p.handed = nil, nil
	p.mu.Unlock()
	released := make(map[*Instance]bool, len(handed))
	for _, in := range handed {
		released[in] = true
		if _, ok := in.transport.(*mcpclient.HTTPTransport); ok {
			in.Client.Abandon()
		} else {
			in.Client.Release()
		}
	}
	for _, in := range parked {
		if !released[in] {
			_ = in.Client.Close()
		}
	}
}

// Restore undoes a Detach the successor did not accept. The children never
// stopped and their pipes were only paused, so the pool carries on as before.
func (p *Pool) Restore() {
	p.mu.Lock()
	handed := p.handed
	p.handed = nil
	p.mu.Unlock()
	p.restore(handed)
}

func (p *Pool) restore(handed []*Instance) {
	for _, in := range handed {
		if _, ok := in.transport.(*mcpclient.StdioTransport); ok {
			in.Client.Reattach()
		}
	}
	p.mu.Lock()
	p.instances = p.parked
	p.parked = nil
	p.closed = false
	// A takeover rollback returns parked children to service. The exec
	// watch exits while the pool is closed (see watchExec), so restart
	// it here — otherwise this pool never notices executable changes
	// again. watchExecLocked no-ops when the watcher survived (a short
	// closed window with no tick inside it) or when the pool has no
	// exec check configured.
	p.watchExecLocked()
	p.cond.Broadcast()
	p.mu.Unlock()
}

// describe is the instance's record without its pipes. p.mu is held; the
// executable identity is read under p.execMu, which guards it everywhere
// else (see Pool).
func (i *Instance) describe(p *Pool) InstanceHandoff {
	i.subMu.Lock()
	subs := make([]string, 0, len(i.subscribed))
	for uri := range i.subscribed {
		subs = append(subs, uri)
	}
	i.subMu.Unlock()
	p.execMu.Lock()
	execStamp, execIdentity := i.execStamp, i.execIdentity
	p.execMu.Unlock()
	return InstanceHandoff{
		ID:           i.ID,
		Trace:        i.trace,
		Key:          i.key,
		Root:         i.root,
		Cwd:          i.cwd,
		ExecStamp:    execStamp,
		ExecIdentity: execIdentity,
		StartedAt:    i.startedAt,
		LastUsed:     i.lastUsed,
		Calls:        i.calls.Load(),
		EraSource:    i.eraSource,
		LegacyLane:   i.legacyLane,
		Subscribed:   subs,
	}
}

// Adopted is an instance taken from a predecessor. Nothing reads a stdio
// child's pipes or contacts an upstream until Attach, so Abort can give them
// back untouched.
type Adopted struct {
	handoff InstanceHandoff
	tr      mcpclient.Transport
}

// Adopt takes the pipes of each handed stdio child that is still running. A
// child that has exited is dropped; any other failure releases what was taken.
// HTTP sessions are taken by their own pool, see AdoptSessions.
func Adopt(hs []InstanceHandoff) ([]*Adopted, error) {
	var out []*Adopted
	for _, h := range hs {
		if h.Stdio == nil {
			if h.HTTP != nil {
				continue
			}
			if h.Supervised {
				// A supervised child is not handed over: its
				// supervisor outlives both daemons, and the
				// successor attaches per key after commit (see
				// AdoptSupervisedAfterTakeover). Nothing to adopt
				// here.
				continue
			}
			abortAll(out)
			return nil, fmt.Errorf("instance %s: no child or session to adopt", h.ID)
		}
		tr, err := mcpclient.AdoptStdio(*h.Stdio)
		if errors.Is(err, mcpclient.ErrChildGone) {
			continue
		}
		if err != nil {
			abortAll(out)
			return nil, fmt.Errorf("instance %s: %w", h.ID, err)
		}
		out = append(out, &Adopted{handoff: h, tr: tr})
	}
	return out, nil
}

// AdoptSessions prepares the upstream HTTP sessions a predecessor handed on.
// Nothing is contacted here; Attach checks each session is still live.
func (p *Pool) AdoptSessions(hs []InstanceHandoff) ([]*Adopted, error) {
	var out []*Adopted
	for _, h := range hs {
		if h.HTTP == nil {
			continue
		}
		// Adoption dials an HTTP endpoint; nothing spawns, so the
		// stored config is its own effective definition here.
		tr, err := p.dial(context.Background(), p.cfg, "", "")
		if err != nil {
			abortAll(out)
			return nil, fmt.Errorf("instance %s: %w", h.ID, err)
		}
		ht, ok := tr.(*mcpclient.HTTPTransport)
		if !ok {
			_ = tr.Close()
			abortAll(out)
			return nil, fmt.Errorf("instance %s: server %q is not a streamable HTTP upstream", h.ID, p.cfg.Name)
		}
		ht.Resume(*h.HTTP)
		out = append(out, &Adopted{handoff: h, tr: tr})
	}
	return out, nil
}

// TerminateOrphanedSession ends a handed upstream HTTP session that no pool
// in the successor's configuration adopted — its server was removed, or its
// definition changed enough to be a different pool. Call it only after the
// handoff has committed: before that the predecessor still owns the session.
// A session that cannot be terminated is not dropped silently: the lifecycle
// event names the server and the session left to expire upstream.
func TerminateOrphanedSession(server string, h InstanceHandoff) {
	if h.HTTP == nil {
		return
	}
	if err := mcpclient.TerminateHTTPSession(*h.HTTP); err != nil {
		lifecycle("upstream.session.orphaned", map[string]any{
			"server":  server,
			"session": h.HTTP.SessionID,
			"reason":  err.Error(),
		})
		return
	}
	lifecycle("upstream.session.terminated", map[string]any{
		"server":  server,
		"session": h.HTTP.SessionID,
	})
}

// Abort releases an adopted instance that will not be served.
func (a *Adopted) Abort() {
	switch tr := a.tr.(type) {
	case *mcpclient.StdioTransport:
		_, _ = tr.Detach()
	case *mcpclient.HTTPTransport:
		tr.Abandon()
	}
}

func abortAll(ads []*Adopted) {
	for _, a := range ads {
		a.Abort()
	}
}

// Close ends an adopted child that no pool wants.
func (a *Adopted) Close() {
	_ = a.tr.Close()
}

// Attach serves adopted instances from this pool, resuming each session. Call
// it only after the handoff has committed. HTTP sessions are probed first, and
// one the upstream no longer knows is dropped, so its next call starts afresh.
func (p *Pool) Attach(ads []*Adopted, seq int) {
	var sessions []*Adopted
	p.mu.Lock()
	for _, a := range ads {
		if _, ok := a.tr.(*mcpclient.HTTPTransport); ok {
			sessions = append(sessions, a)
			continue
		}
		in := p.resumeInstance(a)
		in.Client.Activate()
		if !p.guardAdopted(in) {
			continue
		}
		p.instances = append(p.instances, in)
	}
	if seq > p.seq {
		p.seq = seq
	}
	p.cond.Broadcast()
	p.mu.Unlock()

	var wg sync.WaitGroup
	for _, a := range sessions {
		wg.Add(1)
		go func(a *Adopted) {
			defer wg.Done()
			p.attachSession(a)
		}(a)
	}
	wg.Wait()
}

func (p *Pool) resumeInstance(a *Adopted) *Instance {
	h := a.handoff
	opts := mcpclient.Options{ClientName: "mcpx", ClientVersion: Version}
	ref := &instanceRef{p: p}
	p.installServerHooks(&opts, ref)
	cl := mcpclient.Resume(a.tr, h.Session, opts)
	p.subscribeServerEvents(cl)
	in := &Instance{
		ID:           h.ID,
		Client:       cl,
		transport:    a.tr,
		key:          h.Key,
		root:         h.Root,
		cwd:          h.Cwd,
		execStamp:    h.ExecStamp,
		execIdentity: h.ExecIdentity,
		trace:        h.Trace,
		startedAt:    h.StartedAt,
		lastUsed:     h.LastUsed,
		eraSource:    h.EraSource,
		legacyLane:   h.LegacyLane,
		subscribed:   make(map[string]bool, len(h.Subscribed)),
	}
	in.calls.Store(h.Calls)
	for _, uri := range h.Subscribed {
		in.subscribed[uri] = true
	}
	ref.set(in)
	// A session adopted in a takeover gets the same cold-restart
	// persistence a started one does (#1415): without it, a session id
	// rotated after adoption never reaches the store, and a session
	// adopted from a pre-persistence daemon has no record at all. The
	// fingerprint is over the effective config for the adopted scope;
	// if it cannot be resolved, persistence is skipped, not fatal --
	// the adoption itself is unaffected.
	eff, err := p.cfg.Effective(h.Root, h.Cwd)
	p.installSessionPersistence(eff, h.Key, h.LegacyLane, ref, in, cl, a.tr)
	if err == nil {
		p.saveUpstreamSession(eff, h.Key, h.LegacyLane, ref)
	}
	return in
}

// attachSession serves a handed-on HTTP session once the upstream has
// confirmed it. A session it no longer knows, or cannot reach, is closed
// without a DELETE and left for the next call to replace.
func (p *Pool) attachSession(a *Adopted) {
	in := p.resumeInstance(a)
	in.Client.Activate()
	ctx, cancel := context.WithTimeout(context.Background(), resumeProbeTimeout)
	err := in.Client.Ping(ctx)
	cancel()
	if err != nil {
		in.Client.Abandon()
		lifecycle("upstream.session.reinit", map[string]any{
			"server":  p.cfg.Name,
			"session": a.handoff.HTTP.SessionID,
			"reason":  err.Error(),
		})
		return
	}
	if !p.guardAdopted(in) {
		return
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.closed {
		in.Client.Abandon()
		return
	}
	p.instances = append(p.instances, in)
	p.cond.Broadcast()
}

// guardAdopted runs the self-connection guard (#1877) over a resumed
// session before Attach publishes it. Adoption bypasses startLane --
// the session was handshaken by a predecessor, possibly one predating
// the guard -- so an aggregate self upstream adopted across an
// upgrade would otherwise keep serving and re-caching its proxied
// catalogue without ever being checked (Codex review on PR 2975).
// It reports whether the instance may be served; a refusal has
// already closed the client and dropped the cached schemas.
func (p *Pool) guardAdopted(in *Instance) bool {
	cl := in.Client
	if cl.Metadata().ServerInfo.Name != ownServerName {
		return true
	}
	ctx, cancel := context.WithTimeout(context.Background(), resumeProbeTimeout)
	defer cancel()
	return p.guardSelfConnection(ctx, cl, in.transport) == nil
}

// PoolID is the identity this pool's process definition shares with others:
// its configuration and the executable it was created to run. The executable
// is the one recorded when the pool was made, not the one on disk now, so a
// binary replaced since then makes a successor or a reload start a new pool
// rather than adopt children running the old program.
func (p *Pool) PoolID() string { return p.cfg.PoolID() + "/" + p.ExecIdentity() }

// ExecIdentity is the executable identity the pool's children are running: the
// one recorded when the pool was made, or the one a restart for a changed
// executable moved it to.
func (p *Pool) ExecIdentity() string {
	p.execMu.Lock()
	defer p.execMu.Unlock()
	return p.exec
}

// AdoptRunningSupervised is the state-dir scan of #9962 (Phase 2 of
// #1384): when a supervisor for this pool's server is already running —
// left behind by a previous daemon — adopt its child as this pool's
// instance by attaching, instead of handing the instance off or
// spawning a duplicate. It reports whether an instance was adopted.
// No live supervisor, a supervisor another daemon is attached to, and
// a pool that already serves the default lane are all quiet no-ops:
// the ordinary spawn path (attach-or-spawn) covers them on first use.
func (p *Pool) AdoptRunningSupervised(ctx context.Context) bool {
	adopted, _ := p.AdoptRunningSupervisedDetailed(ctx)
	return adopted
}

// AdoptRunningSupervisedDetailed is AdoptRunningSupervised with the
// transient already-attached refusal distinguished from every other
// quiet no-op. The predecessor closes its supervisor socket on commit,
// but the supervisor clears the attachment asynchronously on EOF, so a
// successor that scans immediately can still be refused as already
// attached. Only that refusal is worth a bounded retry at the takeover
// call site; at daemon startup it still means a live predecessor owns
// the child and must stay a no-op.
func (p *Pool) AdoptRunningSupervisedDetailed(ctx context.Context) (adopted bool, alreadyAttached bool) {
	if p.cfg == nil || !p.cfg.Stdio() || !p.cfg.Mcpx.SupervisedEnabled() {
		return false, false
	}
	return p.adoptSupervisedDetailed(ctx, p.cfg.Scope.Resolve(config.CallContext{}), false)
}

// AdoptSupervisedLane attaches one handed supervised lane after a takeover
// commits: the child the handoff names under rs.Key kept running under its
// supervisor, and this pool serves it instead of spawning a duplicate. Only
// the transient already-attached refusal is distinguished, for the same
// bounded retry the default-lane scan gets; every other quiet no-op stays
// quiet. Root and Cwd come from the handoff so ${mcpx.cwd} re-substitutes
// for the caller that created the lane. Legacy follows its own supervisor
// beside the modern one (see SupervisedLaneKey); the lane flag says which.
func (p *Pool) AdoptSupervisedLane(ctx context.Context, rs config.ResolvedScope, legacy bool) (adopted bool, alreadyAttached bool) {
	if p.cfg == nil || !p.cfg.Stdio() || !p.cfg.Mcpx.SupervisedEnabled() {
		return false, false
	}
	return p.adoptSupervisedDetailed(ctx, rs, legacy)
}

func (p *Pool) adoptSupervisedDetailed(ctx context.Context, rs config.ResolvedScope, legacy bool) (adopted bool, alreadyAttached bool) {
	p.mu.Lock()
	if p.closed || p.starting > 0 || p.findLaneLocked(rs.Key, legacy) != nil {
		p.mu.Unlock()
		return false, false
	}
	p.starting++
	p.mu.Unlock()

	in, err := p.startLaneMode(ctx, legacy, rs, dialAttachOnly)

	p.mu.Lock()
	p.starting--
	if err != nil {
		// A supervisor protocol-version refusal is the one adoption
		// failure status must name (#9963): record it as the pool's
		// last error instead of silently working around the
		// supervisor, so `mcpx status` shows why this server is not
		// running. Other adoption failures (no supervisor yet,
		// another daemon attached) stay quiet no-ops: the ordinary
		// spawn path covers them on first use.
		if mcpclient.IsProtocolRefusal(err) {
			p.lastErr = err
		}
		p.cond.Broadcast()
		p.mu.Unlock()
		return false, mcpclient.IsSupervisorRefusal(err) && strings.Contains(err.Error(), "already attached")
	}
	if p.closed || p.findLaneLocked(rs.Key, legacy) != nil {
		// The pool moved on while the attach was in flight; retire
		// the duplicate the same way Acquire does.
		p.cond.Broadcast()
		p.mu.Unlock()
		go func() { _ = in.Client.Close() }()
		return false, false
	}
	in.key = rs.Key
	in.lastUsed = time.Now()
	p.instances = append(p.instances, in)
	p.cond.Broadcast()
	p.mu.Unlock()
	return true, false
}
