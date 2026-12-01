#!/usr/bin/env python3
"""Pure sandboxed Python AST formula evaluator for Sheets host execution.

Strictly refuses all ambient I/O, imports, attribute access, and code execution
primitives (`import`, `__import__`, `open`, `os`, `subprocess`, `socket`,
`eval`, `exec`, `__builtins__`, `sys`, dunder names) with `#ERR: sandbox_forbidden`.
"""

import ast
import json
import re
import sys

FORBIDDEN_SUBSTRINGS = (
    "__import__",
    "__builtins__",
    "__subclasses__",
    "__globals__",
    "import ",
    "import\t",
    "os.",
    "sys.",
    "open(",
    "subprocess",
    "socket",
    "eval(",
    "exec(",
    "compile(",
    "getattr(",
)

FORBIDDEN_NAMES = frozenset({
    "__import__",
    "__builtins__",
    "import",
    "open",
    "os",
    "sys",
    "subprocess",
    "socket",
    "eval",
    "exec",
    "compile",
    "getattr",
    "setattr",
    "delattr",
    "globals",
    "locals",
    "vars",
    "dir",
    "input",
    "breakpoint",
})

CELL_REF_RE = re.compile(r"^[A-Za-z][1-9][0-9]?$")
RANGE_RE = re.compile(r"\b([A-Za-z][1-9][0-9]?):([A-Za-z][1-9][0-9]?)\b")


def is_sandbox_forbidden(expr: str) -> bool:
    stripped = expr.strip()
    if stripped == "import" or stripped.startswith("import ") or stripped.startswith("from "):
        return True
    for tok in FORBIDDEN_SUBSTRINGS:
        if tok in expr:
            return True
    return False


def expand_range(start_ref: str, end_ref: str):
    c1, r1 = ord(start_ref[0].upper()), int(start_ref[1:])
    c2, r2 = ord(end_ref[0].upper()), int(end_ref[1:])
    lo_c, hi_c = min(c1, c2), max(c1, c2)
    lo_r, hi_r = min(r1, r2), max(r1, r2)
    refs = []
    for c in range(lo_c, hi_c + 1):
        for r in range(lo_r, hi_r + 1):
            refs.append(f"{chr(c)}{r}")
    return refs


def _flatten_nums(args):
    nums = []
    for a in args:
        if isinstance(a, list):
            nums.extend(_flatten_nums(a))
        elif isinstance(a, (int, float)) and not isinstance(a, bool):
            nums.append(a)
        elif isinstance(a, str) and (a == "#CYCLE!" or a.startswith("#ERR:")):
            raise ValueError(a)
    return nums


def _fn_sum(*args):
    return sum(_flatten_nums(args))


def _fn_avg(*args):
    nums = _flatten_nums(args)
    if not nums:
        raise ZeroDivisionError("division by zero")
    return sum(nums) / len(nums)


def _fn_min(*args):
    nums = _flatten_nums(args)
    return min(nums) if nums else 0


def _fn_max(*args):
    nums = _flatten_nums(args)
    return max(nums) if nums else 0


def _fn_count(*args):
    return len(_flatten_nums(args))


def _fn_round(x, ndigits=0):
    return round(x, int(ndigits))


def _fn_abs(x):
    return abs(x)


def _fn_len(x):
    if isinstance(x, list):
        return len(x)
    return len(str(x))


def _fn_upper(x):
    return str(x).upper()


def _fn_lower(x):
    return str(x).lower()


SAFE_FUNCS = {
    "SUM": _fn_sum,
    "AVG": _fn_avg,
    "MIN": _fn_min,
    "MAX": _fn_max,
    "COUNT": _fn_count,
    "ROUND": _fn_round,
    "ABS": _fn_abs,
    "LEN": _fn_len,
    "UPPER": _fn_upper,
    "LOWER": _fn_lower,
}


class SandboxViolation(Exception):
    pass


def _eval_node(node, env):
    if isinstance(node, ast.Expression):
        return _eval_node(node.body, env)
    if isinstance(node, ast.Constant):
        if isinstance(node.value, (int, float, str)):
            return node.value
        raise SandboxViolation("disallowed constant")
    if isinstance(node, ast.Name):
        name = node.id
        if name in FORBIDDEN_NAMES or name.startswith("__"):
            raise SandboxViolation(f"forbidden name: {name}")
        upper = name.upper()
        if CELL_REF_RE.match(name):
            val = env.get(upper, 0)
            if isinstance(val, str) and (val == "#CYCLE!" or val.startswith("#ERR:")):
                raise ValueError(val)
            return val
        raise NameError(f"unknown identifier: {name}")
    if isinstance(node, (ast.List, ast.Tuple)):
        return [_eval_node(elt, env) for elt in node.elts]
    if isinstance(node, ast.UnaryOp):
        operand = _eval_node(node.operand, env)
        if isinstance(node.op, ast.USub):
            return -operand
        if isinstance(node.op, ast.UAdd):
            return +operand
        raise SyntaxError("unsupported unary operator")
    if isinstance(node, ast.BinOp):
        left = _eval_node(node.left, env)
        right = _eval_node(node.right, env)
        if isinstance(node.op, ast.Add):
            return left + right
        if isinstance(node.op, ast.Sub):
            return left - right
        if isinstance(node.op, ast.Mult):
            return left * right
        if isinstance(node.op, ast.Div):
            if right == 0:
                raise ZeroDivisionError("division by zero")
            return left / right
        if isinstance(node.op, ast.Mod):
            if right == 0:
                raise ZeroDivisionError("modulo by zero")
            return left % right
        raise SyntaxError("unsupported binary operator")
    if isinstance(node, ast.Call):
        if not isinstance(node.func, ast.Name):
            raise SandboxViolation("non-identifier call forbidden")
        fname = node.func.id
        if fname in FORBIDDEN_NAMES or fname.startswith("__"):
            raise SandboxViolation(f"forbidden call: {fname}")
        fn = SAFE_FUNCS.get(fname.upper())
        if fn is None:
            raise NameError(f"unknown function: {fname}")
        if node.keywords:
            raise SyntaxError("keyword arguments not supported")
        args = [_eval_node(arg, env) for arg in node.args]
        return fn(*args)
    if isinstance(node, (ast.Import, ast.ImportFrom, ast.Attribute, ast.Lambda, ast.Subscript)):
        raise SandboxViolation(f"forbidden AST node: {type(node).__name__}")
    raise SandboxViolation(f"disallowed AST node: {type(node).__name__}")


def _normalize_ranges(expr: str) -> str:
    def repl(match):
        refs = expand_range(match.group(1), match.group(2))
        return "[" + ", ".join(refs) + "]"
    return RANGE_RE.sub(repl, expr)


def eval_formula(formula: str, cells=None):
    """Evaluate a spreadsheet formula or literal safely using a strict AST sandbox."""
    env = {k.upper(): v for k, v in (cells or {}).items()}
    raw = formula.strip()
    if not raw.startswith("="):
        try:
            n = float(raw)
            return int(n) if n.is_integer() else n
        except ValueError:
            if len(raw) >= 2 and raw[0] == '"' and raw[-1] == '"':
                return raw[1:-1]
            return raw

    body = raw[1:].strip()
    if is_sandbox_forbidden(body):
        return "#ERR: sandbox_forbidden"

    normalized = _normalize_ranges(body)
    try:
        tree = ast.parse(normalized, mode="eval")
    except SyntaxError:
        return "#ERR: SyntaxError"

    try:
        res = _eval_node(tree, env)
    except SandboxViolation:
        return "#ERR: sandbox_forbidden"
    except ZeroDivisionError:
        return "#ERR: ZeroDivisionError"
    except SyntaxError:
        return "#ERR: SyntaxError"
    except ValueError as exc:
        msg = str(exc)
        if msg == "#CYCLE!" or msg.startswith("#ERR:"):
            return msg
        return f"#ERR: {msg}"
    except Exception as exc:
        return f"#ERR: {type(exc).__name__}"

    if isinstance(res, float) and res.is_integer():
        return int(res)
    return res


def _self_test() -> int:
    env = {"A1": 10, "A2": 20, "A3": 30, "B1": 60, "E1": 7}
    assert eval_formula("=sum(A1:A3)", env) == 60
    assert eval_formula("=round(B1 * 1.5, 2)", env) == 90
    assert eval_formula("=AVG(A1:A3)", env) == 20
    assert eval_formula("=MIN(A1:A3)", env) == 10
    assert eval_formula("=MAX(A1:A3)", env) == 30
    assert eval_formula("=COUNT(A1:A3)", env) == 3
    assert eval_formula("=ABS(-5)", env) == 5
    assert eval_formula('=LEN("hello")', env) == 5
    assert eval_formula('=UPPER("hi")', env) == "HI"
    assert eval_formula('=LOWER("HI")', env) == "hi"
    assert eval_formula("=E1 * 6", env) == 42
    assert eval_formula("=1/0", env) == "#ERR: ZeroDivisionError"
    assert eval_formula("=bad((", env) == "#ERR: SyntaxError"
    assert eval_formula('=__import__("os").system("id")', env) == "#ERR: sandbox_forbidden"
    assert eval_formula('=open("/etc/passwd").read()', env) == "#ERR: sandbox_forbidden"
    assert eval_formula('=subprocess.run(["id"])', env) == "#ERR: sandbox_forbidden"
    assert eval_formula("=socket.socket()", env) == "#ERR: sandbox_forbidden"
    assert eval_formula("=import os", env) == "#ERR: sandbox_forbidden"
    assert eval_formula("=eval('1+1')", env) == "#ERR: sandbox_forbidden"
    assert eval_formula("=exec('x=1')", env) == "#ERR: sandbox_forbidden"
    assert eval_formula("=sys.exit(0)", env) == "#ERR: sandbox_forbidden"
    assert eval_formula("=__builtins__", env) == "#ERR: sandbox_forbidden"
    print("eval_py.py self-test passed (22 assertions)")
    return 0


if __name__ == "__main__":
    if len(sys.argv) >= 2 and sys.argv[1] == "--self-test":
        sys.exit(_self_test())
    payload = json.loads(sys.stdin.read() or "{}")
    formula = payload.get("formula", "")
    cells = payload.get("cells", {})
    print(json.dumps({"value": eval_formula(formula, cells)}))
