package ssh

import (
	"context"
	"fmt"
	"net/http"
	"time"

	"charm.land/ssh"
	wish "charm.land/wish/v2"
	"github.com/prometheus/client_golang/prometheus"
	"github.com/prometheus/client_golang/prometheus/promauto"
)

// This file replaces github.com/charmbracelet/promwish, which has no
// wish v2 release: promwish v0.8.0 builds on wish v1, and no promwish/v2
// module is published. The implementation mirrors promwish v0.8.0 exactly —
// same metric names, labels, and server behavior — on the v2 stack (#17343).

// sshMetricsCommand returns the first part of s.Command(), promwish's
// DefaultCommandFn.
func sshMetricsCommand(s ssh.Session) string {
	if len(s.Command()) > 0 {
		return s.Command()[0]
	}
	return ""
}

// sshMetricsMiddleware records session counts and durations into registry,
// mirroring promwish.MiddlewareRegistry.
func sshMetricsMiddleware(registry prometheus.Registerer, constLabels prometheus.Labels) wish.Middleware {
	sessionsCreated := promauto.With(registry).NewCounterVec(prometheus.CounterOpts{
		Name:        "wish_sessions_created_total",
		Help:        "The total number of sessions created",
		ConstLabels: constLabels,
	}, []string{"command"})

	sessionsFinished := promauto.With(registry).NewCounterVec(prometheus.CounterOpts{
		Name:        "wish_sessions_finished_total",
		Help:        "The total number of sessions created",
		ConstLabels: constLabels,
	}, []string{"command"})

	sessionsDuration := promauto.With(registry).NewCounterVec(prometheus.CounterOpts{
		Name:        "wish_sessions_duration_seconds",
		Help:        "The total sessions duration in seconds",
		ConstLabels: constLabels,
	}, []string{"command"})

	return func(sh ssh.Handler) ssh.Handler {
		return func(s ssh.Session) {
			n := time.Now()
			sessionsCreated.WithLabelValues(sshMetricsCommand(s)).Inc()
			defer func() {
				sessionsFinished.WithLabelValues(sshMetricsCommand(s)).Inc()
				sessionsDuration.WithLabelValues(sshMetricsCommand(s)).Add(time.Since(n).Seconds())
			}()
			sh(s)
		}
	}
}

// metricsServer is the metrics HTTP server, mirroring promwish.Server: a
// graceful Shutdown makes ListenAndServe return nil rather than
// http.ErrServerClosed (the caller treats any error as fatal).
type metricsServer struct {
	srv *http.Server
}

func newMetricsServer(address string, handler http.Handler) *metricsServer {
	return &metricsServer{srv: &http.Server{
		Addr:    address,
		Handler: handler,
	}}
}

func (s *metricsServer) ListenAndServe() error {
	if err := s.srv.ListenAndServe(); err != nil && err != http.ErrServerClosed {
		return fmt.Errorf("metrics: %w", err)
	}
	return nil
}

func (s *metricsServer) Shutdown(ctx context.Context) error {
	if err := s.srv.Shutdown(ctx); err != nil {
		return fmt.Errorf("metrics: %w", err)
	}
	return nil
}
