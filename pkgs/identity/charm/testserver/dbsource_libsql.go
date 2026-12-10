//go:build libsql
// +build libsql

package testserver

import (
	"fmt"
	"net/url"
	"os"

	"github.com/charmbracelet/charm/server"
)

const libSQLTestURL = "CHARM_LIBSQL_TEST_URL"

func configureTestDatabase(cfg *server.Config) error {
	baseURL := os.Getenv(libSQLTestURL)
	if baseURL == "" {
		baseURL = "http://127.0.0.1:8080"
	}
	parsed, err := url.Parse(baseURL)
	if err != nil || (parsed.Scheme != "http" && parsed.Scheme != "https") || parsed.Host == "" || parsed.RawQuery != "" || parsed.Fragment != "" {
		return fmt.Errorf("%s must be an http(s) URL, got %q", libSQLTestURL, baseURL)
	}
	cfg.DbDriver = "libsql"
	cfg.DbDataSource = baseURL
	return nil
}
