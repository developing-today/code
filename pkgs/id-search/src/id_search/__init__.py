"""Core ID search: worker, Colab batch queue, artifacts, requestor context,
multi-venue RRF aggregation, opt-in Luna hooks, traces, directory search."""

from .aggregate import VENUES, AggregatedHit, Hit, aggregate, term_weights
from .artifacts import ArtifactStore, content_id
from .dirsearch import (
    build_embed_command,
    build_search_command,
    embed_directory,
    search_directory,
)
from .luna import LunaHooks
from .queue import Batch, ColabBatchQueue, HeldError
from .requestor import RequestorCache, RequestorContext
from .search import search
from .trace import EmbeddedTraceSink, SearchTrace, StoredTraceSink, embed_text
from .worker import Classification, Worker, classify

__all__ = [
    "VENUES",
    "AggregatedHit",
    "ArtifactStore",
    "Batch",
    "Classification",
    "ColabBatchQueue",
    "EmbeddedTraceSink",
    "HeldError",
    "Hit",
    "LunaHooks",
    "RequestorCache",
    "RequestorContext",
    "SearchTrace",
    "StoredTraceSink",
    "Worker",
    "aggregate",
    "build_embed_command",
    "build_search_command",
    "classify",
    "content_id",
    "embed_directory",
    "embed_text",
    "search",
    "search_directory",
    "term_weights",
]
