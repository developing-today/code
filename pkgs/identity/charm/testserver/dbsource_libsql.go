//go:build libsql
// +build libsql

package testserver

import "github.com/charmbracelet/charm/server"

func configureTestDatabase(cfg *server.Config) {
	cfg.DbDriver = "libsql"
	cfg.DbDataSource = "file://" + server.GetDBDataSource(cfg)
}
