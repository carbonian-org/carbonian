#!/usr/bin/env python3
"""carbonian_vrfig: figures to Carbonian's VR home (carbonian-vr-home), as panels that show through where they are clear.

While the home runs (`carbonian-ctl vr home on`) it listens on $XDG_RUNTIME_DIR/carbonian-vr-figures.sock; a
figure sent there becomes a panel beside the others, the plot floating. A 3D plot stays live: dragging it with the
mouse turns it, the wheel zooms, the right button closes it; a small process of its own (this file, --fig3d) keeps
the figure and draws each new view.

    carbonian-vr-figure FILE.png [--key auto|none|#rrggbb] [--title TEXT]   a picture (R, Julia, anything)
    carbonian-vr-figure --fig3d FILE.fig3d                                  a 3D matplotlib figure, live
    python3 -c 'import carbonian_vrfig as v; v.show(fig)'                   from matplotlib (carbonian_mplsixel does it)
    python3 -c 'import carbonian_vrfig as v; v.model(fig)'                  a 3D figure as an object in the space
    python3 -c 'import carbonian_vrfig as v; v.view3d(fig)'                 the same in a window on the desktop (no headset)

--key: the colour that becomes clear (auto: the picture's corners when they agree, as a plot's background does).
CARBONIAN_VR_FIGURES=no keeps figures out of the home. The protocol is in carbonian/devtools/vr-home/src/figures.rs.
Stdlib + numpy (+ matplotlib for figures, PIL for pictures).
"""
import os
import pickle
import socket
import struct
import subprocess
import sys
import tempfile

import numpy as np

MAGIC = b"CVRF"
WIDTH = 1600            # a figure's width in the home, pixels (about 0.95 m at the main panel's density)
TURN_WIDTH = 1200       # a live 3D plot's, smaller: each turn is drawn again


def sock_path():
    return os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "carbonian-vr-figures.sock")


def home_on():
    """True when the VR home takes figures now (and CARBONIAN_VR_FIGURES is not "no")."""
    if os.environ.get("CARBONIAN_VR_FIGURES") == "no" or not os.path.exists(sock_path()):
        return False
    try:
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.settimeout(0.2)
        s.connect(sock_path())
        s.close()
        return True
    except OSError:
        return False


def frame(rgba, title="", turnable=False):
    """The bytes of one frame: rgba is an (h, w, 4) uint8 array, straight alpha, top row first."""
    rgba = np.ascontiguousarray(rgba, dtype=np.uint8)
    h, w = rgba.shape[:2]
    t = title.encode()[:1024]
    return MAGIC + struct.pack("<5I", 1, w, h, 1 if turnable else 0, len(t)) + t + rgba.tobytes()


def send(rgba, title="", turnable=False, keep=False):
    """One frame to the home; keep: the connection is returned open (a live figure), else closed."""
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.connect(sock_path())
    s.sendall(frame(rgba, title, turnable))
    if keep:
        return s
    s.close()
    return None


LIGHT = (0.88, 0.89, 0.93, 1.0)    # dark text and lines become this: the home is dark behind a clear figure


def _dark(c):
    import matplotlib.colors as mc
    try:
        r, g, b, a = mc.to_rgba(c)
    except ValueError:
        return False
    return a > 0 and 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.35


def _clear_backgrounds(fig):
    """The figure's background clear and the axes' faint, so the plot is what shows; dark text, spines, ticks and
    axis lines made light (they would vanish against the home's dark), a legend's frame dark and see-through.
    Returns how to put it all back: (setter, value) pairs."""
    from matplotlib.text import Text
    saved = [(fig.patch.set_facecolor, fig.patch.get_facecolor())]
    fig.patch.set_alpha(0.0)
    for t in fig.findobj(Text):
        if _dark(t.get_color()):
            saved.append((t.set_color, t.get_color()))
            t.set_color(LIGHT)
    for ax in fig.axes:
        saved.append((ax.patch.set_facecolor, ax.patch.get_facecolor()))
        c = ax.patch.get_facecolor()
        ax.patch.set_facecolor((c[0], c[1], c[2], 0.25))
        for sp in ax.spines.values():
            if _dark(sp.get_edgecolor()):
                saved.append((sp.set_edgecolor, sp.get_edgecolor()))
                sp.set_edgecolor(LIGHT)
        for axis in (getattr(ax, "xaxis", None), getattr(ax, "yaxis", None), getattr(ax, "zaxis", None)):
            if axis is None:
                continue
            p = getattr(axis, "pane", None)
            if p is not None:
                saved.append((p.set_facecolor, p.get_facecolor()))
                pc = p.get_facecolor()
                p.set_facecolor((pc[0], pc[1], pc[2], 0.15))
            line = getattr(axis, "line", None)      # a 3D axis's own line
            if line is not None and _dark(line.get_color()):
                saved.append((line.set_color, line.get_color()))
                line.set_color(LIGHT)
            for tl in axis.get_ticklines():
                if _dark(tl.get_color()):
                    saved.append((tl.set_color, tl.get_color()))
                    tl.set_color(LIGHT)
        leg = ax.get_legend()
        if leg is not None:
            fr = leg.get_frame()
            saved.append((fr.set_facecolor, fr.get_facecolor()))
            saved.append((fr.set_edgecolor, fr.get_edgecolor()))
            fr.set_facecolor((0.10, 0.10, 0.14, 0.55))
            fr.set_edgecolor((0.88, 0.89, 0.93, 0.35))
    return saved


def _restore(saved):
    for setter, value in saved:
        setter(value)


def render(fig, width=WIDTH):
    """A matplotlib figure drawn with Agg at `width` pixels, its backgrounds clear: (h, w, 4) RGBA."""
    from matplotlib.backends.backend_agg import FigureCanvasAgg
    canvas = FigureCanvasAgg(fig)
    dpi0 = fig.dpi
    saved = _clear_backgrounds(fig)
    try:
        fig.set_dpi(width / fig.get_size_inches()[0])
        canvas.draw()
        return np.array(canvas.buffer_rgba())     # Agg keeps straight alpha
    finally:
        fig.set_dpi(dpi0)
        _restore(saved)


def is_3d(fig):
    return any(getattr(ax, "name", "") == "3d" for ax in fig.axes)


def title_of(fig):
    t = fig._suptitle.get_text() if getattr(fig, "_suptitle", None) is not None else ""
    if not t:
        t = next((ax.get_title() for ax in fig.axes if ax.get_title()), "")
    return t


def show(fig):
    """A matplotlib figure to the home: a picture, or a 3D plot handed to a process that keeps it live."""
    if is_3d(fig):
        d = os.path.join(os.environ.get("XDG_RUNTIME_DIR", tempfile.gettempdir()), "carbonian-vr")
        os.makedirs(d, mode=0o700, exist_ok=True)
        fd, path = tempfile.mkstemp(suffix=".fig3d", dir=d)
        with os.fdopen(fd, "wb") as fh:
            pickle.dump(fig, fh)
        # its own session, nothing of ours held open (a caller waiting for our output is not kept waiting); its
        # errors in the runtime directory
        with open(os.path.join(d, "live.log"), "ab") as log:
            subprocess.Popen([sys.executable, os.path.abspath(__file__), "--fig3d", path, "--remove"],
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=log, start_new_session=True,
                             close_fds=True)
    else:
        send(render(fig), title_of(fig))


def keyed(rgb, key):
    """A picture with the colour `key` made clear, softly (an antialiased edge keeps part of its alpha)."""
    d = np.abs(rgb.astype(np.int16) - np.array(key, np.int16)).max(axis=2)
    alpha = np.clip((d - 6) * 255 // 40, 0, 255).astype(np.uint8)    # within 6 of the key: clear; 46 away: solid
    return np.dstack([rgb, alpha])


def picture(path, key="auto", title=None):
    """A picture file to the home, its background clear (key)."""
    from PIL import Image
    img = Image.open(path).convert("RGBA")
    rgba = np.array(img)
    if key != "none" and rgba[:, :, 3].min() == 255:      # an opaque picture: its background goes
        rgb = rgba[:, :, :3]
        if key == "auto":
            corners = [tuple(rgb[0, 0]), tuple(rgb[0, -1]), tuple(rgb[-1, 0]), tuple(rgb[-1, -1])]
            k = corners[0] if all(np.abs(np.array(c, int) - np.array(corners[0], int)).max() < 8 for c in corners) else None
        else:
            k = tuple(int(key.lstrip("#")[i:i + 2], 16) for i in (0, 2, 4))
        if k is not None:
            rgba = keyed(rgb, k)
    if rgba.shape[1] > 2 * WIDTH:            # very large pictures halved: the headset has fewer pixels per degree
        rgba = rgba[::2, ::2]
    send(rgba, title if title is not None else os.path.splitext(os.path.basename(path))[0])


def live(path, remove=False):
    """Keeps a pickled 3D figure live in the home: each turn, zoom or reset from the home is drawn and sent back."""
    import matplotlib
    matplotlib.use("Agg")
    with open(path, "rb") as fh:
        fig = pickle.load(fh)
    if remove:
        os.unlink(path)
    axes = [a for a in fig.axes if getattr(a, "name", "") == "3d"]
    elev0, azim0 = axes[0].elev, axes[0].azim
    aspects = [tuple(a.get_box_aspect()) for a in axes]
    elev, azim, zoom = elev0, azim0, 1.0
    title = title_of(fig)

    def draw():
        for a, asp in zip(axes, aspects):
            a.view_init(elev=elev, azim=azim)
            a.set_box_aspect(asp, zoom=zoom)
        return render(fig, TURN_WIDTH)

    s = send(draw(), title, turnable=True, keep=True)
    buf = b""
    while True:
        if len(buf) < 16:
            chunk = s.recv(4096)
            if not chunk:
                return                              # the home went
            buf += chunk
        changed = False
        while len(buf) >= 16:                       # every command waiting
            kind, a, b, _ = struct.unpack("<4i", buf[:16])
            buf = buf[16:]
            if kind == 1:
                azim = (azim + a / 100.0 + 180.0) % 360.0 - 180.0
                elev = max(-90.0, min(90.0, elev + b / 100.0))
                changed = True
            elif kind == 2:
                zoom = max(0.3, min(4.0, zoom * a / 1000.0))
                changed = True
            elif kind == 3:
                elev, azim, zoom = elev0, azim0, 1.0
                changed = True
            elif kind == 4:
                return                              # its panel closed
        if not changed:
            continue
        s.setblocking(False)                        # what came meanwhile joins this drawing (one per batch)
        try:
            while True:
                more = s.recv(4096)
                if not more:
                    return
                buf += more
        except BlockingIOError:
            pass
        s.setblocking(True)
        if len(buf) >= 16:
            continue                                # more turns: apply them first, then draw once
        s.sendall(frame(draw(), title, turnable=True))


def main(argv):
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__.strip())
        return 0
    if not home_on():
        print("carbonian-vr-figure: the VR home is not on (carbonian-ctl vr home on)", file=sys.stderr)
        return 1
    if argv[0] == "--fig3d":
        live(argv[1], remove="--remove" in argv)
        return 0
    key, title, files = "auto", None, []
    i = 0
    while i < len(argv):
        if argv[i] == "--key":
            key, i = argv[i + 1], i + 2
        elif argv[i] == "--title":
            title, i = argv[i + 1], i + 2
        else:
            files.append(argv[i])
            i += 1
    for f in files:
        picture(f, key, title)
    return 0


def _earclip(poly):
    """A simple polygon (its points in 3D, in order) as triangles: ears cut off one by one (a twisted or
    degenerate rest: a fan)."""
    pts = np.asarray(poly, float)
    if len(pts) < 3:
        return []
    nrm = np.zeros(3)
    for i in range(len(pts)):                     # Newell's normal: the polygon's plane and its turning
        a, b = pts[i], pts[(i + 1) % len(pts)]
        nrm += np.cross(a, b)
    if np.linalg.norm(nrm) < 1e-12:
        return []
    idx = list(range(len(pts)))
    out = []
    guard = 0
    while len(idx) > 3 and guard < 4 * len(pts) * len(pts):
        guard += 1
        n = len(idx)
        cut = False
        for k in range(n):
            i0, i1, i2 = idx[k - 1], idx[k], idx[(k + 1) % n]
            a, b, c = pts[i0], pts[i1], pts[i2]
            if np.dot(np.cross(b - a, c - b), nrm) <= 0:
                continue                           # a reflex corner: not an ear
            inside = False
            for j in idx:
                if j in (i0, i1, i2):
                    continue
                p = pts[j]
                if (np.dot(np.cross(b - a, p - a), nrm) >= 0 and np.dot(np.cross(c - b, p - b), nrm) >= 0
                        and np.dot(np.cross(a - c, p - c), nrm) >= 0):
                    inside = True
                    break
            if not inside:
                out.append(np.array([a, b, c]))
                idx.pop(k)
                cut = True
                break
        if not cut:
            break
    for k in range(1, len(idx) - 1):
        out.append(np.array([pts[idx[0]], pts[idx[k]], pts[idx[k + 1]]]))
    return out


def _mesh_of(fig):
    """A 3D figure's scene as triangles with colours, in a box about its middle (its axes' box shape kept), the
    plot's z up: (vertices (N,3), colours (N,3) 0..255, triangles (M,3)). Surfaces and polygons as they are, lines
    (wireframes, plots) as thin square tubes, 3D scatter points as small diamonds, the axes' box as faint edges."""
    import matplotlib.colors as mc
    from mpl_toolkits.mplot3d import art3d
    fig.canvas.draw()                                  # the 3D collections keep their points from a draw
    verts, cols, tris = [], [], []

    def add(poly, rgb):
        base = len(verts)
        verts.extend(poly)
        cols.extend([rgb] * len(poly))
        for k in range(1, len(poly) - 1):
            tris.append((base, base + k, base + k + 1))

    axes3 = [ax for ax in fig.axes if hasattr(ax, "get_zlim")]
    for n_ax, ax in enumerate(axes3):
        # several 3D axes in one figure: side by side, as the figure has them
        shift = np.array([(n_ax - (len(axes3) - 1) / 2) * 2.4, 0.0, 0.0])
        lims = np.array([ax.get_xlim(), ax.get_ylim(), ax.get_zlim()], float)
        aspect = np.array(ax.get_box_aspect() if ax.get_box_aspect() is not None else (4, 4, 3), float)
        aspect = aspect / aspect.max()

        def place(p):                                   # data -> the box (-aspect..aspect), z up as y, y away as -z
            p = np.asarray(p, float)
            u = (p - lims[:, 0]) / np.where(lims[:, 1] > lims[:, 0], lims[:, 1] - lims[:, 0], 1) * 2 - 1
            u = u * aspect
            return np.stack([u[..., 0], u[..., 2], -u[..., 1]], axis=-1) + shift

        def tube(a, b, rgb, w=0.006):
            a, b = place(a), place(b)
            d = b - a
            n = np.linalg.norm(d)
            if n < 1e-9:
                return
            d = d / n
            side = np.cross(d, [0, 1, 0] if abs(d[1]) < 0.9 else [1, 0, 0])
            side /= np.linalg.norm(side)
            up = np.cross(side, d)
            c = [side * w + up * w, -side * w + up * w, -side * w - up * w, side * w - up * w]
            for i in range(4):
                add([a + c[i], b + c[i], b + c[(i + 1) % 4], a + c[(i + 1) % 4]], rgb)

        for col in ax.collections:
            if isinstance(col, art3d.Poly3DCollection) and getattr(col, "_vec", None) is not None:
                v = np.asarray(col._vec)[:3].T
                fc = np.asarray(getattr(col, "_facecolor3d", col.get_facecolor()))
                for i, sl in enumerate(col._segslices):
                    poly = v[sl]
                    if len(poly) < 3:
                        continue
                    c = fc[i % len(fc)] if len(fc) else (0.8, 0.8, 0.8, 1)
                    if c[3] < 0.05:
                        continue
                    add(list(place(poly)), tuple(int(x * 255) for x in c[:3]))
            elif getattr(col, "_3dverts_codes", None) is not None:
                # 3D contours: lines (contour3D) as tubes, filled bands (contourf) as polygons, a level a little
                # above the one under it (their holes are the next levels' fills)
                filled = getattr(col, "filled", False)
                fc = np.asarray(col.get_facecolor() if filled else col.get_edgecolor())
                for lv, (pts, codes) in enumerate(col._3dverts_codes):
                    pts = np.asarray(pts, float)
                    if len(pts) < 2:
                        continue
                    c = tuple(int(x * 255) for x in (fc[lv % len(fc)] if len(fc) else (0.8, 0.8, 0.8, 1))[:3])
                    codes = np.asarray(codes) if codes is not None else np.r_[1, np.full(len(pts) - 1, 2)]
                    starts = list(np.flatnonzero(codes == 1)) + [len(pts)]
                    for a0, a1 in zip(starts[:-1], starts[1:]):
                        sub = pts[a0:a1][codes[a0:a1] != 79]
                        if filled and len(sub) >= 3:
                            poly = place(sub)
                            nrm = np.cross(poly[1] - poly[0], poly[2] - poly[0])
                            nrm = nrm / (np.linalg.norm(nrm) or 1)
                            for tri in _earclip(poly):
                                add(list(tri + abs(nrm) * 0.002 * lv), c)
                        elif not filled:
                            for k in range(len(sub) - 1):
                                tube(sub[k], sub[k + 1], c, 0.004)
            elif isinstance(col, art3d.Line3DCollection):
                lc = np.asarray(col.get_color())
                for i, seg in enumerate(getattr(col, "_segments3d", [])):
                    seg = np.asarray(seg)
                    c = tuple(int(x * 255) for x in (lc[i % len(lc)] if len(lc) else (0.8, 0.8, 0.8, 1))[:3])
                    for k in range(len(seg) - 1):
                        tube(seg[k], seg[k + 1], c)
            elif isinstance(col, art3d.Path3DCollection):
                xs, ys, zs = (np.asarray(t, float) for t in col._offsets3d)
                fc = np.asarray(col.get_facecolor())
                r = 0.018
                for i, p in enumerate(place(np.stack([xs, ys, zs], axis=-1))):
                    c = tuple(int(x * 255) for x in (fc[i % len(fc)] if len(fc) else (0.8, 0.8, 0.8, 1))[:3])
                    o = [p + d for d in (np.array([r, 0, 0]), np.array([0, 0, -r]), np.array([-r, 0, 0]), np.array([0, 0, r]))]
                    top, bot = p + [0, r, 0], p - [0, r, 0]   # up is y in the home
                    for k in range(4):
                        add([o[k], o[(k + 1) % 4], top], c)
                        add([o[(k + 1) % 4], o[k], bot], c)
        for patch in ax.patches:                        # ax.bar(..., zs=, zdir=) and other 2D shapes put in 3D
            seg = getattr(patch, "_segment3d", None)
            if seg is None or len(seg) < 3:
                continue
            c = tuple(int(x * 255) for x in mc.to_rgb(patch.get_facecolor()))
            for tri in _earclip(place(np.asarray(seg, float))):
                add(list(tri), c)
        for line in ax.lines:                           # ax.plot(x, y, z): its points as tubes
            xs, ys, zs = (np.asarray(t, float) for t in getattr(line, "_verts3d", ([], [], [])))
            c = tuple(int(x * 255) for x in mc.to_rgb(line.get_color()))
            for k in range(len(xs) - 1):
                tube((xs[k], ys[k], zs[k]), (xs[k + 1], ys[k + 1], zs[k + 1]), c)
        # the axes' box: its twelve edges, faint, in the palette's text colour
        edge = tuple(int(x * 255) for x in mc.to_rgb(ax.xaxis.label.get_color()))
        edge = tuple(int(e * 0.45) for e in edge)
        corners = [(x, y, z) for x in lims[0] for y in lims[1] for z in lims[2]]
        for i in range(8):
            for j in range(i + 1, 8):
                if sum(corners[i][k] != corners[j][k] for k in range(3)) == 1:
                    tube(corners[i], corners[j], edge, 0.003)
    return np.array(verts, float).reshape(-1, 3), np.array(cols, np.uint8).reshape(-1, 3), np.array(tris, int).reshape(-1, 3)


def model(fig, path=None, view=True):
    """A 3D figure as a model in the home (not a picture: an object in the space, lit, to walk round, hold, turn):
    written as PLY (vertex colours) and, while the home runs, shown there (carbonian-ctl vr home view). Its path."""
    v, c, t = _mesh_of(fig)
    if len(t) == 0:
        raise ValueError("no 3D surfaces, lines or points in the figure")
    if path is None:
        d = os.path.join(os.environ.get("XDG_RUNTIME_DIR") or tempfile.gettempdir(), "carbonian-vr")
        os.makedirs(d, exist_ok=True)
        path = tempfile.mkstemp(prefix="figure-", suffix=".ply", dir=d)[1]
    with open(path, "wb") as f:
        f.write(("ply\nformat binary_little_endian 1.0\nelement vertex %d\nproperty float x\nproperty float y\n"
                 "property float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\n"
                 "element face %d\nproperty list uchar int vertex_indices\nend_header\n" % (len(v), len(t))).encode())
        vt = np.zeros(len(v), dtype=[("p", "<f4", 3), ("c", "u1", 3)])
        vt["p"], vt["c"] = v, c
        f.write(vt.tobytes())
        ft = np.zeros(len(t), dtype=[("n", "u1"), ("i", "<i4", 3)])
        ft["n"], ft["i"] = 3, t
        f.write(ft.tobytes())
    if view and home_on():
        subprocess.run(["carbonian-ctl", "vr", "home", "view", path], stdout=subprocess.DEVNULL, check=False)
    return path


def view3d(fig, path=None):
    """A 3D figure as a solid on the desktop, in a window of its own (carbonian-view3d: the VR home's renderer, no
    headset): drag turns it, the wheel zooms, the right button moves it, a spins, r resets, p a picture, q closes.
    The PLY's path."""
    path = model(fig, path, view=False)
    subprocess.Popen(["carbonian-view3d", path], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    return path


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
