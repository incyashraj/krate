#!/usr/bin/env python3
# Hush's people, built once from two CC0 packs by Quaternius:
#   Universal Base Characters (Standard): two bodies, hair, eyes, brows
#   Universal Animation Library (Standard): the clips, on the same rig
#
#   python3 -I apps/krate-hush/tools/people.py \
#       "<Universal Base Characters[Standard] dir>" "<UAL1_Standard.glb>" \
#       apps/krate-hush/assets/people
#
# Writes people.bin: the skeleton of each body, every mesh quantised (with
# which part of the clothes each vertex belongs to), the clips sampled at a
# fixed rate, and the few textures, palettised. The game reads it in
# src/people.rs; the layout is written down there and in `write()` below.
#
# Nobody in the house is in their underwear: the body under the clothes is
# smoothed and draped into the shape of cloth here, and the game pushes
# it out along its normals by the thickness of the top or trousers chosen.
# Reads the packs with nothing but json, struct, numpy, scipy and Pillow.
import json
import os
import struct
import sys
import zlib

import numpy as np
from PIL import Image
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import dijkstra

VERSION = 1

# ---- glTF -------------------------------------------------------------------------

CT = {5120: np.int8, 5121: np.uint8, 5122: np.int16, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
NC = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


class Gltf:
    def __init__(self, path):
        self.path = path
        if path.endswith(".glb"):
            f = open(path, "rb").read()
            jl = struct.unpack_from("<I", f, 12)[0]
            self.g = json.loads(f[20 : 20 + jl])
            off = 20 + jl
            bl = struct.unpack_from("<I", f, off)[0]
            self.bins = [f[off + 8 : off + 8 + bl]]
        else:
            self.g = json.load(open(path))
            d = os.path.dirname(path)
            self.bins = [open(os.path.join(d, b["uri"]), "rb").read() for b in self.g["buffers"]]
        self.nodes = self.g["nodes"]

    def acc(self, i):
        a = self.g["accessors"][i]
        bv = self.g["bufferViews"][a["bufferView"]]
        dt = np.dtype(CT[a["componentType"]])
        n = NC[a["type"]]
        buf = self.bins[bv.get("buffer", 0)]
        off = bv.get("byteOffset", 0) + a.get("byteOffset", 0)
        stride = bv.get("byteStride", dt.itemsize * n)
        cnt = a["count"]
        raw = np.frombuffer(buf, dtype=np.uint8, count=stride * (cnt - 1) + dt.itemsize * n, offset=off)
        rows = np.lib.stride_tricks.as_strided(raw, shape=(cnt, dt.itemsize * n), strides=(stride, 1))
        arr = np.ascontiguousarray(rows).view(dt).reshape(cnt, n)
        if a.get("normalized"):
            if dt == np.uint8:
                arr = arr.astype(np.float64) / 255.0
            elif dt == np.uint16:
                arr = arr.astype(np.float64) / 65535.0
            elif dt == np.int8:
                arr = np.maximum(arr.astype(np.float64) / 127.0, -1.0)
            elif dt == np.int16:
                arr = np.maximum(arr.astype(np.float64) / 32767.0, -1.0)
        return arr

    def node(self, name):
        for i, n in enumerate(self.nodes):
            if n.get("name") == name:
                return i
        raise KeyError(name)

    def parents(self):
        p = [-1] * len(self.nodes)
        for i, n in enumerate(self.nodes):
            for c in n.get("children", []):
                p[c] = i
        return p


# ---- small maths ------------------------------------------------------------------


def quat_mat(q):
    x, y, z, w = q
    return np.array(
        [
            [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
            [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
            [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
        ]
    )


def trs(t, r, s):
    m = np.eye(4)
    m[:3, :3] = quat_mat(r) * np.asarray(s)[None, :]
    m[:3, 3] = t
    return m


def node_trs(n):
    if "matrix" in n:
        raise ValueError("matrix nodes are not expected in these packs")
    return (
        np.array(n.get("translation", [0, 0, 0]), dtype=np.float64),
        np.array(n.get("rotation", [0, 0, 0, 1]), dtype=np.float64),
        np.array(n.get("scale", [1, 1, 1]), dtype=np.float64),
    )


# ---- the skeleton -----------------------------------------------------------------


class Skeleton:
    """The 65 joints of a skin, in the skin's order, with the rest pose."""

    def __init__(self, gl, skin=0):
        sk = gl.g["skins"][skin]
        self.nodes = sk["joints"]
        self.names = [gl.nodes[j]["name"] for j in self.nodes]
        np_ = gl.parents()
        idx = {n: i for i, n in enumerate(self.nodes)}
        self.parent = [idx.get(np_[j], -1) for j in self.nodes]
        # Everything above the root joint (the Armature node), folded in.
        top = np.eye(4)
        k = np_[self.nodes[0]]
        chain = []
        while k >= 0:
            chain.append(k)
            k = np_[k]
        for k in reversed(chain):
            top = top @ trs(*node_trs(gl.nodes[k]))
        self.top = top
        self.rest = [node_trs(gl.nodes[j]) for j in self.nodes]
        ibm = gl.acc(sk["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
        self.ibm = ibm.astype(np.float64)
        self.glob = self.globals([r[1] for r in self.rest], [r[0] for r in self.rest])

    def globals(self, rots, trans):
        out = [None] * len(self.nodes)
        for j in range(len(self.nodes)):
            m = trs(trans[j], rots[j], self.rest[j][2])
            out[j] = (self.top if self.parent[j] < 0 else out[self.parent[j]]) @ m
        return np.array(out)

    def index(self, name):
        return self.names.index(name)


# ---- meshes -----------------------------------------------------------------------

# What each vertex is. The game colours and thickens by this.
SKIN, TOP, LEGS, SHOES, HAIR, EYES, BROWS = 0, 1, 2, 3, 4, 5, 6
# Flag bits, per vertex.
F_SOLE, F_POCKET, F_FRONT, F_COLLAR, F_HEM = 1, 2, 4, 8, 16
# The band round the neckline.
F_BAND = 32
# The bottom of a top, which hangs loose over the trousers.
F_WAIST = 64


def prim_arrays(gl, prim):
    at = prim["attributes"]
    pos = gl.acc(at["POSITION"]).astype(np.float64)
    nrm = gl.acc(at["NORMAL"]).astype(np.float64)
    uv = gl.acc(at["TEXCOORD_0"]).astype(np.float64)
    jn = gl.acc(at["JOINTS_0"]).astype(np.int64)
    wt = gl.acc(at["WEIGHTS_0"]).astype(np.float64)
    ix = gl.acc(prim["indices"]).astype(np.int64).reshape(-1, 3)
    return dict(pos=pos, nrm=nrm, uv=uv, jn=jn, wt=wt, ix=ix)


def mesh_of(gl, node_name):
    n = gl.nodes[gl.node(node_name)]
    prims = gl.g["meshes"][n["mesh"]]["primitives"]
    if len(prims) != 1:
        raise ValueError(f"{node_name}: one primitive expected")
    return prim_arrays(gl, prims[0])


def skinned(skel, m):
    """Bind-pose world positions of a mesh (the mesh space mapped through the
    skin), to classify and measure in."""
    mats = np.einsum("jab,jbc->jac", skel.glob, skel.ibm)
    p = np.concatenate([m["pos"], np.ones((len(m["pos"]), 1))], 1)
    out = np.zeros((len(p), 3))
    for k in range(4):
        w = m["wt"][:, k : k + 1]
        out += w * np.einsum("vab,vb->va", mats[m["jn"][:, k]], p)[:, :3]
    return out


def weld(pos, eps=1e-5):
    """One id per distinct position, so seams in the UVs are not seams in the
    shape."""
    q = np.round(pos / eps).astype(np.int64)
    _, inv = np.unique(q, axis=0, return_inverse=True)
    return inv.reshape(-1)


def adjacency(ix, n, wid=None):
    a = ix if wid is None else wid[ix]
    e = np.concatenate([a[:, [0, 1]], a[:, [1, 2]], a[:, [2, 0]]])
    e = np.concatenate([e, e[:, ::-1]])
    m = coo_matrix((np.ones(len(e)), (e[:, 0], e[:, 1])), shape=(n, n)).tocsr()
    m.data[:] = 1.0
    return m


def vertex_normals(pos, ix, wid):
    n_w = wid.max() + 1
    wp = np.zeros((n_w, 3))
    wp[wid] = pos
    f = wid[ix]
    fn = np.cross(wp[f[:, 1]] - wp[f[:, 0]], wp[f[:, 2]] - wp[f[:, 0]])
    acc = np.zeros((n_w, 3))
    for k in range(3):
        np.add.at(acc, f[:, k], fn)
    acc /= np.maximum(np.linalg.norm(acc, axis=1, keepdims=True), 1e-12)
    return acc[wid]


# ---- the body: which part is skin, top, trousers, shoes ---------------------------

GROUPS = {
    "head": ["Head"],
    "neck": ["neck_01"],
    "torso": ["spine_01", "spine_02", "spine_03", "clavicle_l", "clavicle_r"],
    "arm": ["upperarm_l", "upperarm_r", "lowerarm_l", "lowerarm_r"],
    "hand": ["hand_l", "hand_r"],
    "pelvis": ["root", "pelvis"],
    "thigh": ["thigh_l", "thigh_r", "calf_l", "calf_r"],
    "foot": ["foot_l", "foot_r", "ball_l", "ball_r", "ball_leaf_l", "ball_leaf_r"],
}


def group_weights(skel, m):
    gi = {}
    for g, names in GROUPS.items():
        for nm in names:
            gi[skel.index(nm)] = g
    for j, nm in enumerate(skel.names):
        if j not in gi:
            # fingers and thumbs
            gi[j] = "hand" if any(nm.startswith(f) for f in ("index", "middle", "ring", "pinky", "thumb")) else "torso"
    out = {g: np.zeros(len(m["pos"])) for g in GROUPS}
    for k in range(4):
        for j in range(len(skel.names)):
            sel = m["jn"][:, k] == j
            out[gi[j]][sel] += m["wt"][sel, k]
    return out


def joint_pos(skel, name):
    return skel.glob[skel.index(name)][:3, 3]


def classify_body(skel, m, wp):
    """The part of the clothes each vertex belongs to, from its bones and
    where it sits in the rest pose."""
    gw = group_weights(skel, m)
    y = wp[:, 1]
    z = wp[:, 2]
    neck = joint_pos(skel, "neck_01")
    head = joint_pos(skel, "Head")
    pelvis = joint_pos(skel, "pelvis")
    spine1 = joint_pos(skel, "spine_01")
    ankle = 0.5 * (joint_pos(skel, "foot_l")[1] + joint_pos(skel, "foot_r")[1])
    kind = np.full(len(wp), TOP)
    legs = gw["pelvis"] + gw["thigh"]
    # The waist: a little above the hip joint, the same all round.
    waist = pelvis[1] + 0.45 * (spine1[1] - pelvis[1]) + 0.03
    kind[(legs > 0.5) & (y < waist)] = LEGS
    kind[(y < waist - 0.06) & (gw["torso"] < 0.6) & (gw["arm"] < 0.3) & (gw["hand"] < 0.3)] = LEGS
    # Shoes: the foot, and up to just above the ankle bone.
    kind[(gw["foot"] > 0.4) | (y < ankle + 0.035)] = SHOES
    # Skin: the head and neck above a round collar, and the hands.
    collar = neck[1] + 0.012 - 0.028 * np.clip((z - neck[2]) / 0.08, 0, 1)
    kind[(gw["head"] + gw["neck"] > 0.5) & (y > collar)] = SKIN
    kind[y > head[1]] = SKIN
    kind[gw["hand"] > 0.5] = SKIN
    return kind


def faces_by_kind(ix, kind):
    """Each triangle takes the kind most of its corners have (ties go to the
    most covering: top, then trousers, then shoes, then skin)."""
    k = kind[ix]
    rank = np.array([0, 3, 2, 1, 0, 0, 0])
    out = np.zeros(len(ix), dtype=np.int64)
    for f in range(len(ix)):
        c = list(k[f])
        best = max(set(c), key=lambda v: (c.count(v), rank[v]))
        out[f] = best
    return out


def split_by_face_kind(m, fk):
    """Vertices shared by triangles of different kinds are copied, one copy a
    kind, so every triangle is one material end to end."""
    keys = {}
    order = []
    new_ix = np.zeros_like(m["ix"])
    for f in range(len(m["ix"])):
        for c in range(3):
            v = m["ix"][f, c]
            key = (v, fk[f])
            if key not in keys:
                keys[key] = len(order)
                order.append(key)
            new_ix[f, c] = keys[key]
    src = np.array([o[0] for o in order])
    kinds = np.array([o[1] for o in order])
    out = {k: v[src] for k, v in m.items() if k != "ix"}
    out["ix"] = new_ix
    out["kind"] = kinds
    out["src"] = src
    return out


def taubin(pos, adj, movable, iters, lam=0.5, mu=-0.53):
    deg = np.asarray(adj.sum(1)).reshape(-1)
    deg[deg == 0] = 1
    p = pos.copy()
    mv = movable[:, None]
    for _ in range(iters):
        for f in (lam, mu):
            avg = adj @ p / deg[:, None]
            p = np.where(mv, p + f * (avg - p), p)
    return p


def loosen(skel, pos, wkind, border):
    from scipy.spatial import cKDTree

    out = pos.copy()
    jp = lambda n: joint_pos(skel, n)
    segs = []
    for s in ("l", "r"):
        segs.append((LEGS, jp("thigh_" + s), jp("calf_" + s), s, 0.75, True))
        segs.append((LEGS, jp("calf_" + s), jp("foot_" + s), s, 0.8, False))
        segs.append((TOP, jp("upperarm_" + s), jp("lowerarm_" + s), s, 0.6, True))
        segs.append((TOP, jp("lowerarm_" + s), jp("hand_" + s), s, 0.6, False))
    for kind, a, b, side, amount, root in segs:
        sx = 1.0 if a[0] > 0 else -1.0
        d = b - a
        ln = np.linalg.norm(d)
        ax = d / ln
        rel = pos - a
        t = rel @ ax / ln
        radial = rel - np.outer(rel @ ax, ax)
        r = np.linalg.norm(radial, axis=1)
        sel = (wkind == kind) & ~border & (np.sign(pos[:, 0]) == sx) & (t >= -0.05) & (t <= 1.05) & (r < 0.16)
        if kind == TOP:
            sel &= np.abs(pos[:, 0]) > abs(jp("upperarm_" + side)[0]) - 0.02
        if sel.sum() < 10:
            continue
        bins = np.clip((t[sel] * 10).astype(int), 0, 9)
        ring = np.zeros(10)
        for k in range(10):
            rr = r[sel][bins == k]
            ring[k] = np.percentile(rr, 90) if len(rr) else 0
        for k in range(10):
            if ring[k] == 0:
                ring[k] = ring[max(k - 1, 0)]
        ring = np.convolve(np.pad(ring, 1, mode="edge"), [0.25, 0.5, 0.25], mode="valid")
        target = ring[bins] * 0.97
        rs = r[sel]
        grow = np.where(rs < target, (target - rs) * amount, 0.0)
        if root:
            # Into the hip or the shoulder, gently.
            k = np.clip((t[sel] - 0.05) / 0.4, 0, 1)
            grow *= k * k * (3 - 2 * k)
        edge_pts = pos[(wkind == kind) & border]
        if len(edge_pts):
            dist, _ = cKDTree(edge_pts).query(pos[sel])
            grow *= np.clip(dist / 0.07, 0, 1)
        dirn = radial[sel] / np.maximum(r[sel], 1e-6)[:, None]
        idx = np.where(sel)[0]
        out[idx] = pos[idx] + dirn * grow[:, None]
    return out


def drape(skel, pos, wkind, border, slope=0.35, most=0.06, amount=0.9):
    """A top hangs from the chest and the shoulder blades like cloth over a
    frame, front and back: each point stands out at least as far as the
    cloth falling from the points above it (less a slope), and as far as
    the two highest points beside it at its height (the cloth bridges the
    groove between two muscles, or two breasts)."""
    from scipy.spatial import cKDTree

    out = pos.copy()
    arm_x = abs(joint_pos(skel, "upperarm_l")[0]) - 0.03
    pelvis = joint_pos(skel, "pelvis")
    neck = joint_pos(skel, "neck_01")
    sel = (wkind == TOP) & ~border & (np.abs(pos[:, 0]) < arm_x)
    sel &= (pos[:, 1] > pelvis[1] - 0.02) & (pos[:, 1] < neck[1] - 0.02)
    edge_pts = pos[(wkind == TOP) & border]
    tree = cKDTree(edge_pts) if len(edge_pts) else None
    mid_z = 0.5 * (pos[sel, 2].max() + pos[sel, 2].min())
    for side in (1.0, -1.0):
        idx = np.where(sel & ((pos[:, 2] - mid_z) * side > 0.02))[0]
        if len(idx) < 8:
            continue
        x, y, z = pos[idx, 0], pos[idx, 1], (pos[idx, 2] - mid_z) * side
        dx = x[None, :] - x[:, None]
        dy = y[None, :] - y[:, None]
        # Falling from above.
        near = (np.abs(dx) < 0.03) & (dy >= 0) & (dy < 0.25)
        hang = np.where(near, z[None, :] - slope * dy, -1.0).max(1)
        # Bridging across, at the same height.
        level = np.abs(dy) < 0.02
        left = np.where(level & (dx < -0.005) & (dx > -0.18), z[None, :], -1.0).max(1)
        right = np.where(level & (dx > 0.005) & (dx < 0.18), z[None, :], -1.0).max(1)
        bridge = np.minimum(left, right) - 0.002
        target = np.maximum(z, np.maximum(hang, bridge))
        grow = np.clip(target - z, 0, most) * amount
        if tree is not None:
            dist, _ = tree.query(pos[idx])
            grow *= np.clip(dist / 0.05, 0, 1)
        out[idx, 2] += grow * side
    return out


def collar_tube(skel, body, wid, wkind, sets, out_pos):
    """A ribbed band round the neckline of the top, which hides the edge of
    the triangles the neckline crosses."""
    neck = joint_pos(skel, "neck_01")
    loop = [w for w in range(len(sets)) if sets[w] >= {TOP, SKIN} and abs(out_pos[w, 0]) <= 0.3]
    if len(loop) < 8:
        return None
    loop = np.array(loop)
    p = out_pos[loop]
    c = p.mean(0)
    order = np.argsort(np.arctan2(p[:, 0] - c[0], p[:, 2] - c[2]))
    loop, p = loop[order], p[order]
    # A smooth line round the neck, not the zigzag of the vertices on it.
    for _ in range(6):
        p = 0.5 * p + 0.25 * (np.roll(p, 1, 0) + np.roll(p, -1, 0))
    # One source vertex per welded one, for its skinning and its uv.
    first = {}
    for v in range(len(wid)):
        if body["kind"][v] == TOP:
            first.setdefault(int(wid[v]), v)
    src = np.array([first.get(int(w), 0) for w in loop])
    n = len(loop)
    seg = 6
    up = np.array([0.0, 1.0, 0.0])
    pos, nrm = [], []
    for i in range(n):
        t = p[(i + 1) % n] - p[i - 1]
        t /= np.linalg.norm(t)
        out = p[i] - c
        out[1] = 0
        out -= t * (out @ t)
        out /= max(np.linalg.norm(out), 1e-6)
        b = np.cross(t, out)
        if b @ up < 0:
            b = -b
        centre = p[i] + out * 0.003 + b * 0.001
        for k in range(seg):
            a = 2 * np.pi * k / seg
            d = out * np.cos(a) + b * np.sin(a)
            pos.append(centre + d * 0.0075)
            nrm.append(d)
    ix = []
    for i in range(n):
        j = (i + 1) % n
        for k in range(seg):
            l = (k + 1) % seg
            a, b_, c_, d_ = i * seg + k, j * seg + k, j * seg + l, i * seg + l
            ix += [a, b_, c_, a, c_, d_]
    rep = np.repeat(src, seg)
    del neck
    return dict(
        pos=np.array(pos),
        nrm=np.array(nrm),
        uv=body["uv"][rep],
        jn=body["jn"][rep],
        wt=body["wt"][rep],
        ix=np.array(ix, dtype=np.int64),
    )


def sstep(a, b, x):
    k = np.clip((x - a) / (b - a), 0, 1)
    return k * k * (3 - 2 * k)


# How far each body is brought in from the pack's superhero build toward an
# ordinary person: upper arm, forearm, the torso's width below the armpits
# (the lats), the chest's depth (pecs, or the bust), the back's depth.
SLIM = {
    "m": dict(upper=0.74, fore=0.88, lats=0.84, chest=0.7, back=0.85, cap=0.86),
    "f": dict(upper=0.9, fore=0.94, lats=0.95, chest=0.74, back=0.95, cap=0.95),
}


def loose_chest(skel, b):
    """A top's chest does not bunch when the arms come down: on the front
    and back of the torso the arm's and the collarbone's pull goes to the
    chest bone instead (a shirt hangs from the shoulders, it is not the
    pectoral muscle)."""
    s3 = skel.index("spine_03")
    movers = {skel.index(n) for n in ("upperarm_l", "upperarm_r", "clavicle_l", "clavicle_r")}
    arm_x = abs(joint_pos(skel, "upperarm_l")[0])
    jn, wt = b["jn"].copy(), b["wt"].astype(np.float64).copy()
    pos = b["pos"]
    for v in np.where(b["kind"] == TOP)[0]:
        f = 1.0 - float(sstep(arm_x - 0.11, arm_x - 0.03, abs(pos[v, 0])))
        if f <= 0:
            continue
        w = {}
        for k in range(4):
            if wt[v, k] > 0:
                w[int(jn[v, k])] = w.get(int(jn[v, k]), 0.0) + wt[v, k]
        moved = sum(w[j] * f for j in list(w) if j in movers)
        if moved <= 0:
            continue
        for j in list(w):
            if j in movers:
                w[j] *= 1 - f
        w[s3] = w.get(s3, 0.0) + moved
        best = sorted(w.items(), key=lambda kv: -kv[1])[:4]
        tot = sum(x for _, x in best)
        for k in range(4):
            if k < len(best):
                jn[v, k], wt[v, k] = best[k][0], best[k][1] / tot
            else:
                jn[v, k], wt[v, k] = 0, 0.0
    out = dict(b)
    out["jn"], out["wt"] = jn, wt
    return out


def slim(skel, pos, wkind, border, gw, tag):
    """Bring a top's body in toward an ordinary build. Only the clothed top
    moves (the hands, neck and head are the pack's), and nothing near an
    edge of it, so it still meets the skin at the cuffs and the collar."""
    from scipy.spatial import cKDTree

    k = SLIM[tag]
    out = pos.copy()
    top = (wkind == TOP) & ~border
    edge_pts = pos[(wkind == TOP) & border]
    dist, _ = cKDTree(edge_pts).query(pos)
    fade = sstep(0.0, 0.07, dist) * top
    jp = lambda n: joint_pos(skel, n)
    # The arms, round their own bones.
    for s in ("l", "r"):
        for a, b, f in ((jp("upperarm_" + s), jp("lowerarm_" + s), k["upper"]), (jp("lowerarm_" + s), jp("hand_" + s), k["fore"])):
            d = b - a
            ln = np.linalg.norm(d)
            ax = d / ln
            rel = pos - a
            t = rel @ ax / ln
            radial = rel - np.outer(rel @ ax, ax)
            w = gw["arm"] * (np.sign(pos[:, 0]) == np.sign(a[0])) * (t > -0.15) * (t < 1.1)
            out += radial * ((f - 1.0) * w * fade)[:, None]
    # The shoulders' caps, in toward each shoulder joint.
    for side in ("l", "r"):
        sj = jp("upperarm_" + side)
        rel = pos - sj
        d = np.linalg.norm(rel, axis=1)
        w = (1.0 - sstep(0.06, 0.13, d)) * (np.sign(pos[:, 0]) == np.sign(sj[0])) * fade
        out += rel * ((k["cap"] - 1.0) * w)[:, None]
    # The torso: narrower below the armpits, shallower in front and behind.
    pelvis, neck = jp("pelvis"), jp("neck_01")
    arm_y = jp("upperarm_l")[1]
    wt = gw["torso"] * fade
    y = pos[:, 1]
    cz = np.median(pos[top & (np.abs(pos[:, 0]) < 0.05), 2])
    width = 1.0 - (1.0 - k["lats"]) * sstep(pelvis[1] + 0.12, arm_y - 0.12, y) * (1.0 - sstep(arm_y - 0.06, arm_y + 0.02, y))
    out[:, 0] += pos[:, 0] * (width - 1.0) * wt
    chest_band = sstep(pelvis[1] + 0.2, arm_y - 0.16, y) * (1.0 - sstep(neck[1] - 0.08, neck[1], y))
    front = pos[:, 2] > cz
    depth = np.where(front, 1.0 - (1.0 - k["chest"]) * chest_band, 1.0 - (1.0 - k["back"]) * chest_band)
    out[:, 2] += (pos[:, 2] - cz) * (depth - 1.0) * wt
    return out


def build_body(gl, skel, tag):
    body = mesh_of(gl, {"m": "SuperHero_Male", "f": "Superhero_Female"}[tag])
    wp = skinned(skel, body)
    kind = classify_body(skel, body, wp)
    fk = faces_by_kind(body["ix"], kind)
    b = split_by_face_kind(body, fk)
    b = loose_chest(skel, b)
    wp_s = wp[b["src"]]
    wid = weld(wp_s)
    nw = wid.max() + 1
    # Smooth the clothed parts into cloth: the muscles go, the boundary with
    # the skin and between garments stays where it was.
    welded_kind_sets = {}
    for v in range(len(wid)):
        welded_kind_sets.setdefault(wid[v], set()).add(int(b["kind"][v]))
    adj = adjacency(b["ix"], nw, wid)
    wpos = np.zeros((nw, 3))
    wpos[wid] = wp_s
    border = np.array([len(welded_kind_sets[w]) > 1 for w in range(nw)])
    wkind = np.zeros(nw, dtype=np.int64)
    wkind[wid] = b["kind"]
    # An ordinary build, not the pack's superhero.
    gw_v = group_weights(skel, body)
    gw = {g: np.zeros(nw) for g in gw_v}
    for g in gw_v:
        gw[g][wid] = gw_v[g][b["src"]]
    wpos = slim(skel, wpos, wkind, border, gw, tag)
    # A hem is a straight line, not the zigzag of the triangles it crosses:
    # every vertex on the edge between two garments, or a garment and the
    # skin, goes onto the line that edge should follow.
    snapped = wpos.copy()
    neck = joint_pos(skel, "neck_01")
    sets = [welded_kind_sets[w] for w in range(nw)]
    waist_v = [w for w in range(nw) if sets[w] >= {TOP, LEGS}]
    ankle_v = [w for w in range(nw) if sets[w] >= {LEGS, SHOES}]
    wrist_v = [w for w in range(nw) if sets[w] >= {TOP, SKIN} and abs(wpos[w, 0]) > 0.3]
    neck_v = [w for w in range(nw) if sets[w] >= {TOP, SKIN} and abs(wpos[w, 0]) <= 0.3]
    if waist_v:
        snapped[waist_v, 1] = np.median(wpos[waist_v, 1])
    if ankle_v:
        snapped[ankle_v, 1] = np.median(wpos[ankle_v, 1])
    if wrist_v:
        ax = np.median(np.abs(wpos[wrist_v, 0]))
        snapped[wrist_v, 0] = np.sign(wpos[wrist_v, 0]) * ax
    if neck_v:
        zz = np.clip((wpos[neck_v, 2] - neck[2]) / 0.08, 0, 1)
        snapped[neck_v, 1] = np.median(wpos[neck_v, 1] + 0.028 * zz) - 0.028 * zz
    wpos = snapped
    out_pos = wpos.copy()
    for k, iters in ((TOP, 90), (LEGS, 24), (SHOES, 40)):
        mv = (wkind == k) & ~border
        sm = taubin(wpos, adj, mv, iters)
        out_pos[mv] = sm[mv]
    # The skin keeps its shape, but follows the snapped edge.
    sk_w = (wkind == SKIN) & ~border
    out_pos[sk_w] = wpos[sk_w]
    # Cloth hangs off a limb rather than following every muscle: round each
    # sleeve and trouser leg out toward the widest it is nearby.
    out_pos = loosen(skel, out_pos, wkind, border)
    out_pos = drape(skel, out_pos, wkind, border, slope=0.22)
    # A coat hangs straighter still: the chest, and the shoulder blades, fall
    # nearly straight down.
    coat_pos = drape(skel, out_pos, wkind, border, slope=0.12, most=0.07, amount=1.0)
    for k, iters in ((TOP, 14), (LEGS, 6)):
        mv = (wkind == k) & ~border
        sm = taubin(out_pos, adj, mv, iters)
        out_pos[mv] = sm[mv]
    new_pos = out_pos[wid]
    nrm = vertex_normals(new_pos, b["ix"], wid)
    # Keep the pack's own normals on the skin, which are smoother than ours.
    sk = b["kind"] == SKIN
    nrm[sk] = b["nrm"][sk]
    # How far each clothed vertex is from the edge of its garment, along the
    # surface: cuffs and collars sit close, the rest stands off the body.
    edge = np.zeros(len(wid))
    for k in (TOP, LEGS, SHOES):
        sel_w = np.where(wkind == k)[0]
        srcs = np.where((wkind == k) & border)[0]
        if len(srcs) == 0:
            continue
        rows, cols = adj.nonzero()
        d = np.linalg.norm(out_pos[rows] - out_pos[cols], axis=1)
        g = coo_matrix((d, (rows, cols)), shape=(nw, nw)).tocsr()
        dist = dijkstra(g, indices=srcs, min_only=True, limit=0.2)
        dist = np.where(np.isfinite(dist), dist, 0.2)
        for v in np.where(b["kind"] == k)[0]:
            edge[v] = dist[wid[v]]
    flags = np.zeros(len(wid), dtype=np.int64)
    p = new_pos
    neck = joint_pos(skel, "neck_01")
    pelvis = joint_pos(skel, "pelvis")
    spine2 = joint_pos(skel, "spine_02")
    spine1 = joint_pos(skel, "spine_01")
    front = nrm[:, 2] > 0.35
    top = b["kind"] == TOP
    flags[(b["kind"] == SHOES) & (p[:, 1] < 0.022)] |= F_SOLE
    # A front pocket low on the belly.
    belly = (p[:, 1] > pelvis[1] + 0.05) & (p[:, 1] < spine1[1] + 0.06) & (np.abs(p[:, 0]) < 0.12)
    flags[top & front & belly] |= F_POCKET
    # Down the middle of the front: a zip or a row of buttons.
    flags[top & (p[:, 2] > 0) & (np.abs(p[:, 0]) < 0.012) & (p[:, 1] < neck[1])] |= F_FRONT
    # The collar: the top near the neck.
    flags[top & (p[:, 1] > spine2[1] + 0.12) & (np.abs(p[:, 0]) < 0.11)] |= F_COLLAR
    # The hem and the cuffs: near an edge of the garment.
    flags[(top | (b["kind"] == LEGS)) & (edge < 0.035)] |= F_HEM
    flags[top & (p[:, 1] < pelvis[1] + 0.22) & (np.abs(p[:, 0]) < 0.3)] |= F_WAIST
    # A little shade into the folds: concave places (armpits, the crotch,
    # behind the knees) from how far each vertex sits inside its ring.
    deg = np.asarray(adj.sum(1)).reshape(-1)
    lap = (adj @ out_pos) / np.maximum(deg, 1)[:, None] - out_pos
    conc_w = np.zeros(nw)
    np.add.at(conc_w, wid, np.einsum("va,va->v", lap[wid], nrm))
    cnt = np.zeros(nw)
    np.add.at(cnt, wid, 1)
    conc_w /= np.maximum(cnt, 1)
    # Spread over a hand's width: a fold stays, a muscle's groove fades.
    for _ in range(8):
        conc_w = 0.5 * conc_w + 0.5 * (adj @ conc_w) / np.maximum(deg, 1)
    shade = np.clip(1.0 - conc_w[wid] * 40.0, 0.7, 1.0)
    # The coat's extra stand-off, along each vertex's normal, smoothed.
    coat_w = np.einsum("va,va->v", (coat_pos - out_pos)[wid], nrm)
    cw = np.zeros(nw)
    np.add.at(cw, wid, np.clip(coat_w, 0, None))
    cw /= np.maximum(cnt, 1)
    for _ in range(6):
        cw = np.where(wkind == TOP, 0.5 * cw + 0.5 * (adj @ cw) / np.maximum(deg, 1), 0.0)
    cw[border] = 0.0
    coat = np.where(b["kind"] == TOP, cw[wid], 0.0)
    tube = collar_tube(skel, b, wid, wkind, sets, out_pos)
    if tube is not None:
        nt = len(tube["pos"])
        base = len(new_pos)
        new_pos = np.concatenate([new_pos, tube["pos"]])
        nrm = np.concatenate([nrm, tube["nrm"]])
        b = dict(b)
        b["uv"] = np.concatenate([b["uv"], tube["uv"]])
        b["jn"] = np.concatenate([b["jn"], tube["jn"]])
        b["wt"] = np.concatenate([b["wt"], tube["wt"]])
        tix = (tube["ix"] + base).reshape(-1, 3)
        # Wind the band the way the body is wound (outward, seen from out).
        f0 = b["ix"][0]
        bn = np.cross(new_pos[f0[1]] - new_pos[f0[0]], new_pos[f0[2]] - new_pos[f0[0]])
        body_out = np.sign(bn @ nrm[f0].mean(0))
        t0 = tix[0]
        tn = np.cross(new_pos[t0[1]] - new_pos[t0[0]], new_pos[t0[2]] - new_pos[t0[0]])
        if np.sign(tn @ nrm[t0].mean(0)) != body_out:
            tix = tix[:, [0, 2, 1]]
        b["ix"] = np.concatenate([b["ix"], tix])
        b["kind"] = np.concatenate([b["kind"], np.full(nt, TOP)])
        edge = np.concatenate([edge, np.zeros(nt)])
        flags = np.concatenate([flags, np.full(nt, F_COLLAR | F_HEM | F_BAND)])
        shade = np.concatenate([shade, np.full(nt, 0.92)])
        coat = np.concatenate([coat, np.zeros(nt)])
    return dict(
        pos=new_pos,
        nrm=nrm,
        uv=b["uv"],
        jn=b["jn"],
        wt=b["wt"],
        ix=b["ix"],
        kind=b["kind"],
        edge=edge,
        flags=flags,
        shade=shade,
        coat=coat,
    )


def simple_mesh(m, kind):
    out = dict(m)
    out["kind"] = np.full(len(m["pos"]), kind)
    out["edge"] = np.ones(len(m["pos"]))
    out["flags"] = np.zeros(len(m["pos"]), dtype=np.int64)
    out["shade"] = np.ones(len(m["pos"]))
    return out


def remap_joints(m, src_names, dst_names):
    lut = np.array([dst_names.index(n) for n in src_names])
    m = dict(m)
    m["jn"] = lut[m["jn"]]
    return m


# ---- hair, rigged to the head -----------------------------------------------------

# (file, name in the game, which rig it was made on: 0 male, 1 female)
HAIRS = [
    ("Hair_SimpleParted", "parted", 0),
    ("Hair_Buzzed", "buzzed", 0),
    ("Hair_BuzzedFemale", "buzzed_f", 1),
    ("Hair_Long", "long", 1),
    ("Hair_Buns", "buns", 1),
    ("Hair_Beard", "beard", 0),
]


def head_local(skel, m, wp=None):
    """Positions and normals in the head bone's own space."""
    h = skel.index("Head")
    g = skel.glob[h]
    inv = np.linalg.inv(g)
    if wp is None:
        wp = skinned(skel, m)
    p = (inv[:3, :3] @ wp.T).T + inv[:3, 3]
    n = (inv[:3, :3] @ m["nrm"].T).T
    return p, n


def cranium_box(skel, body):
    """The top of the head (above the eyes), in head space: where hair sits."""
    p, _ = head_local(skel, body)
    gw = group_weights(skel, body)
    sel = gw["head"] > 0.95
    q = p[sel]
    # Head space: find "up" as the axis along which the head is tallest.
    lo, hi = q.min(0), q.max(0)
    return lo, hi, q


def fit_matrix(src, dst):
    """Affine (3x4) taking a cranium box onto another: hair made for one head
    sits on the other."""
    (slo, shi, _), (dlo, dhi, _) = src, dst
    s = (dhi - slo * 0 - dlo) / np.maximum(shi - slo, 1e-6)
    # Uniform enough: average the two widest axes so the hair does not squash.
    k = np.sort(s)[1:].mean()
    sc = np.array([k, k, k])
    c_s = 0.5 * (slo + shi)
    c_d = 0.5 * (dlo + dhi)
    # Keep the crown where the crown is: align the top along the up axis.
    m = np.zeros((3, 4))
    m[:3, :3] = np.diag(sc)
    m[:, 3] = c_d - sc * c_s
    return m


# ---- anchors: places on a body the game hangs things from -------------------------

ANCHORS = [
    "eye_l",
    "eye_r",
    "crown",
    "brow",
    "ear_l",
    "ear_r",
    "nose",
    "chin",
    "nape",
    "chest",
    "belly",
    "grip_r",
    "grip_l",
    "band",
    "up",
    "fwd",
    "band_size",
]


def anchors(skel, body, eyes):
    """Each anchor: (joint, position in that joint's space)."""
    h = skel.index("Head")
    hp, _ = head_local(skel, body)
    ep, _ = head_local(skel, eyes)
    gw = group_weights(skel, body)
    head = gw["head"] > 0.9
    q = hp[head]
    wp = skinned(skel, body)
    world_eyes = skinned(skel, eyes)
    left = world_eyes[:, 0] > 0
    # Head space axes, from the world: which way is up and forward.
    ginv = np.linalg.inv(skel.glob[h])
    up = ginv[:3, :3] @ np.array([0, 1, 0.0])
    fw = ginv[:3, :3] @ np.array([0, 0, 1.0])
    rt = ginv[:3, :3] @ np.array([1, 0, 0.0])
    e_l = ep[left].mean(0)
    e_r = ep[~left].mean(0)
    eye_h = 0.5 * (e_l + e_r)
    crown = q[np.argmax(q @ up)]
    front = q[np.argmax(q @ fw - 3 * np.abs((q - eye_h) @ up - 0.03))]
    ear_l = q[np.argmax(q @ rt - 3 * np.abs((q - eye_h) @ up) - 3 * np.abs((q - eye_h) @ fw + 0.02))]
    ear_r = q[np.argmin(q @ rt + 3 * np.abs((q - eye_h) @ up) + 3 * np.abs((q - eye_h) @ fw + 0.02))]
    nose = q[np.argmax(q @ fw - 4 * np.abs((q - eye_h) @ rt))]
    chin = q[np.argmin(q @ up + 3 * np.abs(q @ rt) - 1.0 * (q @ fw))]
    # Where a hat's band goes round the head, a little above the brows,
    # measured on the head itself: its centre and its half width, half
    # depth, and how far the crown is above it.
    hw = wp[gw["head"] > 0.5]
    band_y = (skel.glob[h][:3, :3] @ front + skel.glob[h][:3, 3])[1] + 0.018
    ring = hw[np.abs(hw[:, 1] - band_y) < 0.008]
    cx = 0.5 * (ring[:, 0].min() + ring[:, 0].max())
    cz = 0.5 * (ring[:, 2].min() + ring[:, 2].max())
    band_w = np.array([cx, band_y, cz])
    size = np.array([
        0.5 * (ring[:, 0].max() - ring[:, 0].min()),
        0.5 * (ring[:, 2].max() - ring[:, 2].min()),
        hw[:, 1].max() - band_y,
    ])
    centre = ginv[:3, :3] @ band_w + ginv[:3, 3]

    def local(jn, world_pt):
        g = np.linalg.inv(skel.glob[skel.index(jn)])
        return g[:3, :3] @ world_pt + g[:3, 3]

    def front_of(jn, y):
        sel = (np.abs(wp[:, 1] - y) < 0.02) & (np.abs(wp[:, 0]) < 0.03)
        pts = wp[sel]
        return pts[np.argmax(pts[:, 2])]

    def back_of(y):
        sel = (np.abs(wp[:, 1] - y) < 0.015) & (np.abs(wp[:, 0]) < 0.03)
        pts = wp[sel]
        return pts[np.argmin(pts[:, 2])]

    s3 = joint_pos(skel, "spine_03")
    s1 = joint_pos(skel, "spine_01")
    nk = joint_pos(skel, "neck_01")
    out = {
        "eye_l": ("Head", e_l),
        "eye_r": ("Head", e_r),
        "crown": ("Head", crown),
        "brow": ("Head", front),
        "ear_l": ("Head", ear_l),
        "ear_r": ("Head", ear_r),
        "nose": ("Head", nose),
        "chin": ("Head", chin),
        "band": ("Head", centre),
        # Directions in head space (the game reads these as directions).
        "up": ("Head", up),
        "fwd": ("Head", fw),
        # Not a place: the band's half width, half depth and crown height.
        "band_size": ("Head", size),
        "nape": ("neck_01", local("neck_01", back_of(nk[1] - 0.01))),
        "chest": ("spine_03", local("spine_03", front_of("spine_03", s3[1] + 0.05))),
        "belly": ("spine_01", local("spine_01", front_of("spine_01", s1[1]))),
    }
    for s in ("r", "l"):
        hand = joint_pos(skel, "hand_" + s)
        mid = joint_pos(skel, "middle_01_" + s)
        out["grip_" + s] = ("hand_" + s, local("hand_" + s, hand + (mid - hand) * 0.75 + np.array([0, -0.025, 0.0])))
    return [(skel.index(out[a][0]), out[a][1]) for a in ANCHORS]


# ---- textures ---------------------------------------------------------------------


def uv_mask(size, meshes):
    """Texels any of these triangles cover, a little grown."""
    from PIL import ImageDraw, ImageFilter

    im = Image.new("L", (size, size), 0)
    d = ImageDraw.Draw(im)
    for uv, ix in meshes:
        for f in ix:
            pts = [(float(uv[v, 0]) * size, float(uv[v, 1]) * size) for v in f]
            d.polygon(pts, fill=255)
    im = im.filter(ImageFilter.MaxFilter(9))
    return np.asarray(im) > 0


def palettise(img, mask=None, fill=None, colours=256):
    a = np.asarray(img.convert("RGB")).copy()
    if mask is not None:
        a[~mask] = fill
    im = Image.fromarray(a).quantize(colours, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.FLOYDSTEINBERG)
    pal = np.array(im.getpalette()[: colours * 3], dtype=np.uint8)
    pal = np.pad(pal, (0, colours * 3 - len(pal)))
    return pal, np.asarray(im, dtype=np.uint8)


def mean_colour(img, uv):
    a = np.asarray(img.convert("RGB")).astype(np.float64) / 255.0
    h, w = a.shape[:2]
    x = np.clip((uv[:, 0] * w).astype(int), 0, w - 1)
    y = np.clip((uv[:, 1] * h).astype(int), 0, h - 1)
    return a[y, x].mean(0)


# ---- clips ------------------------------------------------------------------------

CLIPS = [
    ("Idle_Loop", "idle", True),
    ("Idle_Torch_Loop", "torch", True),
    ("Walk_Loop", "walk", True),
    ("Jog_Fwd_Loop", "jog", True),
    ("Sprint_Loop", "sprint", True),
    ("Crouch_Idle_Loop", "crouch", True),
    ("Crouch_Fwd_Loop", "crouch_walk", True),
    ("Hit_Chest", "hit", False),
    ("Death01", "death", False),
]
FPS = 30.0


def sample_channel(times, values, t, path):
    if t <= times[0]:
        return values[0]
    if t >= times[-1]:
        return values[-1]
    i = np.searchsorted(times, t) - 1
    k = (t - times[i]) / max(times[i + 1] - times[i], 1e-9)
    a, b = values[i], values[i + 1]
    if path == "rotation":
        if np.dot(a, b) < 0:
            b = -b
        q = a * (1 - k) + b * k
        return q / np.linalg.norm(q)
    return a * (1 - k) + b * k


def clips(gl, skel):
    names = skel.names
    node_to_j = {n: i for i, n in enumerate(skel.nodes)}
    out = []
    by_name = {a["name"]: a for a in gl.g["animations"]}
    for src, name, loop in CLIPS:
        a = by_name[src]
        ch = {}
        dur = 0.0
        for c in a["channels"]:
            j = node_to_j.get(c["target"]["node"])
            if j is None:
                continue
            s = a["samplers"][c["sampler"]]
            tt = gl.acc(s["input"]).reshape(-1).astype(np.float64)
            vv = gl.acc(s["output"]).astype(np.float64)
            ch[(j, c["target"]["path"])] = (tt, vv)
            dur = max(dur, tt[-1])
        n = max(2, int(round(dur * FPS)) + (0 if loop else 1))
        rots = np.zeros((n, len(names), 4))
        trans = np.zeros((n, len(names), 3))
        for f in range(n):
            t = f / FPS
            for j in range(len(names)):
                r = ch.get((j, "rotation"))
                rots[f, j] = sample_channel(*r, t, "rotation") if r else skel.rest[j][1]
                tr = ch.get((j, "translation"))
                trans[f, j] = sample_channel(*tr, t, "translation") if tr else skel.rest[j][0]
        if name == "torch":
            # The pack holds the torch in the left hand; Hush's people hold it
            # in the right (where the light is drawn from). Mirror the whole
            # clip: left and right swap, and on this rig a mirrored local
            # rotation is (x, -y, -z, w).
            mi = [names.index(n[:-2] + ("_r" if n.endswith("_l") else "_l")) if n[-2:] in ("_l", "_r") else j for j, n in enumerate(names)]
            rots = rots[:, mi] * np.array([1, -1, -1, 1])
            trans = trans[:, mi] * np.array([-1, 1, 1])
        # One hemisphere frame to frame, so blending never takes the long way.
        for f in range(1, n):
            flip = np.einsum("jq,jq->j", rots[f], rots[f - 1]) < 0
            rots[f, flip] *= -1
        # When the left foot is furthest forward, as a share of the loop.
        fl, pv = skel.index("foot_l"), skel.index("pelvis")
        fwd = []
        for f in range(n):
            g = skel.globals(list(rots[f]), list(trans[f]))
            fwd.append(g[fl][2, 3] - g[pv][2, 3])
        lead = float(np.argmax(fwd)) / n
        # How far one loop carries you over the ground: the foot that is
        # lowest stands, and the ground goes back under it.
        stride = 0.0
        if loop:
            balls = [skel.index("ball_l"), skel.index("ball_r")]
            ys, zs = [], []
            for f in range(n):
                g = skel.globals(list(rots[f]), list(trans[f]))
                ys.append([g[b][1, 3] for b in balls])
                zs.append([g[b][2, 3] for b in balls])
            ys, zs = np.array(ys), np.array(zs)
            st = np.argmin(ys, 1)
            v = [-(zs[(f + 1) % n, st[f]] - zs[(f - 1) % n, st[f]]) * FPS / 2 for f in range(n)]
            stride = max(0.0, float(np.median(v))) * n / FPS
        out.append(dict(name=name, rots=rots, pelvis=trans[:, pv], fps=FPS, loop=loop, lead=lead, stride=stride, dur=n / FPS))
    # A loose hand: the clips hold fists, so the game lays this over them
    # (except the hand that grips the torch). Between the pack's flat hand
    # and the idle's fist, a third of the way.
    idle = out[0]
    hand = np.array([skel.rest[j][1] for j in range(len(names))], dtype=np.float64)
    for j, nm in enumerate(names):
        if nm.split("_")[0] in ("index", "middle", "ring", "pinky", "thumb"):
            q = idle["rots"][0, j].copy()
            if q @ hand[j] < 0:
                q = -q
            m = hand[j] * 0.65 + q * 0.35
            hand[j] = m / np.linalg.norm(m)
    rest_t = np.array([skel.rest[j][0] for j in range(len(names))])
    out.append(dict(name="hands", rots=np.stack([hand, hand]), pelvis=np.stack([rest_t[skel.index("pelvis")]] * 2), fps=FPS, loop=False, lead=0.0, stride=0.0, dur=2 / FPS))
    return out


# ---- writing ----------------------------------------------------------------------


class W:
    def __init__(self):
        self.b = bytearray()

    def u8(self, v):
        self.b += struct.pack("<B", int(v))

    def i8(self, v):
        self.b += struct.pack("<b", int(v))

    def u16(self, v):
        self.b += struct.pack("<H", int(v))

    def u32(self, v):
        self.b += struct.pack("<I", int(v))

    def f32(self, *v):
        for x in v:
            self.b += struct.pack("<f", float(x))

    def name(self, s):
        e = s.encode()
        self.u8(len(e))
        self.b += e

    def raw(self, b):
        self.b += bytes(b)

    def pad4(self):
        while len(self.b) % 4:
            self.b += b"\0"


def write_mesh(w, nm, body, rigid, m):
    pos = m["pos"]
    lo = pos.min(0)
    sc = np.maximum(pos.max(0) - lo, 1e-6) / 65535.0
    q = np.round((pos - lo) / sc).astype(np.int64)
    uv = m["uv"]
    ulo = uv.min(0)
    usc = np.maximum(uv.max(0) - ulo, 1e-6) / 65535.0
    uq = np.round((uv - ulo) / usc).astype(np.int64)
    n = m["nrm"] / np.maximum(np.linalg.norm(m["nrm"], axis=1, keepdims=True), 1e-9)
    nq = np.clip(np.round(n * 127), -127, 127).astype(np.int64)
    wt = m["wt"] / np.maximum(m["wt"].sum(1, keepdims=True), 1e-9)
    wq = np.floor(wt * 255 + 0.5).astype(np.int64)
    # Make each four sum to exactly 255, the error on the biggest.
    big = np.argmax(wq, 1)
    wq[np.arange(len(wq)), big] += 255 - wq.sum(1)
    jn = m["jn"]
    edge = np.clip(np.round(m["edge"] / 0.1 * 255), 0, 255).astype(np.int64)
    shade = np.clip(np.round(m["shade"] * 255), 0, 255).astype(np.int64)
    w.name(nm)
    w.u8(body)
    w.u8(rigid)
    w.u32(len(pos))
    w.u32(m["ix"].size)
    w.f32(*lo)
    w.f32(*sc)
    w.f32(*ulo)
    w.f32(*usc)
    rec = np.zeros((len(pos), 26), dtype=np.uint8)
    rec[:, 0:6] = np.ascontiguousarray(q.astype("<u2")).view(np.uint8).reshape(-1, 6)
    rec[:, 6:9] = np.ascontiguousarray(nq.astype(np.int8)).view(np.uint8)
    rec[:, 9] = m["kind"]
    rec[:, 10:14] = np.ascontiguousarray(uq.astype("<u2")).view(np.uint8).reshape(-1, 4)
    rec[:, 14] = edge
    rec[:, 15] = m["flags"]
    rec[:, 16] = shade
    # How much further a coat stands off than a jumper, in 0.4 mm steps
    # (read as the normal's fourth part).
    rec[:, 17] = np.clip(np.round(m.get("coat", np.zeros(len(pos))) / 0.05 * 127), 0, 127).astype(np.int64)
    rec[:, 18:22] = jn
    rec[:, 22:26] = wq
    w.raw(rec.tobytes())
    if m["ix"].max() > 65535:
        raise ValueError(nm + ": too many vertices for 16-bit indices")
    w.raw(m["ix"].astype("<u2").tobytes())
    w.pad4()


def main(ubc, ual, out_dir):
    base = os.path.join(ubc, "Base Characters", "Godot - UE")
    hair_dir = os.path.join(ubc, "Hairstyles", "Rigged to Head Bone", "glTF (Godot -Unreal)")
    tex_dir = os.path.join(ubc, "Base Characters", "Textures")
    files = {"m": "Superhero_Male_FullBody.gltf", "f": "Superhero_Female_FullBody.gltf"}
    gls = {k: Gltf(os.path.join(base, f)) for k, f in files.items()}
    sks = {k: Skeleton(g) for k, g in gls.items()}
    names = sks["m"].names
    assert sks["f"].names == names
    for k, s in sks.items():
        err = np.abs(np.linalg.inv(s.glob) - s.ibm).max()
        assert err < 1e-4, f"{k}: bind pose is not the rest pose ({err})"

    bodies = {}
    meshes = []  # (name, body, rigid source rig or 255, mesh)
    for bi, k in enumerate(("m", "f")):
        b = build_body(gls[k], sks[k], k)
        bodies[k] = b
        meshes.append((f"body_{k}", bi, 255, b))
        brows_node = "Eyebrows"
        eyes = mesh_of(gls[k], "Eyes")
        brows = mesh_of(gls[k], brows_node)
        meshes.append((f"eyes_{k}", bi, 255, simple_mesh(eyes, EYES)))
        meshes.append((f"brows_{k}", bi, 255, simple_mesh(brows, BROWS)))
    raw_bodies = {k: mesh_of(gls[k], {"m": "SuperHero_Male", "f": "Superhero_Female"}[k]) for k in ("m", "f")}
    boxes = {k: cranium_box(sks[k], raw_bodies[k]) for k in ("m", "f")}
    rig_tag = ["m", "f"]
    for fn, nm, rig in HAIRS:
        g = Gltf(os.path.join(hair_dir, fn + ".gltf"))
        sk = Skeleton(g)
        m = mesh_of(g, g.nodes[[i for i, n in enumerate(g.nodes) if "mesh" in n][0]]["name"])
        m = remap_joints(m, sk.names, names)
        hw = (m["jn"] == names.index("Head")) * m["wt"]
        if hw.sum(1).min() < 0.99:
            print(f"  {fn}: not all on the head bone ({hw.sum(1).min():.3f})")
        p, n = head_local(sk, m)
        hm = simple_mesh(dict(m, pos=p, nrm=n), HAIR)
        meshes.append((f"hair_{nm}", 255, rig, hm))

    # Textures: the two skins (only what shows: head, neck, hands), the two
    # hair cards, the eye.
    textures = []
    skin_mean = {}
    for k, f in (("m", "T_Superhero_Male_Dark.png"), ("f", "T_Superhero_Female_Dark_BaseColor.png")):
        img = Image.open(os.path.join(tex_dir, f)).convert("RGB").resize((512, 512), Image.Resampling.LANCZOS)
        b = bodies[k]
        sk_tris = b["ix"][b["kind"][b["ix"][:, 0]] == SKIN]
        mask = uv_mask(512, [(b["uv"], sk_tris)])
        uv_s = b["uv"][b["kind"] == SKIN]
        mc = mean_colour(img, uv_s)
        skin_mean[k] = mc
        textures.append(palettise(img, mask, (mc * 255).astype(np.uint8)))
    hair_mean = []
    for f in ("T_Hair_1_BaseColor.png", "T_Hair_2_BaseColor.png"):
        img = Image.open(os.path.join(tex_dir, f)).convert("RGB").resize((256, 256), Image.Resampling.LANCZOS)
        hair_mean.append(np.asarray(img).reshape(-1, 3).mean(0) / 255.0)
        textures.append(palettise(img))
    img = Image.open(os.path.join(tex_dir, "T_Eye_Brown.png")).convert("RGB").resize((128, 128), Image.Resampling.LANCZOS)
    textures.append(palettise(img))

    cl = clips(Gltf(ual), Skeleton(Gltf(ual)))
    ual_sk = Skeleton(Gltf(ual))

    w = W()
    w.raw(b"HSHP")
    w.u32(VERSION)
    w.u16(len(names))
    for p in sks["m"].parent:
        w.i8(p)
    w.pad4()
    pv = names.index("pelvis")
    w.f32(*ual_sk.rest[pv][0])
    w.u8(2)
    w.pad4()
    for k in ("m", "f"):
        s = sks[k]
        for t, r, _ in s.rest:
            w.f32(*t)
            w.f32(*r)
        for m in s.ibm:
            w.f32(*m[:3, :].reshape(-1))
        w.f32(*skin_mean[k])
        for src in ("m", "f"):
            w.f32(*fit_matrix(boxes[src], boxes[k]).reshape(-1))
        an = anchors(s, raw_bodies[k], mesh_of(gls[k], "Eyes"))
        w.u8(len(an))
        w.pad4()
        for j, p in an:
            w.u8(j)
            w.pad4()
            w.f32(*p)
    w.f32(*hair_mean[0])
    w.f32(*hair_mean[1])
    # Meshes.
    w.u8(len(meshes))
    w.pad4()
    for nm, body, rigid, m in meshes:
        write_mesh(w, nm, body, rigid, m)
    # Clips.
    w.u8(len(cl))
    w.pad4()
    for c in cl:
        w.name(c["name"])
        n = len(c["rots"])
        w.u16(n)
        w.u8(1 if c["loop"] else 0)
        w.pad4()
        w.f32(c["fps"], c["lead"], c["stride"])
        for f in range(n):
            w.f32(*c["pelvis"][f])
        for j in range(len(names)):
            q = c["rots"][:, j]
            const = np.abs(q - q[0]).max() < 2e-4
            w.u8(1 if const else 0)
            w.pad4()
            qs = q[:1] if const else q
            w.raw(np.clip(np.round(qs * 32767), -32767, 32767).astype("<i2").tobytes())
    # Textures.
    w.u8(len(textures))
    w.pad4()
    for pal, ix in textures:
        h, wd = ix.shape
        w.u16(wd)
        w.u16(h)
        w.raw(pal.tobytes())
        w.raw(ix.tobytes())
        w.pad4()

    os.makedirs(out_dir, exist_ok=True)
    path = os.path.join(out_dir, "people.bin")
    open(path, "wb").write(w.b)
    print(f"{path}: {len(w.b)} bytes, {len(zlib.compress(bytes(w.b), 6))} deflated")
    for nm, body, rigid, m in meshes:
        print(f"  {nm}: {len(m['pos'])} vertices, {len(m['ix'])} triangles")
    for c in cl:
        print(f"  clip {c['name']}: {len(c['rots'])} frames, {c['dur']:.2f} s, left foot leads at {c['lead']:.2f}, {c['stride']:.2f} m a loop")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__ or "people.py <ubc dir> <ual glb> <out dir>")
    main(*sys.argv[1:])
