//go:build sqlite
// +build sqlite

package testserver

import "github.com/charmbracelet/charm/server"

func configureTestDatabase(cfg *server.Config) {
	cfg.DbDriver = "sqlite"
	cfg.DbDataSource = server.GetDBDataSource(cfg)
}
