"""PostgreSQL ``dropdb`` CLI contract model (#27448).

Grounded in doc/20261217203301_research_supplement-postgresql-dropdb-
force-if-exists-maintenance-db/README.md: --maintenance-db defaults to
``postgres`` and falls back to ``template1`` when postgres is missing
or is itself the target; --if-exists makes teardown idempotent;
--force (DROP DATABASE ... WITH (FORCE)) is explicit opt-in for
terminating active sessions; -w/--no-password must never combine with
an interactive confirmation in automation; a connection-string
--maintenance-db overrides conflicting CLI connection flags.
"""

TEMPLATE_DATABASES = {"template0", "template1"}


def _quote_ident(name):
    return '"' + name.replace('"', '""') + '"'


def parse_dropdb(argv, *, automation=False):
    """Parse dropdb argv (without program name) into a spec dict."""
    spec = {
        "dbname": None,
        "force": False,
        "if_exists": False,
        "interactive": False,
        "echo": False,
        "no_password": False,
        "maintenance_db": None,
        "host": None,
        "port": None,
        "username": None,
    }
    value_flags = {
        "--maintenance-db": "maintenance_db",
        "-h": "host",
        "--host": "host",
        "-p": "port",
        "--port": "port",
        "-U": "username",
        "--username": "username",
    }
    i = 0
    while i < len(argv):
        arg = argv[i]
        key = arg.split("=", 1)[0]
        if key in value_flags:
            if "=" in arg:
                value = arg.split("=", 1)[1]
            else:
                i += 1
                if i >= len(argv):
                    raise ValueError(f"{arg} requires a value")
                value = argv[i]
            if not value:
                raise ValueError(f"{key} requires a non-empty value")
            spec[value_flags[key]] = value
        elif arg in ("-f", "--force"):
            spec["force"] = True
        elif arg == "--if-exists":
            spec["if_exists"] = True
        elif arg in ("-i", "--interactive"):
            spec["interactive"] = True
        elif arg in ("-e", "--echo"):
            spec["echo"] = True
        elif arg in ("-w", "--no-password"):
            spec["no_password"] = True
        elif arg in ("-W", "--password"):
            spec["no_password"] = False
        elif arg.startswith("-") and arg != "-":
            raise ValueError(f"unknown dropdb option: {arg}")
        else:
            if spec["dbname"] is not None:
                raise ValueError("dropdb takes exactly one dbname")
            spec["dbname"] = arg
        i += 1
    if spec["dbname"] is None:
        raise ValueError("dropdb requires a dbname")
    if spec["dbname"] in TEMPLATE_DATABASES:
        raise ValueError(f"cannot drop template database {spec['dbname']!r}")
    if automation and spec["interactive"]:
        raise ValueError("--interactive is not allowed in automation")
    if spec["interactive"] and spec["no_password"]:
        raise ValueError(
            "--interactive confirmation contradicts --no-password "
            "non-interactive operation"
        )
    if spec["port"] is not None:
        try:
            port = int(spec["port"], 10)
        except ValueError:
            raise ValueError(f"port must be an integer: {spec['port']!r}")
        if not 1 <= port <= 65535:
            raise ValueError(f"port out of range: {port}")
        spec["port"] = port
    return spec


def resolve_maintenance_db(spec, *, postgres_exists=True):
    """Resolve which database dropdb connects to in order to drop.

    Returns (dbname, connection_overrides). An explicit
    --maintenance-db wins; a libpq connection string there overrides
    conflicting host/port/username CLI flags. Otherwise: postgres,
    falling back to template1 when postgres is missing or is the
    target itself. Connecting to the target to drop it is rejected.
    """
    explicit = spec["maintenance_db"]
    if explicit:
        if "=" in explicit:
            overrides = {}
            for pair in explicit.split():
                if "=" in pair:
                    k, v = pair.split("=", 1)
                    overrides[k] = v
            dbname = overrides.get("dbname", "postgres")
            return _check_not_target(spec, dbname), overrides
        return _check_not_target(spec, explicit), {}
    if spec["dbname"] == "postgres" or not postgres_exists:
        return "template1", {}
    return "postgres", {}


def _check_not_target(spec, maintenance):
    if maintenance == spec["dbname"]:
        raise ValueError(
            "maintenance database must differ from the database "
            f"being dropped ({maintenance!r})"
        )
    return maintenance


def render_sql(spec):
    """Render the DROP DATABASE statement dropdb would send."""
    stmt = "DROP DATABASE "
    if spec["if_exists"]:
        stmt += "IF EXISTS "
    stmt += _quote_ident(spec["dbname"])
    if spec["force"]:
        stmt += " WITH (FORCE)"
    return stmt + ";"
