"""Offline MiniLM worker. One JSON string in, one normalized float32 vector out."""
import hashlib
import json
import sys
from pathlib import Path

import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

root = Path(sys.argv[1])
# Persisted vectors require the same model and vocabulary across restarts.
for name, digest in {
    "model.onnx": "6fd5d72fe4589f189f8ebc006442dbb529bb7ce38f8082112682524616046452",
    "tokenizer.json": "be50c3628f2bf5bb5e3a7f17b1f74611b2561a3a27eeab05e5aa30f411572037",
}.items():
    with (root / name).open("rb") as file:
        if hashlib.file_digest(file, "sha256").hexdigest() != digest:
            sys.exit(1)

options = ort.SessionOptions()
options.intra_op_num_threads = 1
options.inter_op_num_threads = 1
session = ort.InferenceSession(str(root / "model.onnx"), options, providers=["CPUExecutionProvider"])
tokenizer = Tokenizer.from_file(str(root / "tokenizer.json"))
tokenizer.no_padding()
tokenizer.no_truncation()

for line in sys.stdin.buffer:
    ids = tokenizer.encode(json.loads(line), add_special_tokens=False).ids
    chunks = [ids[i:i + 254] for i in range(0, max(1, min(len(ids), 2032)), 254)]
    vectors = []
    for chunk in chunks:
        tokens = np.array([[101, *chunk, 102]], dtype=np.int64)
        hidden = session.run(None, {"input_ids": tokens, "attention_mask": np.ones_like(tokens),
                                    "token_type_ids": np.zeros_like(tokens)})[0]
        vectors.append(hidden.mean(axis=1)[0])
    vector = np.mean(vectors, axis=0)
    vector /= np.linalg.norm(vector)
    assert vector.shape == (384,) and np.isfinite(vector).all()
    sys.stdout.buffer.write(vector.astype("<f4").tobytes())
    sys.stdout.buffer.flush()
