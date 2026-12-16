"""Usage: verify_local_model.py HELPER MODEL_DIR ORT_LIB. No downloads or other inputs."""
import argparse
from contextlib import closing
import json
import math
from pathlib import Path
import struct
import tempfile

import atlas_graph
from collection import Collection
from local_vectors import DIM, MODEL, VECTOR, generate


def verify(command):
    """Compare real helper output with Atlas Gate A, then rank a cache hit."""
    # Boundary (#23469): the documented contract is exactly
    # HELPER MODEL_DIR ORT_LIB. Validate up front, before fixture or
    # helper work, so a string command is never char-split downstream
    # and wrong-arity/empty arguments fail with a clear usage error.
    if (isinstance(command, (str, bytes))
            or not isinstance(command, (list, tuple)) or len(command) != 3
            or any(not isinstance(arg, str) or not arg or "\0" in arg
                   or len(arg.encode("utf-8", "surrogatepass")) > 4096
                   or any(0xD800 <= ord(char) <= 0xDFFF for char in arg)
                   for arg in command)):
        raise ValueError("expected command as [helper, model_dir, ort_lib] non-empty strings")
    fixture = Path(__file__).resolve().parents[3] / "atlas-search/fixtures/embed-probes.json"
    probes = json.loads(fixture.read_bytes())
    provenance = probes["provenance"]
    if MODEL != provenance["model"] + "@" + provenance["model_rev"]:
        raise ValueError("model identity differs from Gate A")
    bits = {probe["name"]: probe["single_bits"] for probe in probes["probes"]}
    # Exact strings from fixtures/gen_fixtures.py. Only Atlas adds the query prompt.
    query = "what is the capital of France?"
    document = "The quick brown fox jumps over the lazy dog."
    key = atlas_graph._sha(document)
    with tempfile.TemporaryDirectory() as tmp, closing(Collection(tmp)) as graph:
        vectors = generate(graph.db, command, {key: document}, query)
        actual = VECTOR.pack(*vectors["documents"][key])
        if actual != struct.pack("<768I", *bits["spike_fox"]):
            raise ValueError("document differs from Gate A")
        # The query path re-normalizes once after embedding. Compare direction.
        expected = VECTOR.unpack(struct.pack("<768I", *bits["spike_query_prefix"]))
        unit = atlas_graph._unit_vector(vectors["query"], DIM)
        reference = atlas_graph._unit_vector(list(expected), DIM)
        if math.dist(unit, reference) > 1e-6:
            raise ValueError("query direction differs from the prompted Gate A vector")
        print("Gate A document bits and prompted query direction agree.")

        def embed(texts, question):
            return generate(graph.db, command, texts, question)

        hits = atlas_graph.search({"reference": document}, "canine", embed=embed)
        if len(hits) != 1 or hits[0]["lexical_rank"] is not None or hits[0]["vector_rank"] != 1:
            raise ValueError("semantic-only cache hit missing")
        print("Semantic-only hit retrieved from the document cache.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for field in ("helper", "model_dir", "ort_lib"):
        parser.add_argument(field)
    args = parser.parse_args()
    verify([args.helper, args.model_dir, args.ort_lib])
