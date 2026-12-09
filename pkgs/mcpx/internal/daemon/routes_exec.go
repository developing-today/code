package daemon

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/developing-today/code/pkgs/mcpx/internal/runner"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/artifacts"
	"github.com/developing-today/code/pkgs/mcpx/internal/codegen"
	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/execsvc"
	"github.com/developing-today/code/pkgs/mcpx/internal/scriptresolve"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
	"github.com/developing-today/code/pkgs/mcpx/internal/tasks"
)

// routesExec registers running a script on the daemon and fetching what it
// produced.
//
// Why the daemon runs scripts at all: `mcpx exec` has always run the script
// in the CLI process, which is right when a person is at a terminal and
// impossible otherwise. A caller with no mcpx binary -- the opencode plugin,
// which holds a socket and nothing else -- cannot run one. A daemon on
// another machine cannot be asked to. POST /v1/exec is the same execution
// through the same service, with the daemon as the host.
func (s *Server) routesExec(mux *http.ServeMux) {
	s.route(mux, "POST /v1/exec", s.handleExec)
	s.route(mux, "POST /v1/artifacts", s.handleArtifactPut)
	s.route(mux, "GET /v1/artifacts", s.handleArtifactList)
	s.route(mux, "GET /v1/artifacts/{id}", s.handleArtifactGet)
	s.route(mux, "DELETE /v1/artifacts/{id}", s.handleArtifactDelete)
}

// ---- resolved settings, daemon side ----

// execSettings resolves the exec and artifact knobs for this daemon.
//
// The daemon is a separate process from the CLI, so it cannot be handed the
// CLI's resolved set. It reads the same two layers that survive a process
// boundary: the configuration file it was started with, and the environment.
// Flags belong to the command that was typed and do not apply to a request
// arriving over a socket an hour later.
func (s *Server) execSettings() *settings.Set {
	s.execSetOnce.Do(func() {
		sch, err := settings.New(settings.Registry())
		if err != nil {
			s.logger.Printf("settings registry is invalid: %v", err)
			return
		}
		set := settings.NewSet(sch)
		if s.cfg != nil && s.cfg.Path != "" {
			// The path the settings were read from, kept with them:
			// script.cwd=config has to resolve against the directory
			// of the file this policy came from, not of whichever file
			// a later reload moved s.cfg to (#2611 review).
			s.execSetPath = s.cfg.Path
			if b, rerr := os.ReadFile(s.cfg.Path); rerr == nil {
				var doc map[string]any
				if json.Unmarshal(config.StripJSONC(b), &doc) == nil {
					_ = sch.ApplyFile(set, doc, s.cfg.Path, 0)
				}
			}
		}
		_ = sch.ApplyEnv(set, settings.Environ())
		s.execSet = set
	})
	if s.execSet == nil {
		sch, _ := settings.New(settings.Registry())
		return settings.NewSet(sch)
	}
	return s.execSet
}

// Artifacts opens the outbox, once.
//
// A daemon whose state directory cannot hold a database still serves tools;
// it just cannot hold artifacts, and says so when one is offered rather than
// failing every request.
func (s *Server) Artifacts() (*artifacts.Store, error) {
	s.artifactsOnce.Do(func() {
		set := s.execSettings()
		if !set.Bool("artifacts.enabled") {
			s.artifactsErr = errors.New("artifacts are disabled (artifacts.enabled)")
			return
		}
		st, err := artifacts.Open(artifacts.Options{
			Dir:      filepath.Join(s.paths.State, "artifacts"),
			TTL:      set.Duration("artifacts.ttl"),
			IdleTTL:  set.Duration("artifacts.idleTtl"),
			MaxAge:   set.Duration("artifacts.maxAge"),
			MaxBytes: set.Bytes("artifacts.maxBytes"),
			Quota:    set.Bytes("artifacts.quota"),
		})
		if err != nil {
			s.artifactsErr = err
			return
		}
		s.artifactStore = st
		// Expired artifacts are other people's bytes on this machine's disk.
		// Sweeping them on a timer rather than on access means a store nobody
		// reads still shrinks.
		go s.collectArtifacts(set.Duration("artifacts.gcInterval"))
	})
	return s.artifactStore, s.artifactsErr
}

func (s *Server) collectArtifacts(every time.Duration) {
	if every <= 0 {
		every = defaults.ArtifactGCInterval
	}
	t := time.NewTicker(every)
	defer t.Stop()
	for range t.C {
		if s.artifactStore == nil {
			return
		}
		if n, err := s.artifactStore.GC(time.Now()); err != nil {
			s.logger.Printf("artifact gc: %v", err)
		} else if n > 0 {
			s.logger.Printf("collected %d expired artifacts", n)
		}
	}
}

// ---- the exec service ----

// registrySource generates the client module from the pools the daemon
// already holds, with no HTTP round trip to itself.
type registrySource struct {
	reg      *Registry
	endpoint string
	// recipes supplies the saved scripts search() surfaces inside a
	// script (CODE-36); nil means none are offered.
	recipes func() []codegen.RecipeMeta
}

func (r registrySource) recipeMetas() []codegen.RecipeMeta {
	if r.recipes == nil {
		return nil
	}
	return r.recipes()
}

func (r registrySource) ClientModule(_ context.Context, ns []string) (string, error) {
	nss, err := r.reg.CodegenNamespaces(ns, config.Profile{})
	if err != nil {
		return "", err
	}
	// No session baked in: several concurrent runs share one generated file
	// and each must keep its own, which is what gives them separate pooled
	// instances. The runner passes it through the environment instead.
	return codegen.ModuleWithRecipes(nss, r.endpoint, "", r.recipeMetas()), nil
}

func (r registrySource) Globals(_ context.Context, ns []string) (string, error) {
	nss, err := r.reg.CodegenNamespaces(ns, config.Profile{})
	if err != nil {
		return "", err
	}
	return codegen.GlobalDeclarations(nss), nil
}

// ClientModuleFor renders the generated client for one named script
// language (#1917 Phase 2): the module installed beside a script of that
// language and its ambient declarations. Today "python" is the only name a
// caller asks for; any unknown name is an error, never the default target.
func (r registrySource) ClientModuleFor(_ context.Context, language string, ns []string) (module, globals string, err error) {
	lang, ok := codegen.Lookup(language)
	if !ok {
		return "", "", fmt.Errorf("unknown script language %q", language)
	}
	nss, err := r.reg.CodegenNamespaces(ns, config.Profile{})
	if err != nil {
		return "", "", err
	}
	if lang.Name == codegen.TypeScript.Name {
		return codegen.ModuleWithRecipes(nss, r.endpoint, "", r.recipeMetas()), lang.EmitGlobals(nss), nil
	}
	return lang.EmitModule(nss, r.endpoint, ""), lang.EmitGlobals(nss), nil
}

func (r registrySource) Namespaces(_ context.Context, ns []string) ([]string, error) {
	nss, err := r.reg.CodegenNamespaces(ns, config.Profile{})
	if err != nil {
		return nil, err
	}
	out := make([]string, 0, len(nss))
	for _, n := range nss {
		out = append(out, n.Name)
	}
	return out, nil
}

// ExecService builds the service a /v1/exec request runs through.
func (s *Server) ExecService() *execsvc.Service {
	set := s.execSettings()
	store, _ := s.Artifacts()
	lim := execsvc.DefaultLimits()
	lim.Timeout = set.Duration("exec.timeout")
	lim.Runtime = set.String("script.runtime")
	lim.Language = set.String("script.language")
	lim.Permissions = set.String("script.permissions")
	lim.Interpreter = set.String("script.interpreter")
	lim.CwdPolicy = set.String("script.cwd")
	lim.Devshell = set.String("script.devshell")
	// A malformed definition is reported by the run that needs it, rather
	// than failing every other route that builds a service.
	lim.Setup, lim.SetupErr = runner.ParseSetup(set.String("script.runtimes"),
		set.List("script.runtimeOrder"), set.String("script.profiles"))
	lim.CaptureConsole = set.Bool("script.captureConsole")
	lim.Typecheck = set.String("script.check")
	lim.Compile = set.String("script.compile")
	lim.TypeCheckOnError = set.String("script.checkOnError")
	lim.TypeCheckOnUnsupported = set.String("script.checkOnUnsupported")
	lim.CheckJs = set.Bool("script.checkJs")
	lim.Imports = set.String("script.imports")
	lim.ImportsOnDynamic = set.String("script.importsOnDynamic")
	lim.ImportsOnMissing = set.String("script.importsOnMissing")
	lim.ImportsCrossProject = set.String("script.importsCrossProject")
	lim.ImportsNetwork = set.String("script.importsNetwork")
	lim.Delivery = set.String("artifacts.delivery")
	lim.InlineMaxBytes = set.Bytes("artifacts.inlineMaxBytes")
	lim.ChunkBytes = set.Bytes("artifacts.chunkBytes")
	lim.InterceptImages = set.Bool("artifacts.interceptImages")
	lim.StdoutLimit = set.Bytes("exec.maxOutputBytes")
	lim.ResultBudget = set.Bytes("script.resultBudget")

	// script.cwd=config resolves against the directory holding the
	// configuration the exec policy was built from -- the file
	// execSettings read, not whichever file a reload has since moved
	// s.cfg to. Without it every /v1/exec run under that policy fails in
	// ResolveCwd before the script starts; with s.cfg it could point at
	// the wrong directory after a reload (#2611 review).
	configDir := ""
	if s.execSetPath != "" {
		configDir = filepath.Dir(s.execSetPath)
	} else if cfg := s.currentConfig(); cfg != nil && cfg.Path != "" {
		configDir = filepath.Dir(cfg.Path)
	}

	svc := &execsvc.Service{
		Src: registrySource{reg: s.reg, endpoint: s.endpoint, recipes: s.recipeMetas},
		// Daemon-side script resolution (#2168) reads the same
		// paths.scripts setting the CLI reads, resolved from this
		// daemon's configuration file and environment — there is no
		// daemon-specific list (the #1919 scope question, answered on
		// #2168).
		Scripts:   s.execFileResolver(""),
		Store:     store,
		Endpoint:  s.endpoint,
		Socket:    s.paths.Socket,
		ConfigDir: configDir,
		Calls:     s.callRegistry(), // The script the daemon runs is on the daemon's machine by
		// definition, so a path it hands to artifact() is a path the store
		// can link rather than read.
		Local: true,
		// #1975: scripts this daemon hosts must be able to authenticate
		// back to it. Hand the service the token this server enforces,
		// resolved from the same set the bearer middleware reads, so a
		// file- or flag-configured token reaches daemon-hosted scripts
		// and not only ones the daemon's environment exported.
		BearerToken: BearerToken(s.set),
		Limits:      lim,
		// Kept between runs so the runtime's module cache stays warm, and
		// one directory per catalogue so two configurations cannot
		// overwrite each other's generated client.
		WorkRoot: filepath.Join(s.paths.Cache, "exec"),
		Release: func(ctx context.Context, session string) error {
			s.reg.ReleaseCaller(session)
			return nil
		},
	}
	// Config-declared hooks apply to every run this daemon performs; a
	// caller's own hooks append to them. Configured code is code the
	// caller did not send, so it is gated by hooks.autonomy exactly as
	// the CLI's hookGate gates it: below `run` it does not execute.
	// Caller-supplied hooks (Options.Hooks) are the caller's own code
	// and are not governed by the gate.
	if s.cfg != nil && settings.AutonomyAtLeast(set.String("hooks.autonomy"), "run") {
		for _, h := range s.cfg.ScriptHooks() {
			svc.Hooks = append(svc.Hooks, execsvc.Hook{Phase: h.Phase, Script: h.Script, Prompt: h.Prompt, Effect: h.Effect, Model: h.Model, Name: h.Name})
		}
	}
	return svc
}

// modelLayerForExec resolves this request's model layer onto an
// exec service: the provider a prompt hook asks, the build error
// when one was configured but could not be built, and the token cap
// prompt generation runs under (the request policy's
// prompt.maxTokens bounded by model.budget).
//
// Every entry point that can run config-declared prompt hooks goes
// through it. /v1/exec did from the start; /v1/ask with kind: exec
// (routes_proto.go runAsk) and script-backed tools (scriptview.go)
// built their service bare, so a prompt hook on those routes always
// reported no provider configured even with valid model.* settings
// (Codex review, PR #9021).
func (s *Server) modelLayerForExec(ctx context.Context, svc *execsvc.Service, session string) {
	pol := s.policyFor(ctx)
	svc.ModelMaxTokens = modelMaxTokens(pol.PromptMaxTokens, pol.ModelBudget)
	svc.ModelDefault = pol.ModelDefault
	svc.PromptModel = strings.TrimSpace(pol.PromptModel)
	// (nil, nil) — no layer configured — leaves ModelProvider nil,
	// and a prompt hook reports its advice unavailable in its frame;
	// a build error is kept on the service so the frame can name it
	// instead of looking like no provider was configured.
	if prov, merr := s.modelLayer(ctx, session); merr != nil {
		svc.ModelProviderErr = merr
	} else {
		svc.ModelProvider = prov
	}
}

// ---- POST /v1/exec ----

type execReq struct {
	Source  string          `json:"source"`
	File    string          `json:"file"`
	Options execsvc.Options `json:"options"`
}

func (s *Server) handleExec(w http.ResponseWriter, r *http.Request) {
	var req execReq
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, s.bodyBytes("http.callBodyLimit", defaults.HTTPCallBodyLimit))).Decode(&req); err != nil {
		writeErr(w, http.StatusBadRequest, err)
		return
	}
	if strings.TrimSpace(req.Source) == "" && req.File == "" {
		writeErr(w, http.StatusBadRequest, errors.New("source is required"))
		return
	}
	// The script's generated client is rendered from the cached catalogue;
	// on a cold daemon that would be empty (same hazard as handleClient).
	s.warmIfCold(r.Context())
	// Before any run path below, so a script that reaches a server waiting for
	// a secret is refused now and not after its first statement has run.
	if refusal := s.refuseUnreadyScript(req); refusal != nil {
		writeJSON(w, http.StatusConflict, refusal.Body())
		return
	}
	svc := s.ExecService()
	// exec.maxOutputBytes is call-scoped (settings/exec.go), so a value the
	// client sent for this one request (--exec-max-output-bytes, forwarded
	// via X-Mcpx-Settings) must govern this execution. ExecService builds
	// from the daemon's cached startup settings and cannot see it; apply
	// the request-resolved value to the service this request runs through.
	callSet := s.callSettings(r)
	svc.Limits.StdoutLimit = callSet.Bytes("exec.maxOutputBytes")
	// script.resultBudget is call-scoped for the same reason (#21058).
	svc.Limits.ResultBudget = callSet.Bytes("script.resultBudget")
	// Prompt hooks (#5276) resolve through this request's model layer.
	s.modelLayerForExec(r.Context(), svc, req.Options.Session)

	// A task is a handle now and the result later, which is the right shape
	// for a script that takes minutes: holding a request open that long
	// invites every intermediary between here and the caller to time it out.
	if req.Options.Task != nil {
		store := s.taskStore()
		// A caller that named no retention gets the configured one rather
		// than the built-in constant, which is what tasks.ttl was for.
		ttl := req.Options.Task.TTL
		if ttl <= 0 {
			ttl = s.set.Duration("tasks.ttl").Milliseconds()
		}
		// The task counts against the caller's identity — the session
		// named in the options or the header, else its run — so one
		// caller's tasks cannot exhaust another's cap; only a caller
		// that named nothing lands in the unbound bucket (an empty
		// requestor, which Start maps there), capped like any other.
		requestor := tasks.Caller(firstNonEmpty(req.Options.Session, r.Header.Get("X-Mcpx-Session"), r.Header.Get("X-Mcpx-Run")))
		t, terr := store.Start(requestor, ttl, func(ctx context.Context) (any, *tasks.Fault) {
			res, err := svc.Run(ctx, execsvc.Request{Source: req.Source, File: req.File, Opts: req.Options, CallSettings: r.Header.Get(CallSettingsHeader)}, nil)
			if err != nil && res == nil {
				return nil, &tasks.Fault{Code: -32603, Message: err.Error()}
			}
			return res, nil
		})
		if terr != nil {
			writeErr(w, http.StatusTooManyRequests, terr)
			return
		}
		writeJSON(w, http.StatusAccepted, map[string]any{"task": t})
		return
	}

	// Structured unless asked otherwise. A caller over HTTP wants fields, not
	// text it has to scrape; the terminal default lives in the CLI, where
	// there is a terminal.
	switch req.Options.Output {
	case execsvc.OutputStream:
		s.execStream(w, r, svc, req)
	case "", execsvc.OutputStructured, execsvc.OutputText:
		res, err := svc.Run(r.Context(), execsvc.Request{Source: req.Source, File: req.File, Opts: req.Options, CallSettings: r.Header.Get(CallSettingsHeader)}, nil)
		if err != nil && res == nil {
			writeErr(w, http.StatusBadRequest, err)
			return
		}
		if req.Options.Output == execsvc.OutputText {
			writeText(w, http.StatusOK, res.Stdout)
			return
		}
		writeJSON(w, http.StatusOK, res)
	default:
		writeErr(w, http.StatusBadRequest,
			fmt.Errorf("output must be text, structured or stream, not %q", req.Options.Output))
	}
}

// execFileResolver is the script resolver for /v1/exec requests, built from
// this daemon's resolved settings. cwd, when the request names one, roots
// the search there; otherwise the daemon's own working directory does.
func (s *Server) execFileResolver(cwd string) scriptresolve.Resolver {
	set := s.execSettings()
	return scriptresolve.Resolver{
		Configured:   scriptresolve.SplitPathList(set.String("paths.scripts")),
		AllowOverlap: set.Bool("plumbing.allowTsJsOverlap"),
		Dir:          cwd,
	}
}

// refuseUnreadyScript runs the preflight on the script a request names, and
// returns the refusal when a server it reaches cannot run. A file is read the
// way the runner will read it, from where the daemon runs, so the check and
// the run see the same text. A file that cannot be read is left to the run,
// which reports the error itself.
func (s *Server) refuseUnreadyScript(req execReq) *SecretRequired {
	src := req.Source
	if src == "" && req.File != "" {
		// A bare name is resolved the way the run will resolve it (#2168),
		// so the preflight reads the same text the runner will. An
		// unresolvable name is left to the run, which reports the
		// resolution error itself.
		file := req.File
		if resolved, rerr := s.execFileResolver(req.Options.Cwd).Resolve(req.File); rerr == nil {
			file = resolved
		}
		b, err := os.ReadFile(file)
		if err != nil {
			return nil
		}
		src = string(b)
	}
	return s.reg.refuseScript(src)
}

// execStream writes frames as they happen.
//
// SSE by default because it is plain HTTP: it goes through every proxy HTTP
// goes through and needs nothing but a GET-shaped response to consume. NDJSON
// when the caller asks for it, because a program reading this with a JSON
// decoder should not have to strip "data: " off every line first.
func (s *Server) execStream(w http.ResponseWriter, r *http.Request, svc *execsvc.Service, req execReq) {
	ndjson := strings.Contains(r.Header.Get("Accept"), "application/x-ndjson")
	if ndjson {
		w.Header().Set("Content-Type", "application/x-ndjson")
	} else {
		w.Header().Set("Content-Type", "text/event-stream")
		w.Header().Set("Cache-Control", "no-cache")
	}
	w.WriteHeader(http.StatusOK)
	flusher, _ := w.(http.Flusher)

	enc := func(f execsvc.Frame) error {
		b, err := json.Marshal(f)
		if err != nil {
			return err
		}
		if ndjson {
			if _, err := w.Write(append(b, '\n')); err != nil {
				return err
			}
		} else {
			// The frame type is the SSE event name as well as a field, so a
			// browser's EventSource can filter on it without parsing.
			if _, err := fmt.Fprintf(w, "event: %s\ndata: %s\n\n", f.Type, b); err != nil {
				return err
			}
		}
		if flusher != nil {
			flusher.Flush()
		}
		// A client that has gone away is noticed here rather than at the end.
		// Returning the error stops the script, which is the contract: a
		// cancelled stream must not leave work running on the daemon.
		select {
		case <-r.Context().Done():
			return r.Context().Err()
		default:
		}
		return nil
	}
	_, _ = svc.Run(r.Context(), execsvc.Request{Source: req.Source, File: req.File, Opts: req.Options, CallSettings: r.Header.Get(CallSettingsHeader)}, enc)
}

// ---- artifacts ----

// handleArtifactPut is how artifact() in a script registers a file.
//
// The body is the bytes, or -- when the script is on this machine and said so
// with X-Mcpx-Path -- the daemon reads and copies the named file into the
// content-addressed store. The path hint avoids uploading the body over the
// client transport, but the source is still read and hashed so the stored blob
// is independent of the file outside the store (#1660).
func (s *Server) handleArtifactPut(w http.ResponseWriter, r *http.Request) {
	store, err := s.Artifacts()
	if err != nil {
		writeErr(w, http.StatusServiceUnavailable, err)
		return
	}
	q := r.URL.Query()
	put := artifacts.PutOptions{
		Name: q.Get("name"),
		// The generic type is not a type. Ignoring it here lets the store
		// guess from the extension instead, and "shot.png" says more than
		// "some bytes" does.
		Mime:    firstNonEmpty(q.Get("mime"), specificType(r.Header.Get("Content-Type"))),
		Run:     q.Get("run"),
		Session: firstNonEmpty(q.Get("session"), r.Header.Get("X-Mcpx-Session")),
	}
	if ttl := q.Get("ttl"); ttl != "" {
		d, perr := time.ParseDuration(ttl)
		if perr != nil {
			writeErr(w, http.StatusBadRequest, fmt.Errorf("ttl %q: %w", ttl, perr))
			return
		}
		// A per-request ttl may shorten retention but never extend
		// it past the operator's artifacts.ttl (#2327, rule pinned
		// by triage task 3482): an over-ceiling ttl is a caller
		// error and is rejected naming both values, not silently
		// clamped — a clamp would hide the mistake and keep bytes
		// for less time than the caller asked. A caller that needs
		// longer retention raises artifacts.ttl in the operator
		// configuration instead. ttl <= 0 keeps the store default,
		// exactly as before.
		if ceiling := store.TTL(); ceiling > 0 && d > ceiling {
			writeErr(w, http.StatusBadRequest, fmt.Errorf("ttl %s exceeds artifacts.ttl %s: a per-request ttl may shorten retention but never extend it; raise artifacts.ttl in the operator configuration for longer retention", d, ceiling))
			return
		}
		put.TTL = d
	}
	var meta artifacts.Meta
	if path := r.Header.Get("X-Mcpx-Path"); path != "" {
		meta, err = store.PutFile(path, put)
	} else {
		meta, err = store.Put(r.Body, put)
	}
	if err != nil {
		code := http.StatusBadRequest
		var tooLarge artifacts.ErrTooLarge
		var quota artifacts.ErrQuota
		if errors.As(err, &tooLarge) || errors.As(err, &quota) {
			// 413 rather than 400: the request was well formed and the
			// server declined it on size, which is exactly what the status
			// means and what a client can act on without parsing prose.
			code = http.StatusRequestEntityTooLarge
		}
		writeErr(w, code, err)
		return
	}
	writeJSON(w, http.StatusCreated, meta)
}

func (s *Server) handleArtifactList(w http.ResponseWriter, r *http.Request) {
	store, err := s.Artifacts()
	if err != nil {
		writeErr(w, http.StatusServiceUnavailable, err)
		return
	}
	q := r.URL.Query()
	limit := defaults.ArtifactListLimit
	// A present-but-unparseable limit is a 400, not the default (#3485 —
	// this handler was the seventh member of the class, found by the
	// registry guard in numeric_params_test.go).
	if _, present := q["limit"]; present {
		n, ok := parseOptionalIntQuery(w, q, "limit")
		if !ok {
			return
		}
		limit = n
	}
	list, err := store.List(artifacts.Filter{
		Run: q.Get("run"), Session: q.Get("session"), Limit: limit,
	})
	if err != nil {
		writeErr(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"artifacts": list})
}

// handleArtifactGet serves the bytes.
//
// http.ServeContent rather than a copy, because it brings Range, conditional
// requests and the 206 for free -- and Range is what makes fetching the tail
// of a large artifact cheap, which was one of the three things printing the
// file could not do.
func (s *Server) handleArtifactGet(w http.ResponseWriter, r *http.Request) {
	store, err := s.Artifacts()
	if err != nil {
		writeErr(w, http.StatusServiceUnavailable, err)
		return
	}
	f, meta, err := store.OpenBody(r.PathValue("id"))
	if err != nil {
		writeErr(w, http.StatusNotFound, err)
		return
	}
	defer func() { _ = f.Close() }()
	w.Header().Set("Content-Type", meta.Mime)
	// Attachment, and the name quoted: the name came from a script, and a
	// browser deciding to render somebody else's bytes inline is how a store
	// of arbitrary files becomes an XSS surface.
	w.Header().Set("Content-Disposition",
		fmt.Sprintf("attachment; filename=%q", artifacts.SanitizeName(meta.Name)))
	w.Header().Set("X-Mcpx-Sha256", meta.SHA256)
	http.ServeContent(w, r, meta.Name, meta.Created, f)
}

func (s *Server) handleArtifactDelete(w http.ResponseWriter, r *http.Request) {
	store, err := s.Artifacts()
	if err != nil {
		writeErr(w, http.StatusServiceUnavailable, err)
		return
	}
	if err := store.Delete(r.PathValue("id")); err != nil {
		writeErr(w, http.StatusNotFound, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"deleted": r.PathValue("id")})
}

// specificType drops the content type that means "no idea".
func specificType(v string) string {
	if strings.HasPrefix(v, "application/octet-stream") {
		return ""
	}
	return v
}

// artifactState is embedded in Server.
type artifactState struct {
	artifactsOnce sync.Once
	artifactStore *artifacts.Store
	artifactsErr  error
	execSetOnce   sync.Once
	execSet       *settings.Set
	// execSetPath is the configuration file execSettings built execSet
	// from. script.cwd=config resolves against its directory, so a
	// reload that moves s.cfg cannot redirect a policy already in force
	// (#2611 review).
	execSetPath string
}

// InlineArtifact renders one artifact as an MCP resource body.
//
// resources/read carries text, so binary comes back base64 with its type
// stated. Exported because the MCP server reaches artifacts through the
// backend's resource functions rather than knowing about this package.
func InlineArtifact(store *artifacts.Store, id string) (string, string, error) {
	b, meta, err := store.Bytes(id)
	if err != nil {
		return "", "", err
	}
	if strings.HasPrefix(meta.Mime, "text/") || meta.Mime == "application/json" {
		return string(b), meta.Mime, nil
	}
	return base64.StdEncoding.EncodeToString(b), meta.Mime, nil
}
