"""Luna preprocess / rerank hooks — opt-in only.

Hooks are plain callables supplied by the caller. They run ONLY when
``enabled=True`` is passed explicitly; supplying a hook is not opting in.
With Luna off, query and ranking pass through untouched (and uncalled).
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Callable


@dataclass
class LunaHooks:
    preprocess: Callable[[str, Any], str] | None = None  # (query, context) -> query
    rerank: Callable[[list, str, Any], list] | None = (
        None  # (hits, query, context) -> hits
    )
    enabled: bool = False

    def apply_preprocess(self, query: str, context: Any = None) -> str:
        if not self.enabled or self.preprocess is None:
            return query
        result = self.preprocess(query, context)
        return query if result is None else str(result)

    def apply_rerank(self, hits: list, query: str, context: Any = None) -> list:
        if not self.enabled or self.rerank is None:
            return hits
        result = self.rerank(list(hits), query, context)
        return hits if result is None else list(result)
