"""PostgreSQL ``createuser`` CLI contract model (#27479).

Grounded in doc/20261217215202_research_supplement-postgresql-createuser-
role-attributes-membership/README.md: createuser mirrors CREATE USER
(LOGIN by default) while every elevated privilege defaults off
(NOSUPERUSER, NOCREATEDB, NOCREATEROLE, NOREPLICATION, NOBYPASSRLS,
INHERIT). ``-g``/``--member-of`` and ``-a``/``--with-admin`` are
repeatable and accumulate; ``--connection-limit`` is bounded
(-1 = unlimited, otherwise a non-negative int32). Parsing an argv into
an explicit spec (and rendering the SQL) makes those contracts
testable without a live cluster.
"""

INT32_MAX = 2_147_483_647

_BOOL_FLAGS = {
    "-s": ("superuser", True),
    "--superuser": ("superuser", True),
    "-S": ("superuser", False),
    "--no-superuser": ("superuser", False),
    "-d": ("createdb", True),
    "--createdb": ("createdb", True),
    "-D": ("createdb", False),
    "--no-createdb": ("createdb", False),
    "-r": ("createrole", True),
    "--createrole": ("createrole", True),
    "-R": ("createrole", False),
    "--no-createrole": ("createrole", False),
    "--replication": ("replication", True),
    "--no-replication": ("replication", False),
    "--bypassrls": ("bypassrls", True),
    "--no-bypassrls": ("bypassrls", False),
    "-l": ("login", True),
    "--login": ("login", True),
    "-L": ("login", False),
    "--no-login": ("login", False),
    "-i": ("inherit", True),
    "--inherit": ("inherit", True),
    "-I": ("inherit", False),
    "--no-inherit": ("inherit", False),
}

DEFAULTS = {
    "login": True,
    "superuser": False,
    "createdb": False,
    "createrole": False,
    "replication": False,
    "bypassrls": False,
    "inherit": True,
    "connection_limit": -1,
    "interactive": False,
    "echo": False,
    "no_password": False,
}


def _quote_ident(name):
    return '"' + name.replace('"', '""') + '"'


def parse_createuser(argv, *, automation=False):
    """Parse createuser argv (without program name) into a spec dict.

    Raises ValueError on unknown flags, missing values, out-of-range
    connection limits, a missing username, or --interactive under
    automation=True (provisioning must never block on a prompt).
    Boolean privilege flags are last-one-wins, matching getopt order.
    """
    spec = dict(DEFAULTS, member_of=[], with_admin=[], username=None)
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in _BOOL_FLAGS:
            key, value = _BOOL_FLAGS[arg]
            spec[key] = value
        elif arg in (
            "-g",
            "--member-of",
            "-a",
            "--with-admin",
            "-c",
            "--connection-limit",
        ):
            i += 1
            if i >= len(argv):
                raise ValueError(f"{arg} requires a value")
            _apply_value(spec, arg, argv[i])
        elif arg.startswith("--member-of="):
            _apply_value(spec, "-g", arg.split("=", 1)[1])
        elif arg.startswith("--with-admin="):
            _apply_value(spec, "-a", arg.split("=", 1)[1])
        elif arg.startswith("--connection-limit="):
            _apply_value(spec, "-c", arg.split("=", 1)[1])
        elif arg == "--interactive":
            spec["interactive"] = True
        elif arg in ("-e", "--echo"):
            spec["echo"] = True
        elif arg in ("-w", "--no-password"):
            spec["no_password"] = True
        elif arg.startswith("-") and arg != "-":
            raise ValueError(f"unknown createuser option: {arg}")
        else:
            if spec["username"] is not None:
                raise ValueError("createuser takes exactly one username")
            spec["username"] = arg
        i += 1
    if automation and spec["interactive"]:
        raise ValueError("--interactive is not allowed in automation")
    if spec["username"] is None and not spec["interactive"]:
        raise ValueError("createuser requires a username")
    return spec


def _apply_value(spec, flag, value):
    if flag in ("-g", "--member-of"):
        if not value:
            raise ValueError("--member-of requires a role name")
        if value not in spec["member_of"]:
            spec["member_of"].append(value)
    elif flag in ("-a", "--with-admin"):
        if not value:
            raise ValueError("--with-admin requires a role name")
        if value not in spec["with_admin"]:
            spec["with_admin"].append(value)
    else:
        try:
            limit = int(value, 10)
        except ValueError:
            raise ValueError(f"--connection-limit must be an integer: {value!r}")
        if limit < -1 or limit > INT32_MAX:
            raise ValueError(
                f"--connection-limit out of range (-1..{INT32_MAX}): {limit}"
            )
        spec["connection_limit"] = limit


def render_sql(spec):
    """Render the CREATE ROLE (+ admin grants) createuser would send."""
    if not spec["username"]:
        raise ValueError("cannot render SQL without a username")
    attrs = [
        "LOGIN" if spec["login"] else "NOLOGIN",
        "SUPERUSER" if spec["superuser"] else "NOSUPERUSER",
        "CREATEDB" if spec["createdb"] else "NOCREATEDB",
        "CREATEROLE" if spec["createrole"] else "NOCREATEROLE",
        "REPLICATION" if spec["replication"] else "NOREPLICATION",
        "BYPASSRLS" if spec["bypassrls"] else "NOBYPASSRLS",
        "INHERIT" if spec["inherit"] else "NOINHERIT",
        f"CONNECTION LIMIT {spec['connection_limit']}",
    ]
    stmt = f"CREATE ROLE {_quote_ident(spec['username'])} " + " ".join(attrs)
    if spec["member_of"]:
        stmt += " IN ROLE " + ", ".join(_quote_ident(r) for r in spec["member_of"])
    statements = [stmt + ";"]
    for admin in spec["with_admin"]:
        statements.append(
            f"GRANT {_quote_ident(spec['username'])} TO "
            f"{_quote_ident(admin)} WITH ADMIN OPTION;"
        )
    return statements
