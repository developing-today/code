# PostgreSQL `pg_config` Utility

Refs #21513, #18437, #20785

## Primary Source

- [PostgreSQL Documentation: `pg_config`](https://www.postgresql.org/docs/current/app-pgconfig.html)

## Purpose

`pg_config` prints compile-time and installation-path configuration parameters for the currently installed PostgreSQL version. Build systems, C clients, and server extension toolchains use it to locate headers, shared libraries, PGXS makefiles, and original build flags without hardcoding distribution-specific paths.

## Invocation Behavior

- With **no options**: prints all available parameters with `KEY = VALUE` labels.
- With **one or more options**: prints only the requested values in the exact order specified, one value per line, with no labels (suitable for shell command substitution).

## Directory & Extension Path Options

- `--bindir`: user executables directory (typically where `psql` and `pg_config` reside).
- `--includedir`: C header files for client interfaces (`libpq`).
- `--pkgincludedir`: other PostgreSQL C header files.
- `--includedir-server`: C header files for server-side extension programming.
- `--libdir`: object code libraries directory.
- `--pkglibdir`: dynamically loadable modules directory searched by the server (and architecture-dependent data files).
- `--pgxs`: location of PGXS extension makefiles.
- `--sharedir`: architecture-independent support files.
- `--sysconfdir`: system-wide configuration files.
- `--localedir`: locale support files (empty string if built without locale support).
- `--docdir`, `--htmldir`, `--mandir`: documentation, HTML docs, and manpage directories.

## Compiler, Linker & Build Metadata Options

- `--version`: installed PostgreSQL version string.
- `--configure`: options passed to the `configure` script when PostgreSQL was built. Output contains shell quotation marks for arguments with spaces, so reproducing the invocation requires `eval`. Binary packages may also carry vendor-specific patches beyond these flags.
- `--cc`: `CC` C compiler value used to build PostgreSQL.
- `--cppflags`: preprocessor flags (`CPPFLAGS`, typically `-I` switches).
- `--cflags` / `--cflags_sl`: C compiler switches (`CFLAGS`) and extra switches for shared libraries (`CFLAGS_SL`).
- `--ldflags`, `--ldflags_ex`, `--ldflags_sl`: linker switches globally (`LDFLAGS`), for executables only (`LDFLAGS_EX`), and for shared libraries only (`LDFLAGS_SL`).
- `--libs`: external library `-l` switches (`LIBS`) linked into PostgreSQL.
