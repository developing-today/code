//go:build sqlite
// +build sqlite

package testserver

import (
	"testing"

	"github.com/charmbracelet/charm/server"
)

func configureTestDatabase(_ testing.TB, cfg *server.Config, _ string) {
	cfg.DbDriver = "sqlite"
	cfg.DbDataSource = server.GetDBDataSource(cfg)
}
