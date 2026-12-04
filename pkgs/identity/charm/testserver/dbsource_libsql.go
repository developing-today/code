//go:build libsql
// +build libsql

package testserver

import (
	"fmt"
	"net/http"
	"net/url"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/charmbracelet/charm/server"
)

const libSQLTestURL = "CHARM_LIBSQL_TEST_URL"

func configureTestDatabase(tb testing.TB, cfg *server.Config, namespace string) {
	tb.Helper()
	baseURL := os.Getenv(libSQLTestURL)
	if baseURL == "" {
		baseURL = "http://127.0.0.1:8080"
	}
	parsed, err := url.Parse(baseURL)
	if err != nil || (parsed.Scheme != "http" && parsed.Scheme != "https") || parsed.Host == "" || parsed.Path != "" || parsed.RawQuery != "" || parsed.Fragment != "" {
		tb.Fatalf("%s must be an http(s) origin, got %q", libSQLTestURL, baseURL)
	}
	if err := createLibSQLTestNamespace(baseURL, namespace); err != nil {
		tb.Fatalf("create libSQL test database %q: %v", namespace, err)
	}

	cfg.DbDriver = "libsql"
	cfg.DbDataSource = strings.TrimRight(baseURL, "/") + "/dev/" + url.PathEscape(namespace)
}

func createLibSQLTestNamespace(baseURL, namespace string) error {
	client := &http.Client{Timeout: 2 * time.Second}
	endpoint := strings.TrimRight(baseURL, "/") + "/v1/namespaces/" + url.PathEscape(namespace) + "/create"
	deadline := time.Now().Add(30 * time.Second)
	var lastErr error
	for time.Now().Before(deadline) {
		resp, err := client.Post(endpoint, "application/json", nil)
		if err == nil {
			resp.Body.Close()
			if resp.StatusCode >= http.StatusOK && resp.StatusCode < http.StatusMultipleChoices {
				return nil
			}
			if resp.StatusCode < http.StatusInternalServerError {
				return fmt.Errorf("namespace API returned %s", resp.Status)
			}
			lastErr = fmt.Errorf("namespace API returned %s", resp.Status)
		} else {
			lastErr = err
		}
		time.Sleep(250 * time.Millisecond)
	}
	return fmt.Errorf("sqld was not ready before timeout: %w", lastErr)
}
