"""Make notes-desktop.krate: notes-0.1.0.krate with its pinned design
changed from 320x220 to 920x680, a desktop layout a phone shows at 42%.

The two f32 constants handed to canvas2d set-design-size are rewritten in
place (same length, so every section size stays right), and the archive is
written back with each entry's own name, order and compression. Run from
this folder:  python3 make-notes-desktop.py
"""
import struct
import zipfile

SRC, OUT = "notes-0.1.0.krate", "notes-desktop.krate"
F32 = 0x43  # the f32.const opcode


def const(v):
    return bytes([F32]) + struct.pack("<f", v)


with zipfile.ZipFile(SRC) as src, zipfile.ZipFile(OUT, "w") as out:
    for info in src.infolist():
        data = src.read(info)
        if info.filename == "code.wasm":
            pinned = const(320.0) + const(220.0)
            assert data.count(pinned) == 1, "expected one 320x220 design call"
            data = data.replace(pinned, const(920.0) + const(680.0))
        out.writestr(info, data, compress_type=info.compress_type)
