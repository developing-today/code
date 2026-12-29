"""Static audit rules for Rust ``asm!`` blocks (#27485).

Grounded in doc/20261217220203_research_supplement-rust-reference-inline-
assembly-operands-options/README.md (Rust Reference, inline assembly):
violating any declared ``options(...)`` invariant is undefined behaviour,
so the mechanically checkable contracts are audited here:

- ``pure`` requires ``nomem`` or ``readonly``;
- ``noreturn`` forbids output operands (the expression has type ``!``);
- ``raw`` forbids operands entirely (template is not interpolated);
- ``clobber_abi(...)`` requires every output to name an explicit register;
- ``preserves_flags`` must not wrap flag-modifying instructions;
- ``nostack`` must not wrap stack-mutating instructions.

This is a lexical audit, not a parser: it finds ``asm!(...)`` /
``global_asm!(...)`` invocations by balanced-parenthesis scanning (string
literals and comments are honoured) and inspects the operand/option
surface. It deliberately errs toward flagging only shapes it can see.
"""

import re

# Register classes are not explicit registers; anything quoted that is not
# one of these names an explicit register (e.g. "rax", "xmm0", "r8").
REGISTER_CLASSES = {
    "reg",
    "reg_byte",
    "reg_abcd",
    "xmm_reg",
    "ymm_reg",
    "zmm_reg",
    "kreg",
    "tmm_reg",
    "x87_reg",
    "mmx_reg",
    "freg",
    "vreg",
    "sreg",
    "dreg",
    "qreg",
    "wreg",
    "breg",
    "hreg",
}

OUTPUT_DIRECTIONS = ("out", "lateout", "inout", "inlateout")
ALL_DIRECTIONS = ("in",) + OUTPUT_DIRECTIONS + ("const", "sym")

# Mnemonics that modify architecture status flags (x86 EFLAGS / AArch64
# NZCV) or, for syscall/sysenter, clobber flags as part of the ABI.
FLAG_INSTRUCTIONS = {
    "add",
    "adc",
    "sub",
    "sbb",
    "cmp",
    "test",
    "and",
    "or",
    "xor",
    "inc",
    "dec",
    "neg",
    "shl",
    "shr",
    "sar",
    "rol",
    "ror",
    "mul",
    "imul",
    "div",
    "idiv",
    "bt",
    "bts",
    "btr",
    "bsf",
    "bsr",
    "popcnt",
    "syscall",
    "sysenter",
    "adds",
    "subs",
    "ands",
    "cmn",
    "tst",
}
# Instructions that push/pop or otherwise write the stack / red zone.
STACK_INSTRUCTIONS = {
    "push",
    "pop",
    "call",
    "ret",
    "enter",
    "leave",
    "pushf",
    "popf",
    "pushfq",
    "popfq",
    "bl",
    "blr",
}


def _balanced(text, start):
    """Return (inner, end_index) for the paren group opening at start."""
    depth = 0
    i = start
    while i < len(text):
        ch = text[i]
        if ch == '"':
            i += 1
            while i < len(text) and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
        elif text.startswith("//", i):
            nl = text.find("\n", i)
            i = len(text) if nl < 0 else nl
            continue
        elif ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                return text[start + 1 : i], i
        i += 1
    raise ValueError("unbalanced parentheses in asm! invocation")


def _split_top_level(body):
    """Split on commas that are not nested in (), [], {} or strings."""
    parts, depth, cur, i = [], 0, [], 0
    while i < len(body):
        ch = body[i]
        if ch == '"':
            j = i + 1
            while j < len(body) and body[j] != '"':
                j += 2 if body[j] == "\\" else 1
            cur.append(body[i : j + 1])
            i = j + 1
            continue
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
        if ch == "," and depth == 0:
            parts.append("".join(cur).strip())
            cur = []
        else:
            cur.append(ch)
        i += 1
    tail = "".join(cur).strip()
    if tail:
        parts.append(tail)
    return [p for p in parts if p]


def _template_mnemonics(parts):
    """First mnemonic of each instruction in the template string(s)."""
    mnemonics = []
    for part in parts:
        for literal in re.findall(r'"((?:[^"\\]|\\.)*)"', part):
            for insn in re.split(r"[;\n]", literal):
                insn = insn.strip().strip("{}").strip()
                # Skip labels and operand placeholders.
                m = re.match(r"(?:[A-Za-z_.$][\w.$]*:\s*)?([a-z][a-z0-9.]*)", insn)
                if m and not insn.startswith("{"):
                    mnemonics.append(m.group(1).split(".")[0])
    return mnemonics


def audit_asm(body):
    """Audit one asm! body (text between the outer parentheses).

    Returns a list of violation strings; empty means no rule fired.
    """
    parts = _split_top_level(body)
    options = set()
    operands = []  # (direction, register_spec_or_None)
    has_clobber_abi = False
    template_parts = []
    for part in parts:
        m = re.match(r"options\s*\((.*)\)\s*$", part, re.S)
        if m:
            options.update(o.strip() for o in m.group(1).split(",") if o.strip())
            continue
        if re.match(r"clobber_abi\s*\(", part):
            has_clobber_abi = True
            continue
        # Operand: [name =] direction(spec) expr  |  direction(spec) => _
        m = re.match(
            r"(?:[A-Za-z_]\w*\s*=\s*)?(inlateout|lateout|inout|out|in|"
            r"const|sym)\s*\(\s*\"([^\"]*)\"\s*\)",
            part,
        )
        if m:
            operands.append((m.group(1), m.group(2)))
            continue
        m = re.match(
            r"(?:[A-Za-z_]\w*\s*=\s*)?(inlateout|lateout|inout|out|in|"
            r"const|sym)\b",
            part,
        )
        if m:
            operands.append((m.group(1), None))
            continue
        if part.startswith('"'):
            template_parts.append(part)

    violations = []
    if "pure" in options and not ({"nomem", "readonly"} & options):
        violations.append(
            "pure requires nomem or readonly (outputs must not depend "
            "on undeclared memory)"
        )
    if "pure" in options and "noreturn" in options:
        violations.append("pure and noreturn are contradictory")
    outputs = [o for o in operands if o[0] in OUTPUT_DIRECTIONS]
    if "noreturn" in options and outputs:
        violations.append(
            "noreturn asm! cannot have output operands: "
            + ", ".join(d for d, _ in outputs)
        )
    if "raw" in options and operands:
        violations.append(
            "raw asm! forbids operands (template is not interpolated): "
            + ", ".join(d for d, _ in operands)
        )
    if has_clobber_abi:
        for direction, spec in outputs:
            if spec is None or spec in REGISTER_CLASSES:
                violations.append(
                    "clobber_abi requires explicit output registers; "
                    f"{direction} uses {spec or 'no register spec'}"
                )
    mnemonics = _template_mnemonics(template_parts)
    if "preserves_flags" in options:
        bad = sorted({m for m in mnemonics if m in FLAG_INSTRUCTIONS})
        if bad:
            violations.append(
                "preserves_flags with flag-modifying instruction(s): " + ", ".join(bad)
            )
    if "nostack" in options:
        bad = sorted({m for m in mnemonics if m in STACK_INSTRUCTIONS})
        if bad:
            violations.append(
                "nostack with stack-mutating instruction(s): " + ", ".join(bad)
            )
        for part in template_parts:
            if re.search(r"\bsub\s+(rsp|sp)\b", part):
                violations.append("nostack with explicit stack-pointer adjustment")
                break
    return violations


def audit_source(source):
    """Audit every asm!/global_asm! invocation in Rust source text.

    Returns [(line_number, violation), ...] with 1-based lines.
    """
    findings = []
    for m in re.finditer(r"\b(?:global_asm|asm)!\s*\(", source):
        body, _ = _balanced(source, m.end() - 1)
        line = source.count("\n", 0, m.start()) + 1
        findings.extend((line, v) for v in audit_asm(body))
    return findings
