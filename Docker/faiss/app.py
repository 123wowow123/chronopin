"""
The FAISS search microservice, run in development and production alike.

Speaks the HTTP contract the Node app uses (src/server/model/searchPin.ts):

  GET    /faiss/search?q=<text>&k=<n>[&model=multi|both]
                                  -> {"res": [{"index": <pinId>, "match": <score>}], "took": <ms>}
  POST   /faiss/add     {"id", "title", "description"}   (an upsert)
  DELETE /faiss/remove  {"id"}

A pin's title and description are embedded together and normalised, so the
inner-product index scores by cosine similarity. Each index is written to its
file after every change, so it survives a container restart.

Two indexes of the same pins, each with its own model:

  en     BAAI/bge-small-en-v1.5, English only. What duplicate detection's
         thresholds and the address match's score are calibrated against.
  multi  paraphrase-multilingual-mpnet-base-v2 (was MiniLM-L12 until 2026-10-28),
         which puts a query in any of the site's languages near the English
         text it means: a Chinese or Japanese search found 2 of 14 test pins in
         the English index and 10 and 12 in the MiniLM one. It reads English a
         little worse than bge (12 of 14). On 1,732 translated titles and
         description sentences (80 pins, 15 languages, whole corpus) mpnet found
         the pin in the top ten 0.948 / 0.513 of the time (title / description)
         against MiniLM's 0.918 / 0.406, at a quarter of its indexing speed.

model=both reads a query with each and keeps each pin's better score, the
multilingual one raised by MULTILINGUAL_BOOST (its scores run lower): a search
then finds its pins in whatever language it was typed, whatever the page's
language. On 84 test queries (14 pins, in en/zh/ja/es/de/fr) it found 74 in the
top ten, against 45 for the English index and 69 for the multilingual one,
English still 14 of 14; boosts from 0.10 to 0.15 all found 71-74. With mpnet
(2026-10-28) the best boost is lower, as its English reads closer to bge's: end to
end, boost 0.05 gave English MRR 0.902 (0.15: 0.857) and 15-language recall@10
0.843 (0.15: 0.845; best 0.848 at 0.08).

Both embed only the pin's English words: indexing its translations as well
found no more (65 of 84 test queries against 69).
"""

from contextlib import asynccontextmanager
import os
import re
import threading
import time

import faiss
import numpy as np
from fastapi import Body, FastAPI, HTTPException, Query
from fastembed import TextEmbedding

MODEL_PATHS = {
    "en": (os.environ.get("EMBEDDING_MODEL", "BAAI/bge-small-en-v1.5"), os.environ.get("INDEX_PATH", "/data/pins.faiss")),
    "multi": (
        os.environ.get("MULTILINGUAL_MODEL", "sentence-transformers/paraphrase-multilingual-mpnet-base-v2"),
        os.environ.get("MULTILINGUAL_INDEX_PATH", "/data/pins-multi-mpnet.faiss"),
    ),
}
MULTILINGUAL_BOOST = float(os.environ.get("MULTILINGUAL_BOOST", "0.05"))
FLUSH_INTERVAL_S = float(os.environ.get("FAISS_FLUSH_INTERVAL_S", "10"))
# Devanagari, Thai, Hangul (syllables and jamo), CJK ideographs, hiragana and katakana.
CJK = re.compile("[\u0900-\u097f\u0e00-\u0e7f\u1100-\u11ff\u3040-\u30ff\u3130-\u318f\u3400-\u9fff\uac00-\ud7a3\uf900-\ufaff]")


class Space:
    """One model and the index of pins it embedded."""

    def __init__(self, model_name, path):
        self.model_name = model_name
        self.path = path
        self.lock = threading.RLock()
        self.save_lock = threading.Lock()
        self.dirty = False
        self.model = TextEmbedding(model_name)
        self.dimension = len(next(iter(self.model.embed(["dimension probe"]))))
        self.index = self.load()

    def load(self):
        if os.path.exists(self.path):
            index = faiss.read_index(self.path)
            if index.d == self.dimension:
                return index
            print(f"Ignoring {self.path}: built for dimension {index.d}, model has {self.dimension}")
        return self.empty()

    def empty(self):
        return faiss.IndexIDMap2(faiss.IndexFlatIP(self.dimension))

    def mark_dirty(self):
        self.dirty = True

    def flush(self, force=False):
        if not self.dirty and not force:
            return
        with self.save_lock:
            if not self.dirty and not force:
                return
            with self.lock:
                snapshot = faiss.clone_index(self.index)
                self.dirty = False
            os.makedirs(os.path.dirname(self.path) or ".", exist_ok=True)
            tmp_path = f"{self.path}.tmp.{os.getpid()}"
            faiss.write_index(snapshot, tmp_path)
            os.replace(tmp_path, self.path)

    def embed(self, texts):
        vectors = np.array(list(self.model.embed(texts)), dtype="float32")
        faiss.normalize_L2(vectors)
        return vectors


spaces = {name: Space(model_name, path) for name, (model_name, path) in MODEL_PATHS.items()}
_stop_flusher = threading.Event()


def _flusher_loop():
    while not _stop_flusher.wait(FLUSH_INTERVAL_S):
        for space in spaces.values():
            try:
                space.flush()
            except Exception as err:
                print(f"FAISS background flush failed for {space.path}: {err}")


@asynccontextmanager
async def lifespan(_app: FastAPI):
    worker = threading.Thread(target=_flusher_loop, daemon=True, name="faiss-flusher")
    worker.start()
    try:
        yield
    finally:
        _stop_flusher.set()
        for space in spaces.values():
            try:
                space.flush()
            except Exception as err:
                print(f"FAISS shutdown flush failed for {space.path}: {err}")


app = FastAPI(lifespan=lifespan)


@app.get("/health")
def health():
    return {name: {"model": space.model_name, "count": space.index.ntotal, "dirty": space.dirty} for name, space in spaces.items()}


def nearest(name, q, k):
    space = spaces[name]
    if space.index.ntotal == 0:
        return []
    vector = space.embed([q])
    with space.lock:
        total = space.index.ntotal
        if total == 0:
            return []
        scores, ids = space.index.search(vector, min(k, total))
    return [(int(pin_id), float(score)) for pin_id, score in zip(ids[0], scores[0]) if pin_id != -1]


@app.get("/faiss/search")
def search(q: str = Query("", max_length=2000), k: int = Query(20, ge=1, le=500), model: str = "en"):
    if model not in spaces and model != "both":
        raise HTTPException(400, f"no such model: {model}")
    started = time.perf_counter()
    if not q.strip():
        return {"res": [], "took": 0}

    if model == "both":
        # The English model has nothing to read in Hindi, Thai, Hangul, Chinese or Japanese
        # and places such a query near whatever it associates with the script
        # (Korean restaurants for any Korean search) at scores the multilingual
        # model's real matches only tie: those queries are read by that one alone.
        best = {} if CJK.search(q) else dict(nearest("en", q, k))
        for pin_id, score in nearest("multi", q, k):
            best[pin_id] = max(best.get(pin_id, -1.0), score + MULTILINGUAL_BOOST)
        found = sorted(best.items(), key=lambda hit: -hit[1])[:k]
    else:
        found = nearest(model, q, k)

    res = [{"index": pin_id, "match": score} for pin_id, score in found]
    return {"res": res, "took": round((time.perf_counter() - started) * 1000)}


@app.post("/faiss/add")
def add(id: int = Body(...), title: str = Body(""), description: str = Body("")):
    text = "\n".join(part for part in (title, description) if part)[:8000]
    ids = np.array([id], dtype="int64")
    vectors = {name: space.embed([text]) for name, space in spaces.items()}
    for name, space in spaces.items():
        with space.lock:
            space.index.remove_ids(ids)
            space.index.add_with_ids(vectors[name], ids)
            space.mark_dirty()
    return {"id": id, "count": spaces["en"].index.ntotal}


@app.delete("/faiss/remove")
def remove(id: int = Body(..., embed=True)):
    ids = np.array([id], dtype="int64")
    removed = 0
    for space in spaces.values():
        with space.lock:
            count = int(space.index.remove_ids(ids))
            removed = max(removed, count)
            if count > 0:
                space.mark_dirty()
    return {"id": id, "removed": removed, "count": spaces["en"].index.ntotal}


@app.delete("/faiss/reset")
def reset():
    for space in spaces.values():
        with space.lock:
            space.index = space.empty()
            space.mark_dirty()
        space.flush(force=True)
    return {"count": 0}
