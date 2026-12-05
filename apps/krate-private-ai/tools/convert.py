#!/usr/bin/env python3
"""Turn a Hugging Face Qwen3 checkpoint into the app's model files.

    python3 -I convert.py MODEL_DIR OUT_DIR [--bits 8|4] [--part-mib 48]

MODEL_DIR holds config.json, tokenizer.json and model.safetensors (bf16) as
published on the model's own page. OUT_DIR receives model.000, model.001 ...
-- one file split into parts under the runtime's 64 MiB read limit -- which
the app reads from its bundled assets and joins back together.

The format is the app's own and has no names in it: a header (the config),
the tokenizer (every token's bytes and the merges by rank), then the weights
in a fixed order. Big matrices are quantised in blocks of 32 with an f16
scale per block (8-bit: q in -127..127; 4-bit: q in 0..15 around 8, the low
nibble holding the first 16 values of a block and the high nibble the next
16). Norm weights stay f32. Only numpy is needed.
"""
import json
import os
import struct
import sys

import numpy as np

QK = 32


def bytes_to_unicode():
    """GPT-2's byte <-> printable character table, as tokenizers uses it."""
    bs = list(range(ord("!"), ord("~") + 1)) + list(range(ord("\xa1"), ord("\xac") + 1)) + list(
        range(ord("\xae"), ord("\xff") + 1)
    )
    cs = bs[:]
    n = 0
    for b in range(256):
        if b not in bs:
            bs.append(b)
            cs.append(256 + n)
            n += 1
    return {chr(c): b for b, c in zip(bs, cs)}


def load_safetensors(path):
    f = open(path, "rb")
    n = struct.unpack("<Q", f.read(8))[0]
    header = json.loads(f.read(n))
    base = 8 + n
    mm = np.memmap(path, dtype=np.uint8, mode="r")
    tensors = {}
    for name, meta in header.items():
        if name == "__metadata__":
            continue
        start, end = meta["data_offsets"]
        tensors[name] = (meta["dtype"], meta["shape"], mm[base + start : base + end])
    return tensors


def as_f32(t):
    dtype, shape, raw = t
    if dtype == "BF16":
        u = np.frombuffer(raw, dtype=np.uint16).astype(np.uint32) << 16
        return u.view(np.float32).reshape(shape)
    if dtype == "F32":
        return np.frombuffer(raw, dtype=np.float32).reshape(shape)
    if dtype == "F16":
        return np.frombuffer(raw, dtype=np.float16).astype(np.float32).reshape(shape)
    raise SystemExit(f"unsupported dtype {dtype}")


def quantise(w, bits):
    rows, cols = w.shape
    assert cols % QK == 0, (rows, cols)
    blocks = w.reshape(rows, cols // QK, QK).astype(np.float32)
    if bits == 8:
        amax = np.abs(blocks).max(axis=2)
        d = amax / 127.0
        inv = np.where(d > 0, 1.0 / np.where(d > 0, d, 1), 0)
        q = np.clip(np.round(blocks * inv[:, :, None]), -127, 127).astype(np.int8)
        data = q.reshape(-1).tobytes()
    else:
        # llama.cpp's Q4_0: the value of largest magnitude maps to -8.
        idx = np.abs(blocks).argmax(axis=2)
        mx = np.take_along_axis(blocks, idx[:, :, None], axis=2)[:, :, 0]
        d = mx / -8.0
        inv = np.where(d != 0, 1.0 / np.where(d != 0, d, 1), 0)
        q = np.clip(np.floor(blocks * inv[:, :, None] + 8.5), 0, 15).astype(np.uint8)
        lo = q[:, :, :16]
        hi = q[:, :, 16:]
        data = (lo | (hi << 4)).astype(np.uint8).reshape(-1).tobytes()
    scales = d.astype(np.float16).reshape(-1).tobytes()
    return data, scales


class Out:
    def __init__(self):
        self.parts = []
        self.size = 0

    def put(self, b):
        self.parts.append(b)
        self.size += len(b)

    def u32(self, *v):
        self.put(struct.pack("<" + "I" * len(v), *v))

    def f32(self, *v):
        self.put(struct.pack("<" + "f" * len(v), *v))

    def align(self, n=16):
        pad = (-self.size) % n
        if pad:
            self.put(b"\0" * pad)


def main():
    args = sys.argv[1:]
    bits = 8
    part_mib = 48
    if "--bits" in args:
        i = args.index("--bits")
        bits = int(args[i + 1])
        del args[i : i + 2]
    if "--part-mib" in args:
        i = args.index("--part-mib")
        part_mib = int(args[i + 1])
        del args[i : i + 2]
    src, dst = args
    cfg = json.load(open(os.path.join(src, "config.json")))
    tok = json.load(open(os.path.join(src, "tokenizer.json")))
    tensors = load_safetensors(os.path.join(src, "model.safetensors"))

    added = {a["content"]: a["id"] for a in tok["added_tokens"]}
    vocab = tok["model"]["vocab"]
    n_tokens = max(max(vocab.values()), max(added.values())) + 1
    b2u = bytes_to_unicode()
    token_bytes = [b""] * n_tokens
    for s, i in vocab.items():
        token_bytes[i] = bytes(b2u[c] for c in s)
    for s, i in added.items():
        token_bytes[i] = s.encode("utf-8")
    merges = []
    for m in tok["model"]["merges"]:
        a, b = m if isinstance(m, list) else m.split(" ")
        merges.append((vocab[a], vocab[b], vocab[a + b]))

    out = Out()
    out.put(b"KRLM")
    out.u32(1, bits)
    L = cfg["num_hidden_layers"]
    H = cfg["hidden_size"]
    out.u32(
        cfg["vocab_size"],
        H,
        cfg["intermediate_size"],
        L,
        cfg["num_attention_heads"],
        cfg["num_key_value_heads"],
        cfg["head_dim"],
    )
    out.f32(float(cfg["rope_theta"]), float(cfg["rms_norm_eps"]))
    out.u32(
        added["<|endoftext|>"],
        added["<|im_start|>"],
        added["<|im_end|>"],
        added["<think>"],
        added["</think>"],
    )
    # Tokenizer.
    out.u32(n_tokens)
    for b in token_bytes:
        out.put(struct.pack("<H", len(b)) + b)
    out.u32(len(merges))
    out.put(np.array(merges, dtype=np.uint32).reshape(-1).tobytes())
    out.align()

    def norm(name):
        w = as_f32(tensors[name]).astype(np.float32).reshape(-1)
        out.u32(len(w))
        out.align()
        out.put(w.tobytes())
        out.align()

    def mat(name):
        w = as_f32(tensors[name])
        rows, cols = w.shape
        data, scales = quantise(w, bits)
        out.u32(rows, cols)
        out.align()
        out.put(data)
        out.align()
        out.put(scales)
        out.align()

    for i in range(L):
        p = f"model.layers.{i}."
        norm(p + "input_layernorm.weight")
        mat(p + "self_attn.q_proj.weight")
        mat(p + "self_attn.k_proj.weight")
        mat(p + "self_attn.v_proj.weight")
        mat(p + "self_attn.o_proj.weight")
        norm(p + "self_attn.q_norm.weight")
        norm(p + "self_attn.k_norm.weight")
        norm(p + "post_attention_layernorm.weight")
        mat(p + "mlp.gate_proj.weight")
        mat(p + "mlp.up_proj.weight")
        mat(p + "mlp.down_proj.weight")
        print(f"layer {i + 1}/{L}", file=sys.stderr)
    norm("model.norm.weight")
    mat("lm_head.weight" if "lm_head.weight" in tensors else "model.embed_tokens.weight")
    out.put(b"KEND")

    blob = b"".join(out.parts)
    os.makedirs(dst, exist_ok=True)
    for f in os.listdir(dst):
        if f.startswith("model."):
            os.remove(os.path.join(dst, f))
    part = part_mib * 1024 * 1024
    count = 0
    for n, at in enumerate(range(0, len(blob), part)):
        with open(os.path.join(dst, f"model.{n:03d}"), "wb") as f:
            f.write(blob[at : at + part])
        count += 1
    with open(os.path.join(dst, "model.index"), "w") as f:
        f.write(f"{count}\n")
    print(f"{len(blob)} bytes in {(len(blob) + part - 1) // part} parts, {bits}-bit", file=sys.stderr)


if __name__ == "__main__":
    main()
