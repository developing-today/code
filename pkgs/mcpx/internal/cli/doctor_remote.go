package cli

import (
	"context"
	"fmt"
	"sort"
	"strings"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/logstore"
	"github.com/developing-today/code/pkgs/mcpx/internal/registry"
	"github.com/developing-today/code/pkgs/mcpx/internal/settings"
)

// The slow-remote doctor check (#1936): mcpx already measures every call a
// remote server takes — the log's per-tool latency and error figures — and
// already knows, through the registry, whether that same server could be
// hosted locally. This check joins the two: a configured remote (url)
// server that is measurably slow at real volume gets a warning carrying
// its own numbers, and a concrete local alternative when one exists.
//
// The gates are stated rather than tuned in secret, because a doctor
// warning a person cannot reproduce is a warning they learn to ignore.
const (
	// slowRemoteFloorCalls is the volume floor: below it the latency
	// figures are a handful of calls and prove nothing.
	slowRemoteFloorCalls = 50
	// slowRemoteP95Ms is the latency bar: a slowest-tool p95 at or above
	// it, at volume, is a round trip worth removing.
	slowRemoteP95Ms = 500
	// slowRemoteErrRate is the error bar: at or above it, at volume, the
	// remote is failing often enough that the transport is a suspect.
	slowRemoteErrRate = 0.05
)

// remoteStat is one server's measured figures, aggregated over its tools.
type remoteStat struct {
	Calls   int
	Errors  int
	ErrRate float64
	// P95Ms is the highest per-tool p95 the server recorded — a real
	// measured percentile of a real tool, not an average of percentiles.
	P95Ms float64
}

// aggregateRemoteStats folds per-tool call stats into per-server figures.
func aggregateRemoteStats(rows []logstore.CallStat) map[string]remoteStat {
	out := map[string]remoteStat{}
	for _, r := range rows {
		st := out[r.Server]
		st.Calls += r.Calls
		st.Errors += r.Errors
		if r.P95 > st.P95Ms {
			st.P95Ms = r.P95
		}
		out[r.Server] = st
	}
	for name, st := range out {
		if st.Calls > 0 {
			st.ErrRate = float64(st.Errors) / float64(st.Calls)
			out[name] = st
		}
	}
	return out
}

// localOffer is a locally installable candidate the registry offers for a
// configured remote: the registry's exact name — the identity the install
// command must name — and the printable package that install would use.
type localOffer struct {
	RegistryName string
	Label        string
}

// slowRemoteChecks is the check itself, over inputs: the configured
// servers, the measured stats by server name, and the local package the
// registry offers per server name (an empty RegistryName when it offers
// none, or when the registry could not be asked — the figures are
// reported either way).
//
// Read-only by construction: it builds check rows and nothing else. A
// local (command) server is never flagged — it has no round trip to
// remove — and a remote below the volume floor is silent for the same
// reason a check that disappears differs from one that passed: there is
// simply no row, rather than an ok row claiming health unmeasured.
//
// A name two configured remotes share with different URLs is silent for
// the same reason: the log's per-tool stats are keyed by server name
// alone, so the merged figures cannot be attributed to either instance,
// and flagging one would spend the other's numbers on it.
func slowRemoteChecks(servers []*config.Resolved, stats map[string]remoteStat, localPkg map[string]localOffer) []check {
	ambiguous := map[string]bool{}
	seenURL := map[string]map[string]bool{}
	for _, s := range servers {
		if s == nil || s.Server == nil || s.URL == "" {
			continue // not a remote server
		}
		if seenURL[s.Name] == nil {
			seenURL[s.Name] = map[string]bool{}
		}
		seenURL[s.Name][s.URL] = true
		if len(seenURL[s.Name]) > 1 {
			ambiguous[s.Name] = true
		}
	}
	var out []check
	for _, s := range servers {
		if s == nil || s.Server == nil || s.URL == "" {
			continue // not a remote server
		}
		if ambiguous[s.Name] {
			continue // stats for this name belong to no one instance
		}
		st, ok := stats[s.Name]
		if !ok || st.Calls < slowRemoteFloorCalls {
			continue // below the volume floor: unmeasured, not healthy
		}
		if st.P95Ms < slowRemoteP95Ms && st.ErrRate < slowRemoteErrRate {
			continue // at volume and fine
		}
		detail := fmt.Sprintf("%s (%s): %d calls, %d errors (%.1f%%), slowest-tool p95 %.0fms",
			s.Name, s.URL, st.Calls, st.Errors, st.ErrRate*100, st.P95Ms)
		fix := "the numbers above are what the remote round trip costs; " +
			"if that latency or failure rate hurts, a local alternative is worth testing"
		if offer := localPkg[s.Name]; offer.RegistryName != "" {
			fix = fmt.Sprintf("host it locally instead: `mcpx registry add %s --local --write` installs %s; "+
				"the numbers above are what the round trip costs today", offer.RegistryName, offer.Label)
		}
		out = append(out, check{"remote latency", "warn", detail, fix})
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Detail < out[j].Detail })
	return out
}

// resolveDoctorServers resolves the configured servers the way every other
// doctor path does: the settings layer's pool knobs — including
// case-normalized enum values such as pool.scope "Session" — are folded
// into the file-level pool before ResolveAll, so a server the settings
// make eligible is not skipped for want of a pool value the file never
// carried (#23256 case 4). doctorSlowRemotes reloads the configuration
// on its own path, which is why the fold lives here rather than only in
// CmdDoctor.
func resolveDoctorServers(cfg *config.Config, set *settings.Set) ([]*config.Resolved, error) {
	config.ApplyPoolSettings(cfg, set)
	return cfg.ResolveAll()
}

// doctorSlowRemotes runs the check for CmdDoctor: resolve the configured
// servers, aggregate the log's call stats, and — only for a server the
// check will actually flag — ask the registry whether it offers a local
// package. A registry that cannot be reached costs the recommendation,
// never the report.
func (a *App) doctorSlowRemotes(ctx context.Context) []check {
	cfg, err := config.Load(a.ConfigPath)
	if err != nil || cfg == nil {
		return nil
	}
	servers, err := resolveDoctorServers(cfg, a.Settings())
	if err != nil {
		return nil
	}
	var remotes []*config.Resolved
	for _, s := range servers {
		if s.URL != "" {
			remotes = append(remotes, s)
		}
	}
	if len(remotes) == 0 {
		return nil
	}
	st, err := a.openStore("")
	if err != nil {
		return nil
	}
	defer func() { _ = st.Close() }()
	rows, err := st.Calls(logstore.Query{})
	if err != nil {
		return nil
	}
	stats := aggregateRemoteStats(rows)

	// Ask the registry only about servers the figures already flag:
	// a search per configured remote on every doctor run would make
	// doctor slow in exactly the way this check complains about.
	localPkg := map[string]localOffer{}
	for _, c := range slowRemoteChecks(remotes, stats, localPkg) {
		name := strings.SplitN(c.Detail, " ", 2)[0]
		if offer := a.registryLocalPackage(ctx, name); offer.RegistryName != "" {
			localPkg[name] = offer
		}
	}
	return slowRemoteChecks(remotes, stats, localPkg)
}

// registryNameMatches reports whether a registry server name is the local
// server: the exact name, or a namespaced one whose local namespace is
// the configured slug ("io.github.example/dropbox" is the dropbox a
// config file names). Comparing the registry name to the slug directly
// misses every namespaced entry, so a valid package was never
// recommended.
func registryNameMatches(registryName, localName string) bool {
	return strings.EqualFold(registryName, localName) ||
		strings.EqualFold(registry.Namespace(registryName), localName)
}

// localOfferFor finds the locally installable candidate for a configured
// server among the registry's servers, or an empty offer when there is
// none. Only a package mcpx can actually run locally counts: an entry
// that offers nothing installable falls back to a remote in ToInstall,
// and recommending that remote as the "local" alternative would send
// the user back to the round trip this check complains about.
func localOfferFor(name string, servers []registry.Server) localOffer {
	for _, srv := range servers {
		if !registryNameMatches(srv.Name, name) {
			continue
		}
		in, err := srv.ToInstall(true)
		if err != nil || in == nil || in.Command == "" {
			continue // this entry offers nothing local; a later namesake may
		}
		return localOffer{RegistryName: srv.Name, Label: in.How}
	}
	return localOffer{}
}

// registryLocalPackage returns the local package the registry offers for
// this configured server, or an empty offer when it offers none —
// including on any error, because the caller treats an empty offer as
// "report only".
func (a *App) registryLocalPackage(ctx context.Context, name string) localOffer {
	set := a.Settings()
	client := registry.New(set.String("registry.url"), registry.Options{
		Timeout:  set.Duration("registry.timeout"),
		PageSize: set.Int("registry.pageSize"),
		MaxPages: set.Int("registry.maxPages"),
	})
	res, err := client.Search(ctx, name, set.Int("registry.limit"))
	if err != nil {
		return localOffer{}
	}
	return localOfferFor(name, res.Servers)
}
