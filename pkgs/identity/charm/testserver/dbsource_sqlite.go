//go:build !libsql
// +build !libsql

package testserver

import "github.com/charmbracelet/charm/server"

func configureTestDatabase(cfg *server.Config) error {
	cfg.DbDriver = "sqlite"
	cfg.DbDataSource = server.GetDBDataSource(cfg)
	return nil
}
