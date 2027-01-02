"""Launchpad doc viewer model: permalinks, GitHub hops, diffs, rendering.

URL scheme (Launchpad):
  /doc/<repo>/main/<path>            dynamic latest main
  /doc/<repo>/main/<sha>/<path>      permalink (main resolved to sha)
  /doc/<repo>/<ref>/<path>           any ref; ?view=render|code|diff-main
Relative links resolve inside Launchpad at same ref. External sources
render with source link. Atlas public filter: public data served even
when not in ID graph (repo docs etc).
"""

from __future__ import annotations
import posixpath, re
from dataclasses import dataclass

LANG = {
    ".py": "python",
    ".rs": "rust",
    ".ts": "typescript",
    ".js": "javascript",
    ".md": "markdown",
    ".toml": "toml",
    ".nix": "nix",
    ".go": "go",
    ".roc": "roc",
    ".json": "json",
    ".sh": "bash",
    ".html": "html",
}


def language(path):
    for ext, l in LANG.items():
        if path.endswith(ext):
            return l
    return "text"


@dataclass
class DocRef:
    repo: str
    ref: str
    path: str
    sha: str | None = None

    @property
    def permalink(self):
        return (
            f"/doc/{self.repo}/main/{self.sha}/{self.path}"
            if self.sha
            else f"/doc/{self.repo}/{self.ref}/{self.path}"
        )

    @property
    def dynamic_main(self):
        return f"/doc/{self.repo}/main/{self.path}"

    def github(self, ref=None):
        return f"https://github.com/{self.repo}/blob/{ref or self.sha or self.ref}/{self.path}"

    def github_main(self):
        return self.github("main")

    def github_diff_main(self):
        return f"https://github.com/{self.repo}/compare/main...{self.sha or self.ref}"

    def diff_main(self):
        return f"{self.permalink}?view=diff-main"


def parse(url: str) -> DocRef:
    m = re.match(r"/doc/([^/]+/[^/]+)/(main/([0-9a-f]{7,40})|[^/]+)/(.+)", url)
    if not m:
        raise ValueError(url)
    repo, refpart, sha, path = m.group(1), m.group(2), m.group(3), m.group(4)
    return DocRef(repo, "main" if sha else refpart, path, sha)


def resolve_relative(current: DocRef, href: str) -> str:
    if href.startswith(("http://", "https://", "#", "mailto:")):
        return href
    base = posixpath.dirname(current.path)
    target = posixpath.normpath(posixpath.join(base, href.split("#")[0]))
    frag = ("#" + href.split("#", 1)[1]) if "#" in href else ""
    return DocRef(current.repo, current.ref, target, current.sha).permalink + frag


def dir_view(repo, ref, path, entries, sha=None):
    """Dir structure at ref + README rendered + book link if present."""
    readme = next(
        (e for e in entries if e.rsplit("/", 1)[-1].upper().startswith("README")), None
    )
    book = next((e for e in entries if e.endswith("book.toml") or "/book/" in e), None)
    return {
        "repo": repo,
        "ref": ref,
        "path": path,
        "entries": sorted(entries),
        "readme": DocRef(repo, ref, readme, sha).permalink if readme else None,
        "book": DocRef(repo, ref, book, sha).github() if book else None,
        "permalink": DocRef(repo, ref, path, sha).permalink,
    }


def view_model(ref: DocRef, text: str, source_url=None):
    is_md = ref.path.endswith((".md", ".markdown"))
    return {
        "permalink": ref.permalink,
        "dynamic_main": ref.dynamic_main,
        "github": ref.github(),
        "github_main": ref.github_main(),
        "diff_main": ref.diff_main(),
        "github_diff_main": ref.github_diff_main(),
        "language": language(ref.path),
        "highlight": language(ref.path),
        "views": ["render", "code"] if is_md else ["code"],
        "default_view": "render" if is_md else "code",
        "source": source_url,  # external source link when not GitHub
        "links": [resolve_relative(ref, h) for h in re.findall(r"\]\(([^)]+)\)", text)]
        if is_md
        else [],
    }


def atlas_public_filter(item) -> bool:
    """Public Atlas data served in Launchpad even if absent from ID graph."""
    return item.get("sensitivity", "public") == "public"


def app_links(path: str, apps: dict):
    """Vendored repos + roc app dirs link to their apps."""
    out = []
    for prefix, app in apps.items():
        if path.startswith(prefix):
            out.append(app)
    return out
