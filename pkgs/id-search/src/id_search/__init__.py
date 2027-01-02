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
from .personalize import (
    ACTIVITY_KINDS,
    Activity,
    ActivityLog,
    GlobalWeights,
    LayeredCache,
    PersonalPipeline,
    apply_boosts,
    history_boosts,
)
from .queue import Batch, ColabBatchQueue, HeldError
from .requestor import RequestorCache, RequestorContext
from .search import search
from .streaming import sse, stream_search
from .trace import EmbeddedTraceSink, SearchTrace, StoredTraceSink, embed_text
from .ux import StableStack, StackItem
from .worker import Classification, Worker, classify

__all__ = [
    "ACTIVITY_KINDS",
    "VENUES",
    "Activity",
    "ActivityLog",
    "AggregatedHit",
    "ArtifactStore",
    "Batch",
    "Classification",
    "ColabBatchQueue",
    "EmbeddedTraceSink",
    "GlobalWeights",
    "HeldError",
    "Hit",
    "LayeredCache",
    "LunaHooks",
    "PersonalPipeline",
    "RequestorCache",
    "RequestorContext",
    "SearchTrace",
    "StableStack",
    "StackItem",
    "StoredTraceSink",
    "Worker",
    "aggregate",
    "apply_boosts",
    "build_embed_command",
    "build_search_command",
    "classify",
    "content_id",
    "embed_directory",
    "embed_text",
    "history_boosts",
    "search",
    "search_directory",
    "sse",
    "stream_search",
    "term_weights",
]
