package daemon

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"

	"github.com/developing-today/code/pkgs/mcpx/internal/pool"
)

// routesSessions registers the session inventory (#1931 slice 1).
//
// The inventory is a read of what the pools already know: every live
// instance, as pool.InstanceStatus — the same snapshot `mcpx status`
// embeds per server, flattened into one list for a caller that wants the
// sessions without the rest of the status document. Nothing here ends or
// detaches; ending one is POST /v1/session/kill (slice 2) and detaching
// one is POST /v1/session/release. Resume only rejoins still-warm instances.
func (s *Server) routesSessions(mux *http.ServeMux) {
	s.route(mux, "GET /v1/sessions", s.handleSessions)
	s.route(mux, "POST /v1/session/resume", s.handleResume)
}

func (s *Server) handleResume(w http.ResponseWriter, r *http.Request) {
	var req struct {
		Session string `json:"session"`
	}
	dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, s.bodyBytes("http.controlBodyLimit", defaults.HTTPControlBodyLimit)))
	err := dec.Decode(&req)
	if err != nil && err != io.EOF {
		writeErr(w, http.StatusBadRequest, errors.New("invalid resume request"))
		return
	}
	// An empty body permits the identity header, but a body must contain
	// exactly one JSON value; malformed suffixes must not renew any instance.
	if err == nil {
		var extra any
		if dec.Decode(&extra) != io.EOF {
			writeErr(w, http.StatusBadRequest, errors.New("invalid resume request"))
			return
		}
	}
	if req.Session == "" {
		req.Session = r.Header.Get("X-Mcpx-Session")
	}
	if req.Session == "" {
		writeErr(w, http.StatusBadRequest, errors.New("session is required"))
		return
	}
	// A per-user key renews only the instances it created; another key's
	// session reads as having no warm instances, so resume neither renews
	// nor confirms it (#21056).
	n := s.reg.ResumeSessionFor(req.Session, keyOwner(r.Context()))
	if n == 0 {
		writeErr(w, http.StatusNotFound, fmt.Errorf("no warm instances for session %q", req.Session))
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"session": req.Session, "key": "session:" + req.Session, "resumed": n,
	})
}

func (s *Server) handleSessions(w http.ResponseWriter, r *http.Request) {
	writeJSON(w, http.StatusOK, map[string]any{
		"sessions": ownedInventory(sessionInventory(s.reg.Status()), keyOwner(r.Context())),
	})
}

// ownedInventory keeps the instances a per-user key created, so the
// inventory never discloses another key's session handles (#21056). The
// daemon owner (empty owner) sees every instance, as `mcpx status` does.
// An instance a shared scope serves is listed only to the key that
// created it.
func ownedInventory(all []pool.InstanceStatus, owner string) []pool.InstanceStatus {
	if owner == "" {
		return all
	}
	out := []pool.InstanceStatus{}
	for _, in := range all {
		if in.Owner == owner {
			out = append(out, in)
		}
	}
	return out
}

// sessionInventory flattens every pool's instances into one list. The
// result is never nil: an empty inventory is an empty list, not null and
// not an error — a caller listing sessions on a fresh daemon has a valid
// answer, it is just short.
func sessionInventory(statuses []pool.Status) []pool.InstanceStatus {
	out := []pool.InstanceStatus{}
	for _, st := range statuses {
		out = append(out, st.Instances...)
	}
	return out
}
