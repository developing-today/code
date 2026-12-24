"""Rust name-resolution namespace spec model (issue #27465).

Rust resolves names in separate namespaces, so one spelling can be
bound simultaneously in several of them:
- type namespace: types, traits, modules, type aliases
- value namespace: functions, constants, statics, variables
- macro namespaces: bang macros `m!()` and attribute/derive macros
  live in distinct sub-namespaces and do not shadow each other
- lifetime namespace: `'a`
- label namespace: `'outer: loop`

A `use` import can bring one name into several namespaces at once
(e.g. a struct and its constructor, or a trait and a derive macro).
This model encodes those rules as executable checks: duplicate
binding in one namespace is an error, the same spelling across
namespaces is not, and lookup is always per-namespace.
"""

NAMESPACES = ("type", "value", "macro_bang", "macro_attr",
              "lifetime", "label")


def normalize(name, namespace):
    """Canonical spelling: lifetimes/labels carry a leading quote."""
    if namespace in ("lifetime", "label"):
        return name if name.startswith("'") else "'" + name
    return name.lstrip("'")


class NamespaceError(Exception):
    pass


class Scope:
    """One lexical scope with per-namespace bindings."""

    def __init__(self, parent=None):
        self.parent = parent
        self.bindings = dict((ns, {}) for ns in NAMESPACES)

    def declare(self, name, namespace, origin="local"):
        if namespace not in NAMESPACES:
            raise NamespaceError("unknown namespace %r" % (namespace,))
        key = normalize(name, namespace)
        if key in self.bindings[namespace]:
            raise NamespaceError(
                "duplicate %s binding for %r (#27465)"
                % (namespace, key))
        self.bindings[namespace][key] = origin
        return key

    def use_import(self, name, namespaces, origin="import"):
        """Import one spelling into several namespaces at once."""
        declared = []
        for namespace in namespaces:
            declared.append(self.declare(name, namespace, origin))
        return declared

    def lookup(self, name, namespace):
        if namespace not in NAMESPACES:
            raise NamespaceError("unknown namespace %r" % (namespace,))
        key = normalize(name, namespace)
        scope = self
        while scope is not None:
            if key in scope.bindings[namespace]:
                return scope.bindings[namespace][key]
            scope = scope.parent
        return None

    def bound_namespaces(self, name):
        """Namespaces (this scope only) where the spelling is bound."""
        return [ns for ns in NAMESPACES
                if normalize(name, ns) in self.bindings[ns]]


def check_program(declarations):
    """Validate (name, namespace) declarations; return error list."""
    scope = Scope()
    errors = []
    for name, namespace in declarations:
        try:
            scope.declare(name, namespace)
        except NamespaceError as exc:
            errors.append(str(exc))
    return errors
