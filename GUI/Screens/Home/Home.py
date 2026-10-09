#!/usr/bin/env python3
"""
Pen Plotter Studio
------------------
SVG -> G-code for GRBL pen plotters, with an interactive bed preview.

Requirements: pip install PyQt5 numpy pyserial svgpathtools
"""
import json
import math
import os
import sys
import time
from dataclasses import dataclass

import numpy as np
import serial
import serial.tools.list_ports
from svgpathtools import Line, svg2paths

from PyQt5.QtCore import QRectF, QSettings, Qt, QThread, QTimer, pyqtSignal
from PyQt5.QtGui import (
    QBrush, QColor, QFont, QFontDatabase, QKeySequence, QPainter,
    QPainterPath, QPalette, QPen,
)
from PyQt5.QtWidgets import (
    QAction, QApplication, QCheckBox, QComboBox, QDoubleSpinBox, QFileDialog,
    QFormLayout, QFrame, QGraphicsEllipseItem, QGraphicsLineItem,
    QGraphicsPathItem, QGraphicsRectItem, QGraphicsScene,
    QGraphicsSimpleTextItem, QGraphicsView, QGridLayout, QHBoxLayout, QLabel,
    QLineEdit, QMainWindow, QMessageBox, QPlainTextEdit, QProgressBar,
    QPushButton, QScrollArea, QSizePolicy, QSlider, QSpinBox, QSplitter,
    QToolButton, QVBoxLayout, QWidget,
)


# ==========================================================
# 1. CUSTOM UI CONTROLS & THEME
# ==========================================================
class Theme:
    BG = "#1b1d21"
    PANEL = "#22252a"
    RAISED = "#2b2f36"
    INPUT = "#17191d"
    BORDER = "#363a42"
    TEXT = "#d9dce2"
    MUTED = "#8b919b"
    ACCENT = "#4c8bf5"
    OK = "#4cb782"
    WARN = "#e0a43b"
    ERR = "#e5534b"

    CANVAS = "#131417"
    BED = "#1f2227"
    GRID_MINOR = "#292d34"
    GRID_MAJOR = "#363b45"
    INK = "#e9ebef"
    INK_FILL = "#8f98a8"


STYLESHEET = f"""
QToolTip {{ background: {Theme.RAISED}; color: {Theme.TEXT}; border: 1px solid {Theme.BORDER}; padding: 4px; }}
QWidget#sidebar {{ background: {Theme.BG}; }}
QFrame#card {{ background: {Theme.PANEL}; border: 1px solid {Theme.BORDER}; border-radius: 6px; }}
QFrame#toolbar {{ background: {Theme.PANEL}; border-bottom: 1px solid {Theme.BORDER}; }}
QFrame#footer {{ background: {Theme.PANEL}; border-top: 1px solid {Theme.BORDER}; }}
QToolButton#sectionHeader {{
    border: none; border-bottom: 1px solid {Theme.BORDER};
    padding: 9px 4px; text-align: left; font-weight: 600; color: {Theme.TEXT};
}}
QToolButton#sectionHeader:hover {{ color: #ffffff; }}
QLabel#muted {{ color: {Theme.MUTED}; }}
QLabel#caption {{ color: {Theme.MUTED}; font-size: 10px; }}
QLabel#statValue {{ font-size: 14px; font-weight: 600; }}
QLabel#title {{ font-weight: 600; }}
QPushButton {{
    background: {Theme.RAISED}; border: 1px solid {Theme.BORDER};
    border-radius: 4px; padding: 5px 12px; color: {Theme.TEXT};
}}
QPushButton:hover {{ background: #343942; }}
QPushButton:pressed {{ background: #262a30; }}
QPushButton:disabled {{ color: #5d636d; background: #24272c; }}
QPushButton#primary {{ background: {Theme.ACCENT}; border: 1px solid {Theme.ACCENT}; color: #ffffff; font-weight: 600; }}
QPushButton#primary:hover {{ background: #6399f7; }}
QPushButton#primary:disabled {{ background: #2f4a7a; border-color: #2f4a7a; color: #8fa3c4; }}
QPushButton#danger {{ background: #4a2a2a; border-color: #6b3636; }}
QPushButton#danger:hover {{ background: #5a3232; }}
QPushButton#seg {{ padding: 5px 0px; min-width: 0px; }}
QPushButton#seg:checked {{ background: {Theme.ACCENT}; border-color: {Theme.ACCENT}; color: #ffffff; font-weight: 600; }}
QSplitter::handle {{ background: {Theme.BORDER}; }}
QPlainTextEdit {{ background: {Theme.INPUT}; border: 1px solid {Theme.BORDER}; border-radius: 4px; }}
QProgressBar {{ background: {Theme.INPUT}; border: 1px solid {Theme.BORDER}; border-radius: 3px; height: 8px; text-align: center; }}
QProgressBar::chunk {{ background: {Theme.ACCENT}; border-radius: 2px; }}
QScrollBar:vertical {{ background: transparent; width: 10px; margin: 0; }}
QScrollBar::handle:vertical {{ background: #3a3f48; border-radius: 4px; min-height: 28px; }}
QScrollBar::handle:vertical:hover {{ background: #4b515c; }}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{ height: 0; }}
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical {{ background: none; }}
QScrollBar:horizontal {{ background: transparent; height: 10px; margin: 0; }}
QScrollBar::handle:horizontal {{ background: #3a3f48; border-radius: 4px; min-width: 28px; }}
QScrollBar::add-line:horizontal, QScrollBar::sub-line:horizontal {{ width: 0; }}
QScrollBar::add-page:horizontal, QScrollBar::sub-page:horizontal {{ background: none; }}
"""


class NoScrollDoubleSpinBox(QDoubleSpinBox):
    """Custom DoubleSpinBox that prevents accidental changes when scrolling sidebar."""
    def wheelEvent(self, event):
        if self.hasFocus():
            super().wheelEvent(event)
        else:
            event.ignore()


class NoScrollSpinBox(QSpinBox):
    """Custom SpinBox that prevents accidental changes when scrolling sidebar."""
    def wheelEvent(self, event):
        if self.hasFocus():
            super().wheelEvent(event)
        else:
            event.ignore()


class Section(QWidget):
    """Collapsible UI Section widget."""
    def __init__(self, title, expanded=True):
        super().__init__()
        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.setSpacing(0)
        self.header = QToolButton()
        self.header.setObjectName("sectionHeader")
        self.header.setText(title)
        self.header.setCheckable(True)
        self.header.setChecked(expanded)
        self.header.setToolButtonStyle(Qt.ToolButtonTextBesideIcon)
        self.header.setArrowType(Qt.DownArrow if expanded else Qt.RightArrow)
        self.header.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)
        self.header.toggled.connect(self._toggle)
        self.body = QWidget()
        self.form = QFormLayout(self.body)
        self.form.setContentsMargins(4, 12, 4, 14)
        self.form.setHorizontalSpacing(10)
        self.form.setVerticalSpacing(9)
        self.form.setFieldGrowthPolicy(QFormLayout.AllNonFixedFieldsGrow)
        self.form.setLabelAlignment(Qt.AlignLeft | Qt.AlignVCenter)
        self.body.setVisible(expanded)
        outer.addWidget(self.header)
        outer.addWidget(self.body)

    def _toggle(self, on):
        self.header.setArrowType(Qt.DownArrow if on else Qt.RightArrow)
        self.body.setVisible(on)

    def row(self, label, field=None):
        if field is None:
            self.form.addRow(label)
        else:
            self.form.addRow(label, field)


def apply_dark_theme(app):
    app.setStyle("Fusion")
    pal = QPalette()
    c = QColor
    roles = {
        QPalette.Window: Theme.BG,
        QPalette.WindowText: Theme.TEXT,
        QPalette.Base: Theme.INPUT,
        QPalette.AlternateBase: Theme.PANEL,
        QPalette.ToolTipBase: Theme.RAISED,
        QPalette.ToolTipText: Theme.TEXT,
        QPalette.Text: Theme.TEXT,
        QPalette.Button: Theme.RAISED,
        QPalette.ButtonText: Theme.TEXT,
        QPalette.BrightText: "#ffffff",
        QPalette.Highlight: Theme.ACCENT,
        QPalette.HighlightedText: "#ffffff",
        QPalette.Link: Theme.ACCENT,
    }
    for role, col in roles.items():
        pal.setColor(role, c(col))
    if hasattr(QPalette, "PlaceholderText"):
        pal.setColor(QPalette.PlaceholderText, c(Theme.MUTED))
    for role in (QPalette.Text, QPalette.ButtonText, QPalette.WindowText):
        pal.setColor(QPalette.Disabled, role, c("#5d636d"))
    app.setPalette(pal)
    app.setStyleSheet(STYLESHEET)


def hbox(*widgets, spacing=6):
    lay = QHBoxLayout()
    lay.setContentsMargins(0, 0, 0, 0)
    lay.setSpacing(spacing)
    for w in widgets:
        lay.addWidget(w, 1)
    return lay


def dspin(lo, hi, val, step=1.0, dec=1, suffix=""):
    s = NoScrollDoubleSpinBox()
    s.setRange(lo, hi)
    s.setDecimals(dec)
    s.setSingleStep(step)
    s.setValue(val)
    s.setKeyboardTracking(False)
    if suffix:
        s.setSuffix(suffix)
    return s


def muted(text):
    lbl = QLabel(text)
    lbl.setObjectName("muted")
    lbl.setWordWrap(True)
    return lbl


def quiet(widget, value):
    widget.blockSignals(True)
    widget.setValue(value)
    widget.blockSignals(False)


# ==========================================================
# 2. SETTINGS PERSISTENCE MANAGER
# ==========================================================
class SettingsManager:
    """Handles loading and saving user configuration parameters to disk."""
    def __init__(self, app_name="PenPlotterStudio"):
        self.settings = QSettings("PenPlotterStudio", app_name)

    def save(self, key, value):
        self.settings.setValue(key, value)

    def load(self, key, default=None, type_cast=None):
        val = self.settings.value(key, default)
        if val is None:
            return default
        if type_cast is bool:
            return str(val).lower() in ("true", "1")
        if type_cast:
            try:
                return type_cast(val)
            except Exception:
                return default
        return val


# ==========================================================
# 3. VECTOR & GEOMETRY CALCULATIONS ENGINE
# ==========================================================
PAPER_SIZES = {
    "A6": (105.0, 148.0),
    "A5": (148.0, 210.0),
    "A4": (210.0, 297.0),
    "A3": (297.0, 420.0),
}
EMPTY_HATCH = np.zeros((0, 2, 2))


class GeometryEngine:
    """Core mathematical algorithms for vector processing, Hatching, and stroke pathing."""

    @staticmethod
    def rdp(points, eps):
        """Iterative, numpy-assisted Ramer-Douglas-Peucker simplification."""
        n = len(points)
        if n < 3:
            return points
        keep = np.zeros(n, dtype=bool)
        keep[0] = keep[-1] = True
        stack = [(0, n - 1)]
        while stack:
            s, e = stack.pop()
            if e <= s + 1:
                continue
            seg = points[s + 1:e]
            a, b = points[s], points[e]
            dx, dy = b[0] - a[0], b[1] - a[1]
            length = math.hypot(dx, dy)
            if length == 0.0:
                dist = np.hypot(seg[:, 0] - a[0], seg[:, 1] - a[1])
            else:
                dist = np.abs(dx * (seg[:, 1] - a[1]) - dy * (seg[:, 0] - a[0])) / length
            i = int(np.argmax(dist))
            if dist[i] > eps:
                mid = s + 1 + i
                keep[mid] = True
                stack.append((s, mid))
                stack.append((mid, e))
        return points[keep]

    @staticmethod
    def sample_segment(seg, n):
        if isinstance(seg, Line):
            return np.array([seg.start, seg.end], dtype=complex)
        ts = np.linspace(0.0, 1.0, n)
        try:
            pts = np.asarray(seg.point(ts), dtype=complex)
            if pts.shape != ts.shape:
                raise ValueError
        except Exception:
            pts = np.array([seg.point(float(t)) for t in ts], dtype=complex)
        return pts

    @staticmethod
    def hatch_segments(local, starts, lens, closed, spacing, angle_deg, max_lines=3500):
        """Vectorised even-odd scanline fill. Returns (H, 2, 2) segments in scan order."""
        if len(local) == 0 or not closed.any():
            return EMPTY_HATCH
        n = len(local)
        nxt = np.arange(n) + 1
        nxt[starts + lens - 1] = starts
        mask = np.repeat(closed, lens)
        p1 = local[mask]
        p2 = local[nxt][mask]

        th = math.radians(-angle_deg)
        c, s = math.cos(th), math.sin(th)

        def rot(p):
            return np.column_stack((p[:, 0] * c - p[:, 1] * s, p[:, 0] * s + p[:, 1] * c))

        a, b = rot(p1), rot(p2)
        y1, y2 = a[:, 1], b[:, 1]
        ymin, ymax = min(y1.min(), y2.min()), max(y1.max(), y2.max())
        span = ymax - ymin
        if span < 1e-6:
            return EMPTY_HATCH

        step = max(spacing, 1e-3)
        count = int(math.ceil(span / step))
        if count > max_lines:
            count = max_lines
            step = span / count
        y0 = ymin + step / 2.0

        lo, hi = np.minimum(y1, y2), np.maximum(y1, y2)
        k0 = np.clip(np.ceil((lo - y0) / step), 0, count).astype(np.int64)
        k1 = np.clip(np.ceil((hi - y0) / step), 0, count).astype(np.int64)
        cnt = k1 - k0
        sel = np.nonzero(cnt > 0)[0]
        if sel.size == 0:
            return EMPTY_HATCH
        cnt, k0 = cnt[sel], k0[sel]
        total = int(cnt.sum())
        edge = np.repeat(sel, cnt)
        offs = np.cumsum(cnt) - cnt
        ks = np.repeat(k0, cnt) + (np.arange(total) - np.repeat(offs, cnt))
        ya, yb = y1[edge], y2[edge]
        xa, xb = a[edge, 0], b[edge, 0]
        yk = y0 + ks * step
        xs = xa + (yk - ya) * (xb - xa) / (yb - ya)

        order = np.lexsort((xs, ks))
        ks, xs = ks[order], xs[order]
        first = np.searchsorted(ks, ks, side="left")
        pos = np.arange(total) - first
        idx = np.nonzero((pos % 2 == 0) & (np.arange(total) < total - 1))[0]
        idx = idx[ks[idx + 1] == ks[idx]]
        if idx.size == 0:
            return EMPTY_HATCH

        xs0, xs1 = xs[idx], xs[idx + 1]
        yy = y0 + ks[idx] * step
        keep = (xs1 - xs0) > 0.05
        xs0, xs1, yy = xs0[keep], xs1[keep], yy[keep]
        if xs0.size == 0:
            return EMPTY_HATCH

        cb, sb = math.cos(math.radians(angle_deg)), math.sin(math.radians(angle_deg))
        segs = np.empty((xs0.size, 2, 2))
        segs[:, 0, 0] = xs0 * cb - yy * sb
        segs[:, 0, 1] = xs0 * sb + yy * cb
        segs[:, 1, 0] = xs1 * cb - yy * sb
        segs[:, 1, 1] = xs1 * sb + yy * cb
        return segs

    @staticmethod
    def link_hatch(segs, max_gap):
        if len(segs) == 0:
            return []
        rows = segs.reshape(-1, 4).tolist()
        strokes = []
        x0, y0, x1, y1 = rows[0]
        cur = [(x0, y0), (x1, y1)]
        tx, ty = x1, y1
        for ax, ay, bx, by in rows[1:]:
            da = math.hypot(ax - tx, ay - ty)
            db = math.hypot(bx - tx, by - ty)
            if da <= db:
                near, far, d = (ax, ay), (bx, by), da
            else:
                near, far, d = (bx, by), (ax, ay), db
            if d <= max_gap:
                cur.append(near)
                cur.append(far)
                tx, ty = far
            else:
                strokes.append(np.array(cur))
                cur = [(ax, ay), (bx, by)]
                tx, ty = bx, by
        strokes.append(np.array(cur))
        return strokes

    @staticmethod
    def order_strokes(strokes):
        n = len(strokes)
        if n < 2:
            return list(strokes)
        sp = np.array([s[0] for s in strokes])
        ep = np.array([s[-1] for s in strokes])
        remaining = np.ones(n, dtype=bool)
        out = []
        pos = None
        for _ in range(n):
            if pos is None:
                i, rev = int(np.argmin(sp.sum(axis=1))), False
            else:
                ds = np.hypot(sp[:, 0] - pos[0], sp[:, 1] - pos[1])
                de = np.hypot(ep[:, 0] - pos[0], ep[:, 1] - pos[1])
                ds[~remaining] = np.inf
                de[~remaining] = np.inf
                i_s, i_e = int(np.argmin(ds)), int(np.argmin(de))
                if ds[i_s] <= de[i_e]:
                    i, rev = i_s, False
                else:
                    i, rev = i_e, True
            remaining[i] = False
            s = strokes[i][::-1] if rev else strokes[i]
            out.append(s)
            pos = s[-1]
        return out

    @staticmethod
    def path_length(strokes):
        total = 0.0
        for s in strokes:
            d = np.diff(s, axis=0)
            total += float(np.hypot(d[:, 0], d[:, 1]).sum())
        return total


# ==========================================================
# 4. SVG PARSER AND DOCUMENT MODEL
# ==========================================================
class SvgDocument:
    """Parses the SVG once; re-simplifies only when processing options change."""
    QUALITY_SAMPLES = {"High": 16, "Medium": 8, "Low": 4}

    def __init__(self):
        self.paths = []
        self.version = 0
        self._build_key = None
        self.flat = np.zeros((0, 2))
        self.starts = np.zeros(0, dtype=np.int64)
        self.lens = np.zeros(0, dtype=np.int64)
        self.closed = np.zeros(0, dtype=bool)
        self.center = np.zeros(2)

    @property
    def loaded(self):
        return bool(self.paths)

    def load(self, filename):
        paths, _ = svg2paths(filename)
        paths = [p for p in paths if len(p) > 0]
        if not paths:
            raise ValueError("No vector paths were found in this SVG.")
        self.paths = paths
        self._build_key = None
        self.version += 1

    def _samples_for(self, quality):
        for name, n in self.QUALITY_SAMPLES.items():
            if name in quality:
                return n
        total = len(self.paths)
        return 4 if total > 500 else 8 if total > 100 else 16

    def build(self, quality, tip, close_open, skip_bg):
        key = (quality, round(tip, 3), close_open, skip_bg)
        if key == self._build_key:
            return
        n = self._samples_for(quality)

        raw, flags = [], []
        for path in self.paths:
            try:
                subpaths = path.continuous_subpaths()
            except Exception:
                subpaths = [path]
            for sub in subpaths:
                chunks = []
                for seg in sub:
                    pts = GeometryEngine.sample_segment(seg, n)
                    chunks.append(pts if not chunks else pts[1:])
                if not chunks:
                    continue
                z = np.concatenate(chunks)
                raw.append(np.column_stack((z.real, z.imag)))
                try:
                    flags.append(bool(sub.isclosed()))
                except Exception:
                    flags.append(False)
        if not raw:
            raise ValueError("The SVG does not contain any drawable paths.")

        everything = np.vstack(raw)
        span = everything.max(axis=0) - everything.min(axis=0)
        diag = float(np.hypot(span[0], span[1])) or 1.0
        eps = max(tip * 0.2, diag * 0.0002)

        entries = []
        for arr, is_closed in zip(raw, flags):
            simp = GeometryEngine.rdp(arr, eps)
            if len(simp) < 2:
                continue
            ext = np.ptp(simp, axis=0)
            is_bg = bool(ext[0] > span[0] * 0.98 and ext[1] > span[1] * 0.98 and len(simp) <= 10)
            entries.append((simp, len(simp) >= 3 and (is_closed or close_open), is_bg))
        if skip_bg and any(not e[2] for e in entries):
            entries = [e for e in entries if not e[2]]
        if not entries:
            raise ValueError("Nothing left to draw after processing the SVG.")

        polys = [e[0] for e in entries]
        self.lens = np.array([len(p) for p in polys], dtype=np.int64)
        self.starts = np.concatenate(([0], np.cumsum(self.lens)[:-1])).astype(np.int64)
        self.closed = np.array([e[1] for e in entries], dtype=bool)
        self.flat = np.vstack(polys)
        self.center = (self.flat.min(axis=0) + self.flat.max(axis=0)) / 2.0
        self._build_key = key
        self.version += 1

    def transform(self, rotation, mirror_h, mirror_v, sx, sy):
        a = math.radians(rotation)
        ca, sa = math.cos(a), math.sin(a)
        rot = np.array([[ca, -sa], [sa, ca]])
        flip = np.diag([-1.0 if mirror_h else 1.0, 1.0 if mirror_v else -1.0])
        m = np.diag([sx, sy]) @ rot @ flip
        return (self.flat - self.center) @ m.T


# ==========================================================
# 5. DATA STRUCTURES & ENGINE PIPELINE
# ==========================================================
@dataclass
class Params:
    level: int            # 0 outlines only, 1 + hatch, 2 + ordered/linked strokes
    rotation: float
    mirror_h: bool
    mirror_v: bool
    sx: float
    sy: float
    tip: float
    quality: str
    close_open: bool
    skip_bg: bool
    hatch_on: bool
    spacing: float
    hatch_angle: float
    cross: bool
    link: bool


@dataclass
class Geometry:
    outlines: list
    hatch: np.ndarray
    bounds: tuple                 # (minx, miny, maxx, maxy) relative to the pivot
    strokes: list = None
    draw_dist: float = 0.0
    travel_dist: float = 0.0

    def estimate_seconds(self, anchor, feed, travel, dwell):
        if not self.strokes:
            return None
        ax, ay = anchor
        f, l = self.strokes[0][0], self.strokes[-1][-1]
        home = math.hypot(f[0] + ax, f[1] + ay) + math.hypot(l[0] + ax, l[1] + ay)
        return (
            self.draw_dist / max(feed / 60.0, 1.0)
            + (self.travel_dist + home) / max(travel / 60.0, 1.0)
            + dwell * 2.0 * len(self.strokes)
        )


class PlotterEngine:
    """Staged, cached pipeline. Each stage only re-runs when its inputs change."""

    def __init__(self):
        self.doc = SvgDocument()
        self._reset()

    def _reset(self):
        self._lk = None
        self._local = None
        self._outlines = None
        self._bounds = None
        self._hk = None
        self._hatch = EMPTY_HATCH
        self._ok = None
        self._order = None

    @property
    def loaded(self):
        return self.doc.loaded

    def load(self, filename):
        self.doc.load(filename)
        self._reset()

    def extent(self, rotation, mh, mv, sx, sy):
        if len(self.doc.flat) == 0:
            return 0.0, 0.0
        d = np.ptp(self.doc.transform(rotation, mh, mv, sx, sy), axis=0)
        return float(d[0]), float(d[1])

    def compute(self, p):
        doc = self.doc
        doc.build(p.quality, p.tip, p.close_open, p.skip_bg)

        lk = (doc.version, round(p.rotation, 3), p.mirror_h, p.mirror_v, round(p.sx, 6), round(p.sy, 6))
        if lk != self._lk:
            local = doc.transform(p.rotation, p.mirror_h, p.mirror_v, p.sx, p.sy)
            outlines = []
            for s, l, c in zip(doc.starts.tolist(), doc.lens.tolist(), doc.closed.tolist()):
                poly = local[s:s + l]
                if c:
                    poly = np.vstack((poly, poly[:1]))
                outlines.append(poly)
            mn, mx = local.min(axis=0), local.max(axis=0)
            self._local, self._outlines = local, outlines
            self._bounds = (float(mn[0]), float(mn[1]), float(mx[0]), float(mx[1]))
            self._lk = lk
            self._hk = self._ok = None
            self._hatch = EMPTY_HATCH

        geom = Geometry(self._outlines, EMPTY_HATCH, self._bounds)
        hk = None
        if p.hatch_on and p.level >= 1:
            hk = (lk, round(p.spacing, 3), round(p.hatch_angle, 2), p.cross)
            if hk != self._hk:
                h = GeometryEngine.hatch_segments(self._local, doc.starts, doc.lens, doc.closed, p.spacing, p.hatch_angle)
                if p.cross:
                    h2 = GeometryEngine.hatch_segments(self._local, doc.starts, doc.lens, doc.closed, p.spacing, p.hatch_angle + 90.0)
                    if len(h2):
                        h = np.concatenate((h, h2)) if len(h) else h2
                self._hatch, self._hk = h, hk
            geom.hatch = self._hatch

        if p.level >= 2:
            ok = (lk, hk, p.hatch_on, p.link)
            if ok != self._ok:
                hs = []
                if p.hatch_on and len(self._hatch):
                    hs = GeometryEngine.link_hatch(self._hatch, p.spacing * 2.5) if p.link else list(self._hatch)
                strokes = GeometryEngine.order_strokes(list(self._outlines) + hs)
                starts = np.array([s[0] for s in strokes])
                ends = np.array([s[-1] for s in strokes])
                gaps = starts[1:] - ends[:-1]
                travel = float(np.hypot(gaps[:, 0], gaps[:, 1]).sum()) if len(gaps) else 0.0
                self._order = (strokes, GeometryEngine.path_length(strokes), travel)
                self._ok = ok
            geom.strokes, geom.draw_dist, geom.travel_dist = self._order
        return geom


# ==========================================================
# 6. G-CODE UTILITIES & SERIAL STREAMER
# ==========================================================
class GCodeGenerator:
    """Formats and exports geometry into standard G-code commands."""
    @staticmethod
    def fmt_time(seconds):
        seconds = int(seconds)
        h, rem = divmod(seconds, 3600)
        m, s = divmod(rem, 60)
        return f"{h}h {m:02d}m" if h else f"{m}m {s:02d}s"

    @staticmethod
    def build(strokes, anchor, feed, travel, pen_up, pen_down, dwell, est_text):
        ax, ay = anchor
        out = [
            f"; --- Pen Plotter G-Code (estimated time: {est_text}) ---",
            "G21 ; millimetres",
            "G90 ; absolute positioning",
            f"{pen_up} ; pen up",
            "G0 Z5.00 ; lift Z",
            f"G4 P{dwell:.2f}",
            "G0 X0 Y0 F3000 ; start at home",
            "",
        ]
        for i, stroke in enumerate(strokes, 1):
            if len(stroke) < 2:
                continue
            pts = np.round(stroke + np.array([ax, ay]), 2).tolist()
            out.append(f"; --- Path {i} ---")
            out.append(f"G0 X{pts[0][0]:.2f} Y{pts[0][1]:.2f} Z5.00 F{travel}")
            out.append(f"{pen_down} ; pen down")
            out.append("G1 Z0.00 F500")
            out.append(f"G4 P{dwell:.2f}")
            x, y = pts[1]
            out.append(f"G1 X{x:.2f} Y{y:.2f} F{feed}")
            out.extend(f"G1 X{x:.2f} Y{y:.2f}" for x, y in pts[2:])
            out.append("G0 Z5.00")
            out.append(f"{pen_up} ; pen up")
            out.append(f"G4 P{dwell:.2f}")
            out.append("")
        out += [
            "; --- End of job ---",
            "G0 Z5.00",
            pen_up,
            f"G4 P{dwell:.2f}",
            "G0 X0 Y0 F3000 ; return home",
            "M84 ; disable steppers",
        ]
        return "\n".join(out)


class GCodeStreamer(QThread):
    """Asynchronous background worker thread to stream G-code commands over Serial."""
    progress = pyqtSignal(int, int)
    failed = pyqtSignal(str)
    finished_ok = pyqtSignal()

    def __init__(self, ser, lines, parent=None):
        super().__init__(parent)
        self.ser = ser
        self.lines = lines
        self._abort = False

    def abort(self):
        self._abort = True

    def _wait_ack(self, timeout=180.0):
        deadline = time.time() + timeout
        while time.time() < deadline and not self._abort:
            resp = self.ser.readline().decode(errors="ignore").strip()
            if not resp:
                continue
            low = resp.lower()
            if low.startswith("ok"):
                return True, resp
            if low.startswith("error") or low.startswith("alarm"):
                return False, resp
        return False, "timed out waiting for controller" if not self._abort else "stopped"

    def run(self):
        total = len(self.lines)
        try:
            self.ser.write(b"\r\n\r\n")
            time.sleep(0.4)
            self.ser.reset_input_buffer()
            for i, line in enumerate(self.lines, 1):
                if self._abort:
                    self.failed.emit("Streaming stopped by user.")
                    return
                self.ser.write((line + "\n").encode())
                ok, msg = self._wait_ack()
                if not ok:
                    self.failed.emit(f"Line {i} ({line}): {msg}")
                    return
                if i % 10 == 0 or i == total:
                    self.progress.emit(i, total)
            self.finished_ok.emit()
        except Exception as exc:
            self.failed.emit(str(exc))


# ==========================================================
# 7. INTERACTIVE BED GRAPHICS CANVAS
# ==========================================================
class BedView(QGraphicsView):
    """Interactive canvas view for displaying bed, grid, and manipulating vector objects."""
    anchorDragged = pyqtSignal(float, float)
    resizeDragged = pyqtSignal(float, float, float)
    rotationDragged = pyqtSignal(float)
    interactionStarted = pyqtSignal(str)
    interactionEnded = pyqtSignal(str)
    cursorMoved = pyqtSignal(float, float)

    STEM_PX = 30
    KNOB_R = 6
    CORNER_HIT = 9

    def __init__(self):
        super().__init__()
        self.gfx = QGraphicsScene(self)
        self.setScene(self.gfx)
        self.setRenderHints(QPainter.Antialiasing | QPainter.SmoothPixmapTransform)
        self.setViewportUpdateMode(QGraphicsView.SmartViewportUpdate)
        
        # Configure anchor so manual view transforms center properly
        self.setTransformationAnchor(QGraphicsView.AnchorUnderMouse)
        self.setResizeAnchor(QGraphicsView.AnchorViewCenter)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.setFrameShape(QFrame.NoFrame)
        self.setBackgroundBrush(QBrush(QColor(Theme.CANVAS)))
        self.setMouseTracking(True)
        self.viewport().setMouseTracking(True)

        self.bed_w, self.bed_h = 420.0, 297.0
        self.grid_size = 10.0
        self.snap_to_grid = True

        self.anchor = (210.0, 148.5)
        self.bounds = None
        self.rotation = 0.0
        self._auto_fit = True
        self._mode = None
        self._panning = False
        self._last_pan = None
        self._static = []

        self._build_static()
        self._build_artwork_items()
        self._build_overlay()
        self.set_pose(None, None, 0.0, False, "")

    def set_bed_size(self, w, h):
        self.bed_w, self.bed_h = w, h
        self._build_static()
        if self._auto_fit:
            self.fit_bed()

    def set_grid(self, size, snap):
        self.grid_size, self.snap_to_grid = max(1.0, size), snap
        self._build_static()

    def _cosmetic(self, color, width=1.0, style=Qt.SolidLine):
        pen = QPen(QColor(color), width, style)
        pen.setCosmetic(True)
        return pen

    def _build_static(self):
        for it in self._static:
            self.gfx.removeItem(it)
        self._static = []
        m = max(self.bed_w, self.bed_h)
        self.gfx.setSceneRect(-m, -self.bed_h - m, self.bed_w + 2 * m, self.bed_h + 2 * m)

        bed = QGraphicsRectItem(0, -self.bed_h, self.bed_w, self.bed_h)
        bed.setPen(self._cosmetic(Theme.BORDER, 1.5))
        bed.setBrush(QBrush(QColor(Theme.BED)))
        bed.setZValue(0)
        self._static.append(bed)

        step = max(1.0, self.grid_size)
        while self.bed_w / step > 300 or self.bed_h / step > 300:
            step *= 2
        minor, major = QPainterPath(), QPainterPath()
        for i in range(int(self.bed_w / step) + 1):
            p = major if i % 5 == 0 else minor
            p.moveTo(i * step, 0)
            p.lineTo(i * step, -self.bed_h)
        for j in range(int(self.bed_h / step) + 1):
            p = major if j % 5 == 0 else minor
            p.moveTo(0, -j * step)
            p.lineTo(self.bed_w, -j * step)
        for path, col, z in ((minor, Theme.GRID_MINOR, 1), (major, Theme.GRID_MAJOR, 2)):
            item = QGraphicsPathItem(path)
            item.setPen(self._cosmetic(col, 1.0))
            item.setZValue(z)
            self._static.append(item)

        ax_x = QGraphicsLineItem(0, 0, 25, 0)
        ax_x.setPen(self._cosmetic(Theme.ERR, 2.0))
        ax_y = QGraphicsLineItem(0, 0, 0, -25)
        ax_y.setPen(self._cosmetic(Theme.OK, 2.0))
        for it in (ax_x, ax_y):
            it.setZValue(3)
            self._static.append(it)
        for it in self._static:
            self.gfx.addItem(it)

    def _build_artwork_items(self):
        self.hatch_item = QGraphicsPathItem()
        self.hatch_item.setZValue(10)
        self.outline_item = QGraphicsPathItem()
        self.outline_item.setZValue(11)
        self.gfx.addItem(self.hatch_item)
        self.gfx.addItem(self.outline_item)

        self.hint_item = QGraphicsSimpleTextItem("Open an SVG file to begin")
        self.hint_item.setFlag(QGraphicsSimpleTextItem.ItemIgnoresTransformations, True)
        self.hint_item.setBrush(QBrush(QColor(Theme.MUTED)))
        f = QFont()
        f.setPointSize(11)
        self.hint_item.setFont(f)
        self.hint_item.setZValue(5)
        self.gfx.addItem(self.hint_item)
        self._place_hint()

    def _place_hint(self):
        r = self.hint_item.boundingRect()
        px = 1.0 / max(self.transform().m11(), 1e-6)
        self.hint_item.setPos(self.bed_w / 2 - r.width() * px / 2, -self.bed_h / 2 - r.height() * px / 2)

    def _build_overlay(self):
        ignore = QGraphicsRectItem.ItemIgnoresTransformations
        self.sel_rect = QGraphicsRectItem()
        self.sel_rect.setZValue(20)
        self.corner_items = []
        for _ in range(4):
            h = QGraphicsRectItem(-5, -5, 10, 10)
            h.setFlag(ignore, True)
            h.setZValue(22)
            self.gfx.addItem(h)
            self.corner_items.append(h)

        self.rot_group = QGraphicsRectItem()
        self.rot_group.setFlag(ignore, True)
        self.rot_group.setPen(QPen(Qt.NoPen))
        self.rot_group.setZValue(23)
        self.stem = QGraphicsLineItem(0, 0, 0, -self.STEM_PX, self.rot_group)
        r = self.KNOB_R
        self.knob = QGraphicsEllipseItem(-r, -self.STEM_PX - r, 2 * r, 2 * r, self.rot_group)
        self.angle_text = QGraphicsSimpleTextItem("0°", self.rot_group)
        f = QFont()
        f.setPointSize(9)
        f.setBold(True)
        self.angle_text.setFont(f)
        self.angle_text.setPos(r + 7, -self.STEM_PX - 9)

        self.dim_group = QGraphicsRectItem()
        self.dim_group.setFlag(ignore, True)
        self.dim_group.setPen(QPen(Qt.NoPen))
        self.dim_group.setZValue(23)
        self.dim_text = QGraphicsSimpleTextItem("", self.dim_group)
        f2 = QFont()
        f2.setPointSize(9)
        self.dim_text.setFont(f2)

        self.pivot = QGraphicsRectItem()
        self.pivot.setFlag(ignore, True)
        self.pivot.setPen(QPen(Qt.NoPen))
        self.pivot.setZValue(24)
        pen = QPen(QColor(Theme.WARN), 1.5)
        for x0, y0, x1, y1 in ((-9, 0, 9, 0), (0, -9, 0, 9)):
            QGraphicsLineItem(x0, y0, x1, y1, self.pivot).setPen(pen)
        ring = QGraphicsEllipseItem(-4, -4, 8, 8, self.pivot)
        ring.setPen(pen)

        for it in (self.sel_rect, self.rot_group, self.dim_group, self.pivot):
            self.gfx.addItem(it)
        self.overlay_items = [self.sel_rect, self.rot_group, self.dim_group, self.pivot] + self.corner_items

    def set_artwork(self, outlines, hatch):
        op = QPainterPath()
        for poly in outlines:
            pts = poly.tolist()
            op.moveTo(pts[0][0], -pts[0][1])
            for x, y in pts[1:]:
                op.lineTo(x, -y)
        hp = QPainterPath()
        for (x0, y0), (x1, y1) in hatch.tolist():
            hp.moveTo(x0, -y0)
            hp.lineTo(x1, -y1)
        self.outline_item.setPath(op)
        self.hatch_item.setPath(hp)
        self.hint_item.setVisible(False)

    def clear_artwork(self):
        self.outline_item.setPath(QPainterPath())
        self.hatch_item.setPath(QPainterPath())
        self.hint_item.setVisible(True)
        self._place_hint()
        self.set_pose(None, None, 0.0, False, "")

    def set_pose(self, anchor, bounds, rotation, out_of_bounds, dim_text):
        self.bounds = bounds
        self.rotation = rotation
        if anchor is not None:
            self.anchor = anchor
        visible = bounds is not None
        for it in self.overlay_items:
            it.setVisible(visible)
        if not visible:
            return

        col = QColor(Theme.ERR if out_of_bounds else Theme.ACCENT)
        ink = QColor(Theme.ERR if out_of_bounds else Theme.INK)
        fill = QColor("#b86a66" if out_of_bounds else Theme.INK_FILL)
        self.outline_item.setPen(self._cosmetic(ink.name(), 1.4))
        self.hatch_item.setPen(self._cosmetic(fill.name(), 1.0))
        ax, ay = self.anchor
        self.outline_item.setPos(ax, -ay)
        self.hatch_item.setPos(ax, -ay)

        minx, miny, maxx, maxy = bounds
        self.sel_rect.setRect(QRectF(minx, -maxy, maxx - minx, maxy - miny))
        self.sel_rect.setPen(self._cosmetic(col.name(), 1.2, Qt.DashLine))

        corners = [(minx, maxy), (maxx, maxy), (maxx, miny), (minx, miny)]
        for item, (cx, cy) in zip(self.corner_items, corners):
            item.setPos(cx, -cy)
            item.setPen(QPen(col, 1.5))
            item.setBrush(QBrush(QColor("#ffffff")))

        mid = (minx + maxx) / 2.0
        self.rot_group.setPos(mid, -maxy)
        self.stem.setPen(QPen(col, 1.3))
        self.knob.setPen(QPen(QColor("#ffffff"), 1.5))
        self.knob.setBrush(QBrush(col))
        self.angle_text.setBrush(QBrush(col))
        self.angle_text.setText(f"{rotation:g}°")

        self.dim_group.setPos(mid, -miny)
        self.dim_text.setText(dim_text)
        self.dim_text.setBrush(QBrush(col))
        self.dim_text.setPos(-self.dim_text.boundingRect().width() / 2.0, 8)
        self.pivot.setPos(ax, -ay)

    def fit_bed(self):
        m = max(self.bed_w, self.bed_h) * 0.04
        self.fitInView(QRectF(-m, -self.bed_h - m, self.bed_w + 2 * m, self.bed_h + 2 * m), Qt.KeepAspectRatio)
        self._auto_fit = True
        self._place_hint()

    def resizeEvent(self, e):
        super().resizeEvent(e)
        if self._auto_fit:
            self.fit_bed()

    def wheelEvent(self, e):
        """Precise Zoom to Mouse Cursor Position."""
        zoom_in_factor = 1.15
        zoom_out_factor = 1.0 / zoom_in_factor
        factor = zoom_in_factor if e.angleDelta().y() > 0 else zoom_out_factor

        current_scale = self.transform().m11()
        new_scale = current_scale * factor

        if not (0.05 < new_scale < 80):
            return

        self._auto_fit = False

        # Calculate position under mouse cursor in scene coordinates
        target_scene_pos = self.mapToScene(e.pos())

        # Scale canvas view
        self.scale(factor, factor)

        # Re-center view onto cursor
        self.centerOn(target_scene_pos)

        # Delta offset adjustment
        delta_scene_pos = target_scene_pos - self.mapToScene(e.pos())
        self.setTransform(self.transform().translate(delta_scene_pos.x(), delta_scene_pos.y()))
        
        self._place_hint()

    def _px(self):
        return 1.0 / max(self.transform().m11(), 1e-6)

    def _snap(self, v):
        if self.snap_to_grid and self.grid_size > 0:
            return round(v / self.grid_size) * self.grid_size
        return v

    def _bed_pos(self, pos):
        sp = self.mapToScene(pos)
        return sp.x(), -sp.y()

    def hit_test(self, x, y):
        if self.bounds is None:
            return None
        px = self._px()
        minx, miny, maxx, maxy = self.bounds
        kx, ky = (minx + maxx) / 2.0, maxy + self.STEM_PX * px
        if math.hypot(x - kx, y - ky) <= (self.KNOB_R + 5) * px:
            return ("rotate",)
        for idx, (cx, cy) in enumerate([(minx, maxy), (maxx, maxy), (maxx, miny), (minx, miny)]):
            if abs(x - cx) <= self.CORNER_HIT * px and abs(y - cy) <= self.CORNER_HIT * px:
                return ("corner", idx, cx, cy)
        if minx <= x <= maxx and miny <= y <= maxy:
            return ("body",)
        return None

    def mousePressEvent(self, e):
        if e.button() == Qt.LeftButton:
            x, y = self._bed_pos(e.pos())
            ax, ay = self.anchor
            hit = self.hit_test(x, y)
            if hit and hit[0] == "rotate":
                self._mode = "rotate"
                self._rot_mouse0 = math.degrees(math.atan2(y - ay, x - ax))
                self._rot0 = self.rotation
                self.setCursor(Qt.ClosedHandCursor)
            elif hit and hit[0] == "corner":
                self._mode = "resize"
                self._corner_off = (hit[2] - ax, hit[3] - ay)
            else:
                self._mode = "move"
                self._grab = (ax - x, ay - y) if hit else (0.0, 0.0)
            self.interactionStarted.emit(self._mode)
            if self._mode == "move":
                self._move_to(x, y)
            e.accept()
            return
        if e.button() in (Qt.RightButton, Qt.MiddleButton):
            self._panning = True
            self._last_pan = e.pos()
            self._auto_fit = False
            self.setCursor(Qt.ClosedHandCursor)
            e.accept()
            return
        super().mousePressEvent(e)

    def _move_to(self, x, y):
        nx = self._snap(x + self._grab[0])
        ny = self._snap(y + self._grab[1])
        self.anchorDragged.emit(nx, ny)

    def mouseMoveEvent(self, e):
        x, y = self._bed_pos(e.pos())
        self.cursorMoved.emit(x, y)

        if self._panning:
            d = e.pos() - self._last_pan
            self._last_pan = e.pos()
            self.horizontalScrollBar().setValue(self.horizontalScrollBar().value() - d.x())
            self.verticalScrollBar().setValue(self.verticalScrollBar().value() - d.y())
            return

        ax, ay = self.anchor
        if self._mode == "rotate":
            ang = self._rot0 + (math.degrees(math.atan2(y - ay, x - ax)) - self._rot_mouse0)
            ang %= 360.0
            mods = e.modifiers()
            if mods & Qt.AltModifier:
                pass
            elif mods & Qt.ShiftModifier:
                ang = round(ang / 15.0) * 15.0
            else:
                for target in (0, 90, 180, 270, 360):
                    if abs(ang - target) <= 4.0:
                        ang = float(target % 360)
                        break
            self.rotationDragged.emit(round(ang % 360.0, 1))
            return
        if self._mode == "resize":
            cx, cy = self._corner_off
            mx, my = x - ax, y - ay
            rx = abs(mx) / abs(cx) if abs(cx) > 1e-6 else 1.0
            ry = abs(my) / abs(cy) if abs(cy) > 1e-6 else 1.0
            uni = math.hypot(mx, my) / max(math.hypot(cx, cy), 1e-6)
            self.resizeDragged.emit(rx, ry, uni)
            return
        if self._mode == "move":
            self._move_to(x, y)
            return

        hit = self.hit_test(x, y)
        if hit is None:
            self.setCursor(Qt.ArrowCursor)
        elif hit[0] == "rotate":
            self.setCursor(Qt.OpenHandCursor)
        elif hit[0] == "corner":
            self.setCursor(Qt.SizeFDiagCursor if hit[1] in (0, 2) else Qt.SizeBDiagCursor)
        else:
            self.setCursor(Qt.SizeAllCursor)

    def mouseReleaseEvent(self, e):
        if e.button() == Qt.LeftButton and self._mode:
            mode, self._mode = self._mode, None
            self.setCursor(Qt.ArrowCursor)
            self.interactionEnded.emit(mode)
            e.accept()
            return
        if e.button() in (Qt.RightButton, Qt.MiddleButton) and self._panning:
            self._panning = False
            self.setCursor(Qt.ArrowCursor)
            e.accept()
            return
        super().mouseReleaseEvent(e)


# ==========================================================
# 8. MAIN APPLICATION WINDOW
# ==========================================================
class MainWindow(QMainWindow):
    """Main Orchestrator application class."""
    PRESETS = ["Original size", "Fit to A6", "Fit to A5", "Fit to A4", "Fit to A3", "Custom"]

    def __init__(self):
        super().__init__()
        self.setWindowTitle("Pen Plotter Studio")
        self.resize(1380, 880)

        self.settings = SettingsManager()
        self.engine = PlotterEngine()
        self.svg_path = None
        self.geom = None
        self.sx = self.sy = 1.0
        self.valid = True
        self.serial_conn = None
        self.streamer = None
        self._interacting = False
        self._base_scale = (1.0, 1.0)
        self._shown = (None, None)
        self._gcode_dirty = False

        self._quick = QTimer(self)
        self._quick.setSingleShot(True)
        self._quick.timeout.connect(self._run_quick)
        self._idle = QTimer(self)
        self._idle.setSingleShot(True)
        self._idle.timeout.connect(self._run_full)

        self._build_ui()
        self._build_menu()
        self._connect_signals()
        self._load_saved_settings()
        self.refresh_ports()
        self.statusBar().showMessage("Open an SVG file to begin (Ctrl+O)")

    # ---------------- UI CONSTRUCTION ----------------
    def _build_menu(self):
        m_file = self.menuBar().addMenu("&File")
        act_open = QAction("&Open SVG…", self)
        act_open.setShortcut(QKeySequence.Open)
        act_open.triggered.connect(self.open_svg)
        act_save = QAction("&Save G-Code…", self)
        act_save.setShortcut(QKeySequence.Save)
        act_save.triggered.connect(self.save_gcode)
        act_quit = QAction("E&xit", self)
        act_quit.triggered.connect(self.close)
        for a in (act_open, act_save):
            m_file.addAction(a)
        m_file.addSeparator()
        m_file.addAction(act_quit)

        m_view = self.menuBar().addMenu("&View")
        act_fit = QAction("&Fit Bed to Window", self)
        act_fit.setShortcut("Ctrl+0")
        act_fit.triggered.connect(lambda: self.view.fit_bed())
        m_view.addAction(act_fit)

    def _build_ui(self):
        split = QSplitter(Qt.Horizontal)
        split.setHandleWidth(1)
        split.setChildrenCollapsible(False)
        split.addWidget(self._build_sidebar())
        split.addWidget(self._build_workspace())
        split.setStretchFactor(0, 0)
        split.setStretchFactor(1, 1)
        split.setSizes([390, 990])
        self.setCentralWidget(split)

    def _build_sidebar(self):
        side = QWidget()
        side.setObjectName("sidebar")
        side.setMinimumWidth(350)
        side.setMaximumWidth(470)
        v = QVBoxLayout(side)
        v.setContentsMargins(0, 0, 0, 0)
        v.setSpacing(0)

        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QFrame.NoFrame)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        inner = QWidget()
        iv = QVBoxLayout(inner)
        iv.setContentsMargins(14, 6, 14, 12)
        iv.setSpacing(0)
        for sec in (
            self._sec_file(), self._sec_placement(), self._sec_size(),
            self._sec_orientation(), self._sec_hatch(), self._sec_vector(),
            self._sec_machine(), self._sec_connection(),
        ):
            iv.addWidget(sec)
        iv.addStretch(1)
        scroll.setWidget(inner)
        v.addWidget(scroll, 1)
        v.addWidget(self._build_footer())
        return side

    def _sec_file(self):
        s = Section("File")
        self.lbl_file = QLabel("No file loaded")
        self.lbl_file.setObjectName("muted")
        self.btn_open = QPushButton("Open SVG…")
        s.row(self.lbl_file)
        s.row(self.btn_open)
        return s

    def _sec_placement(self):
        s = Section("Placement")
        self.spin_ax = dspin(-2000, 5000, 210.0, 1.0, 1, " mm")
        self.spin_ay = dspin(-2000, 5000, 148.5, 1.0, 1, " mm")
        s.row("Center X / Y", hbox(self.spin_ax, self.spin_ay))
        self.btn_center = QPushButton("Center on bed")
        self.check_snap = QCheckBox("Snap to grid while dragging")
        self.check_snap.setChecked(True)
        s.row(self.btn_center)
        s.row(self.check_snap)
        return s

    def _sec_size(self):
        s = Section("Size")
        self.combo_preset = QComboBox()
        self.combo_preset.addItems(self.PRESETS)
        s.row("Preset", self.combo_preset)
        self.spin_w = dspin(0.1, 10000, 100.0, 1.0, 1, " mm")
        self.spin_h = dspin(0.1, 10000, 100.0, 1.0, 1, " mm")
        s.row("Width / Height", hbox(self.spin_w, self.spin_h))
        self.check_lock = QCheckBox("Lock aspect ratio")
        self.check_lock.setChecked(True)
        s.row(self.check_lock)
        return s

    def _sec_orientation(self):
        s = Section("Orientation")
        self.spin_rot = dspin(0, 359.9, 0.0, 1.0, 1, " °")
        self.spin_rot.setWrapping(True)
        self.slider_rot = QSlider(Qt.Horizontal)
        self.slider_rot.setRange(0, 359)
        s.row("Angle", self.spin_rot)
        s.row(self.slider_rot)
        self.quick_buttons = []
        for val in (0, 90, 180, 270):
            b = QPushButton(f"{val}°")
            b.setObjectName("seg")
            b.setCheckable(True)
            b.setToolTip(f"Set rotation to {val}°")
            self.quick_buttons.append((b, val))
        s.row(hbox(*[b for b, _ in self.quick_buttons], spacing=4))
        self.check_mirror_h = QCheckBox("Flip horizontal")
        self.check_mirror_v = QCheckBox("Flip vertical")
        s.row(hbox(self.check_mirror_h, self.check_mirror_v))
        s.row(muted("Drag the round handle above selection box to rotate."))
        return s

    def _sec_hatch(self):
        s = Section("Hatch fill")
        self.check_fill = QCheckBox("Fill closed shapes")
        self.check_fill.setChecked(True)
        s.row(self.check_fill)
        self.spin_spacing = dspin(0.1, 20.0, 0.4, 0.05, 2, " mm")
        s.row("Line spacing", self.spin_spacing)
        self.slider_spacing = QSlider(Qt.Horizontal)
        self.slider_spacing.setRange(2, 100)
        self.slider_spacing.setValue(8)
        s.row(self.slider_spacing)
        cap = QHBoxLayout()
        cap.setContentsMargins(0, 0, 0, 0)
        d = QLabel("Denser")
        d.setObjectName("caption")
        sp = QLabel("Sparser")
        sp.setObjectName("caption")
        sp.setAlignment(Qt.AlignRight)
        cap.addWidget(d)
        cap.addWidget(sp)
        s.row(cap)
        self.spin_hatch_angle = dspin(0, 179, 45.0, 5.0, 0, " °")
        s.row("Hatch angle", self.spin_hatch_angle)
        self.check_cross = QCheckBox("Cross-hatch (second pass at +90°)")
        self.check_link = QCheckBox("Link lines into zig-zags")
        self.check_link.setChecked(True)
        s.row(self.check_cross)
        s.row(self.check_link)
        self.lbl_hatch_info = muted("")
        s.row(self.lbl_hatch_info)
        return s

    def _sec_vector(self):
        s = Section("Vector processing", expanded=False)
        self.spin_tip = dspin(0.1, 10.0, 0.4, 0.1, 2, " mm")
        s.row("Pen tip size", self.spin_tip)
        self.combo_quality = QComboBox()
        self.combo_quality.addItems(["Auto", "High", "Medium", "Low"])
        s.row("Curve detail", self.combo_quality)
        self.check_close = QCheckBox("Treat open paths as closed")
        self.check_close.setChecked(True)
        self.check_skipbg = QCheckBox("Ignore background rectangle")
        self.check_skipbg.setChecked(True)
        s.row(self.check_close)
        s.row(self.check_skipbg)
        return s

    def _sec_machine(self):
        s = Section("Machine", expanded=False)
        self.spin_bed_w = dspin(50, 2000, 420.0, 10.0, 0, " mm")
        self.spin_bed_h = dspin(50, 2000, 297.0, 10.0, 0, " mm")
        s.row("Bed W / H", hbox(self.spin_bed_w, self.spin_bed_h))

        self.spin_grid = dspin(1, 100, 10.0, 1.0, 0, " mm")
        s.row("Grid size", self.spin_grid)

        self.spin_feed = NoScrollSpinBox()
        self.spin_feed.setRange(100, 20000)
        self.spin_feed.setValue(2000)
        self.spin_feed.setSuffix(" mm/min")
        self.spin_feed.setSingleStep(100)

        self.spin_travel = NoScrollSpinBox()
        self.spin_travel.setRange(100, 20000)
        self.spin_travel.setValue(3000)
        self.spin_travel.setSuffix(" mm/min")
        self.spin_travel.setSingleStep(100)

        s.row("Draw speed", self.spin_feed)
        s.row("Travel speed", self.spin_travel)
        self.edit_pen_up = QLineEdit("M3 S0")
        self.edit_pen_down = QLineEdit("M3 S90")
        s.row("Pen up", self.edit_pen_up)
        s.row("Pen down", self.edit_pen_down)
        self.spin_dwell = dspin(0.0, 5.0, 0.3, 0.05, 2, " s")
        s.row("Pen dwell", self.spin_dwell)
        return s

    def _sec_connection(self):
        s = Section("Connection", expanded=False)
        self.combo_ports = QComboBox()
        self.btn_scan = QPushButton("Scan")
        pr = QHBoxLayout()
        pr.setContentsMargins(0, 0, 0, 0)
        pr.addWidget(self.combo_ports, 1)
        pr.addWidget(self.btn_scan)
        s.row("Port", pr)
        self.btn_connect = QPushButton("Connect")
        s.row(self.btn_connect)
        self.btn_send = QPushButton("Stream G-code")
        self.btn_send.setEnabled(False)
        self.btn_stop = QPushButton("Stop")
        self.btn_stop.setObjectName("danger")
        self.btn_stop.setEnabled(False)
        s.row(hbox(self.btn_send, self.btn_stop))
        self.progress = QProgressBar()
        self.progress.setTextVisible(False)
        self.progress.setValue(0)
        s.row(self.progress)
        return s

    def _build_footer(self):
        footer = QFrame()
        footer.setObjectName("footer")
        v = QVBoxLayout(footer)
        v.setContentsMargins(14, 12, 14, 12)
        v.setSpacing(10)

        grid = QGridLayout()
        grid.setContentsMargins(0, 0, 0, 0)
        grid.setHorizontalSpacing(14)
        self.stat_size = QLabel("-")
        self.stat_strokes = QLabel("-")
        self.stat_time = QLabel("-")
        for col, (cap, lbl) in enumerate((("SIZE", self.stat_size), ("STROKES", self.stat_strokes), ("EST. TIME", self.stat_time))):
            c = QLabel(cap)
            c.setObjectName("caption")
            lbl.setObjectName("statValue")
            grid.addWidget(c, 0, col)
            grid.addWidget(lbl, 1, col)
        v.addLayout(grid)

        self.lbl_status = QLabel("No file loaded")
        self.lbl_status.setObjectName("muted")
        v.addWidget(self.lbl_status)

        self.btn_generate = QPushButton("Generate G-Code")
        self.btn_generate.setObjectName("primary")
        self.btn_generate.setFixedHeight(36)
        v.addWidget(self.btn_generate)
        return footer

    def _build_workspace(self):
        w = QWidget()
        v = QVBoxLayout(w)
        v.setContentsMargins(0, 0, 0, 0)
        v.setSpacing(0)

        bar = QFrame()
        bar.setObjectName("toolbar")
        bar.setFixedHeight(40)
        bl = QHBoxLayout(bar)
        bl.setContentsMargins(14, 0, 10, 0)
        self.lbl_title = QLabel("Preview")
        self.lbl_title.setObjectName("title")
        self.lbl_cursor = QLabel("")
        self.lbl_cursor.setObjectName("muted")
        self.lbl_cursor.setMinimumWidth(150)
        self.lbl_cursor.setAlignment(Qt.AlignRight | Qt.AlignVCenter)
        self.btn_fit = QPushButton("Fit view")
        bl.addWidget(self.lbl_title)
        bl.addStretch(1)
        bl.addWidget(self.lbl_cursor)
        bl.addWidget(self.btn_fit)
        v.addWidget(bar)

        vs = QSplitter(Qt.Vertical)
        vs.setHandleWidth(1)
        self.view = BedView()
        vs.addWidget(self.view)
        vs.addWidget(self._build_gcode_panel())
        vs.setStretchFactor(0, 3)
        vs.setStretchFactor(1, 1)
        vs.setSizes([620, 230])
        v.addWidget(vs, 1)

        hint = muted("Drag: move | Corner handles: resize | Top handle: rotate | Scroll: zoom | Right-drag: pan")
        hint.setContentsMargins(14, 5, 14, 5)
        v.addWidget(hint)
        return w

    def _build_gcode_panel(self):
        p = QWidget()
        v = QVBoxLayout(p)
        v.setContentsMargins(12, 8, 12, 10)
        v.setSpacing(6)
        head = QHBoxLayout()
        t = QLabel("G-Code")
        t.setObjectName("title")
        self.lbl_gcode_info = QLabel("")
        self.lbl_gcode_info.setObjectName("muted")
        self.btn_copy = QPushButton("Copy")
        self.btn_save = QPushButton("Save…")
        head.addWidget(t)
        head.addWidget(self.lbl_gcode_info)
        head.addStretch(1)
        head.addWidget(self.btn_copy)
        head.addWidget(self.btn_save)
        v.addLayout(head)
        self.gcode_text = QPlainTextEdit()
        self.gcode_text.setFont(QFontDatabase.systemFont(QFontDatabase.FixedFont))
        self.gcode_text.setLineWrapMode(QPlainTextEdit.NoWrap)
        self.gcode_text.setPlaceholderText("Generated G-code appears here.")
        v.addWidget(self.gcode_text, 1)
        return p

    # ---------------- SETTINGS PERSISTENCE ----------------
    def _load_saved_settings(self):
        s = self.settings
        self.spin_bed_w.setValue(s.load("machine/bed_w", 420.0, float))
        self.spin_bed_h.setValue(s.load("machine/bed_h", 297.0, float))
        self.spin_grid.setValue(s.load("machine/grid_size", 10.0, float))
        self.spin_feed.setValue(s.load("machine/feed_rate", 2000, int))
        self.spin_travel.setValue(s.load("machine/travel_rate", 3000, int))
        self.edit_pen_up.setText(s.load("machine/pen_up", "M3 S0", str))
        self.edit_pen_down.setText(s.load("machine/pen_down", "M3 S90", str))
        self.spin_dwell.setValue(s.load("machine/pen_dwell", 0.3, float))

        self.spin_spacing.setValue(s.load("hatch/spacing", 0.4, float))
        self.spin_hatch_angle.setValue(s.load("hatch/angle", 45.0, float))
        self.check_fill.setChecked(s.load("hatch/enabled", True, bool))
        self.check_cross.setChecked(s.load("hatch/cross", False, bool))
        self.check_link.setChecked(s.load("hatch/link", True, bool))

        self.spin_tip.setValue(s.load("vector/tip", 0.4, float))
        self.check_close.setChecked(s.load("vector/close", True, bool))
        self.check_skipbg.setChecked(s.load("vector/skipbg", True, bool))

        self.view.set_bed_size(self.spin_bed_w.value(), self.spin_bed_h.value())
        self.view.set_grid(self.spin_grid.value(), self.check_snap.isChecked())

        last_file = s.load("file/last_svg", "", str)
        if last_file and os.path.exists(last_file):
            self.load_svg_file(last_file)

    def _save_current_settings(self):
        s = self.settings
        s.save("machine/bed_w", self.spin_bed_w.value())
        s.save("machine/bed_h", self.spin_bed_h.value())
        s.save("machine/grid_size", self.spin_grid.value())
        s.save("machine/feed_rate", self.spin_feed.value())
        s.save("machine/travel_rate", self.spin_travel.value())
        s.save("machine/pen_up", self.edit_pen_up.text())
        s.save("machine/pen_down", self.edit_pen_down.text())
        s.save("machine/pen_dwell", self.spin_dwell.value())

        s.save("hatch/spacing", self.spin_spacing.value())
        s.save("hatch/angle", self.spin_hatch_angle.value())
        s.save("hatch/enabled", self.check_fill.isChecked())
        s.save("hatch/cross", self.check_cross.isChecked())
        s.save("hatch/link", self.check_link.isChecked())

        s.save("vector/tip", self.spin_tip.value())
        s.save("vector/close", self.check_close.isChecked())
        s.save("vector/skipbg", self.check_skipbg.isChecked())
        if self.svg_path:
            s.save("file/last_svg", self.svg_path)

    # ---------------- SIGNALS ----------------
    def _connect_signals(self):
        self.btn_open.clicked.connect(self.open_svg)
        self.btn_fit.clicked.connect(lambda: self.view.fit_bed())
        self.btn_center.clicked.connect(self.center_on_bed)
        self.btn_generate.clicked.connect(self.generate_gcode)
        self.btn_copy.clicked.connect(self.copy_gcode)
        self.btn_save.clicked.connect(self.save_gcode)

        self.spin_ax.valueChanged.connect(self.on_anchor_spin)
        self.spin_ay.valueChanged.connect(self.on_anchor_spin)
        self.check_snap.stateChanged.connect(self.on_grid_changed)
        self.spin_grid.valueChanged.connect(self.on_grid_changed)
        self.spin_bed_w.valueChanged.connect(self.on_bed_changed)
        self.spin_bed_h.valueChanged.connect(self.on_bed_changed)

        self.combo_preset.currentIndexChanged.connect(self.on_preset)
        self.spin_w.valueChanged.connect(self.on_width_edited)
        self.spin_h.valueChanged.connect(self.on_height_edited)

        self.spin_rot.valueChanged.connect(lambda v: self.set_rotation(v))
        self.slider_rot.valueChanged.connect(lambda v: self.set_rotation(float(v)))
        for b, val in self.quick_buttons:
            b.clicked.connect(lambda _=False, a=val: self.set_rotation(float(a)))
        self.check_mirror_h.stateChanged.connect(self.on_geometry_option)
        self.check_mirror_v.stateChanged.connect(self.on_geometry_option)

        self.check_fill.stateChanged.connect(self.schedule_update)
        self.spin_spacing.valueChanged.connect(self.on_spacing_spin)
        self.slider_spacing.valueChanged.connect(self.on_spacing_slider)
        self.spin_hatch_angle.valueChanged.connect(self.schedule_update)
        self.check_cross.stateChanged.connect(self.schedule_update)
        self.check_link.stateChanged.connect(self.schedule_update)

        self.spin_tip.valueChanged.connect(self.schedule_update)
        self.combo_quality.currentIndexChanged.connect(self.schedule_update)
        self.check_close.stateChanged.connect(self.schedule_update)
        self.check_skipbg.stateChanged.connect(self.schedule_update)

        for w in (self.spin_feed, self.spin_travel, self.spin_dwell):
            w.valueChanged.connect(self.on_machine_changed)
        for w in (self.edit_pen_up, self.edit_pen_down):
            w.textChanged.connect(self.on_machine_changed)

        self.btn_scan.clicked.connect(self.refresh_ports)
        self.btn_connect.clicked.connect(self.toggle_serial)
        self.btn_send.clicked.connect(self.stream_gcode)
        self.btn_stop.clicked.connect(self.stop_stream)

        v = self.view
        v.anchorDragged.connect(self.on_anchor_dragged)
        v.resizeDragged.connect(self.on_resize_dragged)
        v.rotationDragged.connect(self.set_rotation)
        v.interactionStarted.connect(self.on_interaction_started)
        v.interactionEnded.connect(self.on_interaction_ended)
        v.cursorMoved.connect(lambda x, y: self.lbl_cursor.setText(f"X {x:7.1f} Y {y:7.1f} mm"))

    # ---------------- HELPERS ----------------
    def anchor(self):
        return self.spin_ax.value(), self.spin_ay.value()

    def mirrors(self):
        return self.check_mirror_h.isChecked(), self.check_mirror_v.isChecked()

    def collect_params(self, level):
        mh, mv = self.mirrors()
        return Params(
            level=level,
            rotation=self.spin_rot.value(),
            mirror_h=mh, mirror_v=mv,
            sx=self.sx, sy=self.sy,
            tip=self.spin_tip.value(),
            quality=self.combo_quality.currentText(),
            close_open=self.check_close.isChecked(),
            skip_bg=self.check_skipbg.isChecked(),
            hatch_on=self.check_fill.isChecked(),
            spacing=self.spin_spacing.value(),
            hatch_angle=self.spin_hatch_angle.value(),
            cross=self.check_cross.isChecked(),
            link=self.check_link.isChecked(),
        )

    def set_status(self, text, kind="muted"):
        color = {"ok": Theme.OK, "warn": Theme.WARN, "err": Theme.ERR, "muted": Theme.MUTED}[kind]
        self.lbl_status.setStyleSheet(f"color: {color};")
        self.lbl_status.setText(text)

    def mark_dirty(self):
        if self.gcode_text.toPlainText().strip():
            self._gcode_dirty = True
            self.lbl_gcode_info.setText(" - out of date")

    def sync_dims(self):
        if not self.engine.loaded:
            return
        mh, mv = self.mirrors()
        w, h = self.engine.extent(self.spin_rot.value(), mh, mv, self.sx, self.sy)
        quiet(self.spin_w, max(w, 0.1))
        quiet(self.spin_h, max(h, 0.1))

    def to_custom_preset(self):
        self.combo_preset.blockSignals(True)
        self.combo_preset.setCurrentIndex(self.PRESETS.index("Custom"))
        self.combo_preset.blockSignals(False)

    # ---------------- UPDATES ----------------
    def schedule_update(self, *_):
        if not self.engine.loaded:
            return
        self.mark_dirty()
        self._quick.start(12)
        self._idle.start(350)

    def _run_quick(self):
        self._compute(0 if self._interacting else 1)

    def _run_full(self):
        if self._interacting:
            self._idle.start(350)
            return
        self._compute(2)

    def _compute(self, level):
        if not self.engine.loaded:
            return False
        try:
            geom = self.engine.compute(self.collect_params(level))
        except Exception as exc:
            self.set_status(f"Processing error: {exc}", "err")
            return False
        self.geom = geom
        if self._shown[0] is not geom.outlines or self._shown[1] is not geom.hatch:
            self.view.set_artwork(geom.outlines, geom.hatch)
            self._shown = (geom.outlines, geom.hatch)
        self.update_pose()
        return True

    def update_pose(self):
        g = self.geom
        if g is None:
            return
        ax, ay = self.anchor()
        minx, miny, maxx, maxy = g.bounds
        wb = (minx + ax, miny + ay, maxx + ax, maxy + ay)
        eps = 1e-6
        self.valid = (wb[0] >= -eps and wb[1] >= -eps
                      and wb[2] <= self.view.bed_w + eps and wb[3] <= self.view.bed_h + eps)
        size_txt = f"{maxx - minx:.1f} x {maxy - miny:.1f} mm"
        self.view.set_pose((ax, ay), wb, self.spin_rot.value(), not self.valid, size_txt)
        self.stat_size.setText(size_txt)

        if g.strokes is not None:
            self.stat_strokes.setText(f"{len(g.strokes):,}")
            est = g.estimate_seconds((ax, ay), self.spin_feed.value(), self.spin_travel.value(), self.spin_dwell.value())
            self.stat_time.setText(GCodeGenerator.fmt_time(est) if est is not None else "-")
        else:
            self.stat_strokes.setText("...")
            self.stat_time.setText("...")
        if self.check_fill.isChecked():
            n = len(g.hatch)
            self.lbl_hatch_info.setText(f"{n:,} hatch lines" if n else "No closed shapes to fill")
        else:
            self.lbl_hatch_info.setText("")

        if self.valid:
            self.set_status("Ready", "ok")
        else:
            self.set_status("Outside the bed - move or scale drawing", "err")

    # ---------------- FILE LOAD ----------------
    def open_svg(self):
        path, _ = QFileDialog.getOpenFileName(self, "Open SVG", "", "SVG files (*.svg)")
        if path:
            self.load_svg_file(path)

    def load_svg_file(self, path):
        QApplication.setOverrideCursor(Qt.WaitCursor)
        try:
            self.engine.load(path)
            self.engine.doc.build(self.combo_quality.currentText(), self.spin_tip.value(),
                                  self.check_close.isChecked(), self.check_skipbg.isChecked())
        except Exception as exc:
            QApplication.restoreOverrideCursor()
            self.engine._reset()
            self.engine.doc.paths = []
            QMessageBox.critical(self, "Could not open SVG", str(exc))
            return
        QApplication.restoreOverrideCursor()

        self.svg_path = path
        self.settings.save("file/last_svg", path)
        name = path.replace("\\", "/").split("/")[-1]
        self.lbl_file.setText(name)
        self.lbl_file.setToolTip(path)
        self.lbl_title.setText(name)
        self._shown = (None, None)
        self.sx = self.sy = 1.0
        self.to_custom_preset()

        w, h = self.engine.extent(self.spin_rot.value(), *self.mirrors(), 1.0, 1.0)
        msg = "Loaded " + name
        if w > self.view.bed_w * 0.9 or h > self.view.bed_h * 0.9:
            self.sx = self.sy = min(self.view.bed_w * 0.9 / w, self.view.bed_h * 0.9 / h)
            msg += " (scaled to fit bed)"
        self.sync_dims()
        self.statusBar().showMessage(msg)
        self._compute(1)
        self._idle.start(200)

    def center_on_bed(self):
        quiet(self.spin_ax, self.view.bed_w / 2.0)
        quiet(self.spin_ay, self.view.bed_h / 2.0)
        self.mark_dirty()
        self.update_pose()

    # ---------------- DRAG & SPIN SLOTS ----------------
    def on_anchor_spin(self, *_):
        self.mark_dirty()
        self.update_pose()

    def on_anchor_dragged(self, x, y):
        quiet(self.spin_ax, x)
        quiet(self.spin_ay, y)
        self.mark_dirty()
        self.update_pose()

    def on_grid_changed(self, *_):
        self.view.set_grid(self.spin_grid.value(), self.check_snap.isChecked())
        self._save_current_settings()

    def on_bed_changed(self, *_):
        self.view.set_bed_size(self.spin_bed_w.value(), self.spin_bed_h.value())
        self.center_on_bed()
        self.view._place_hint()
        self._save_current_settings()

    def on_machine_changed(self, *_):
        self.mark_dirty()
        self.update_pose()
        self._save_current_settings()

    def on_preset(self, _):
        text = self.combo_preset.currentText()
        if not self.engine.loaded:
            return
        if text == "Original size":
            self.sx = self.sy = 1.0
        elif text.startswith("Fit to"):
            paper = text.split()[-1]
            pw, ph = PAPER_SIZES[paper]
            margin = 5.0
            mh, mv = self.mirrors()
            bw, bh = self.engine.extent(self.spin_rot.value(), mh, mv, 1.0, 1.0)
            if bw <= 0 or bh <= 0:
                return
            best = 0.0
            for W, H in ((pw, ph), (ph, pw)):
                best = max(best, min((W - 2 * margin) / bw, (H - 2 * margin) / bh))
            self.sx = self.sy = max(best, 0.001)
        else:
            return
        self.sync_dims()
        self.schedule_update()

    def on_width_edited(self, v):
        if not self.engine.loaded:
            return
        mh, mv = self.mirrors()
        w, _ = self.engine.extent(self.spin_rot.value(), mh, mv, self.sx, self.sy)
        if w <= 1e-9:
            return
        r = v / w
        self.sx = max(self.sx * r, 0.001)
        if self.check_lock.isChecked():
            self.sy = max(self.sy * r, 0.001)
        self.to_custom_preset()
        self.sync_dims()
        self.schedule_update()

    def on_height_edited(self, v):
        if not self.engine.loaded:
            return
        mh, mv = self.mirrors()
        _, h = self.engine.extent(self.spin_rot.value(), mh, mv, self.sx, self.sy)
        if h <= 1e-9:
            return
        r = v / h
        self.sy = max(self.sy * r, 0.001)
        if self.check_lock.isChecked():
            self.sx = max(self.sx * r, 0.001)
        self.to_custom_preset()
        self.sync_dims()
        self.schedule_update()

    def on_resize_dragged(self, rx, ry, uni):
        bx, by = self._base_scale
        if self.check_lock.isChecked():
            self.sx, self.sy = max(bx * uni, 0.001), max(by * uni, 0.001)
        else:
            self.sx, self.sy = max(bx * rx, 0.001), max(by * ry, 0.001)
        self.to_custom_preset()
        self.sync_dims()
        self.schedule_update()

    def set_rotation(self, angle, *_):
        angle = round(angle % 360.0, 1)
        if angle >= 360.0:
            angle = 0.0
        quiet(self.spin_rot, angle)
        quiet(self.slider_rot, int(round(angle)) % 360)
        for b, val in self.quick_buttons:
            b.setChecked(abs(angle - val) < 0.05)
        self.sync_dims()
        self.schedule_update()

    def on_geometry_option(self, *_):
        self.sync_dims()
        self.schedule_update()

    def on_interaction_started(self, mode):
        self._interacting = True
        if mode == "resize":
            self._base_scale = (self.sx, self.sy)

    def on_interaction_ended(self, mode):
        self._interacting = False
        self._idle.start(40)

    def on_spacing_spin(self, v):
        quiet(self.slider_spacing, int(min(max(round(v / 0.05), 2), 100)))
        self.schedule_update()

    def on_spacing_slider(self, v):
        quiet(self.spin_spacing, v * 0.05)
        self.schedule_update()

    # ---------------- GCODE GENERATION & SERIAL ----------------
    def generate_gcode(self):
        if not self.engine.loaded:
            QMessageBox.warning(self, "No file", "Open an SVG file first.")
            return
        self._quick.stop()
        self._idle.stop()
        QApplication.setOverrideCursor(Qt.WaitCursor)
        try:
            ok = self._compute(2)
            if not ok:
                return
            if not self.valid:
                QMessageBox.critical(self, "Out of bounds", "The drawing extends outside the bed.")
                return
            g = self.geom
            if not g.strokes:
                QMessageBox.warning(self, "Nothing to draw", "No strokes were generated.")
                return
            anchor = self.anchor()
            est = g.estimate_seconds(anchor, self.spin_feed.value(), self.spin_travel.value(), self.spin_dwell.value())
            text = GCodeGenerator.build(
                g.strokes, anchor, self.spin_feed.value(), self.spin_travel.value(),
                self.edit_pen_up.text().strip() or "M3 S0",
                self.edit_pen_down.text().strip() or "M3 S90",
                self.spin_dwell.value(), GCodeGenerator.fmt_time(est or 0),
            )
            self.gcode_text.setPlainText(text)
            self._gcode_dirty = False
            n = text.count("\n") + 1
            self.lbl_gcode_info.setText(f" - {n:,} lines")
            self.statusBar().showMessage(f"G-code generated: {n:,} lines, {len(g.strokes):,} strokes")
        finally:
            QApplication.restoreOverrideCursor()

    def copy_gcode(self):
        QApplication.clipboard().setText(self.gcode_text.toPlainText())
        self.statusBar().showMessage("G-code copied to clipboard", 3000)

    def save_gcode(self):
        text = self.gcode_text.toPlainText()
        if not text.strip():
            QMessageBox.information(self, "Nothing to save", "Generate G-code first.")
            return
        default = (self.svg_path.rsplit(".", 1)[0] + ".gcode") if self.svg_path else "drawing.gcode"
        path, _ = QFileDialog.getSaveFileName(self, "Save G-Code", default, "G-code (*.gcode *.nc *.txt)")
        if path:
            try:
                with open(path, "w", encoding="utf-8") as f:
                    f.write(text)
                self.statusBar().showMessage(f"Saved {path}", 5000)
            except OSError as exc:
                QMessageBox.critical(self, "Save failed", str(exc))

    def refresh_ports(self):
        self.combo_ports.clear()
        for p in serial.tools.list_ports.comports():
            self.combo_ports.addItem(p.device)

    def toggle_serial(self):
        if self.serial_conn and self.serial_conn.is_open:
            self.stop_stream()
            self.serial_conn.close()
            self.serial_conn = None
            self.btn_connect.setText("Connect")
            self.btn_send.setEnabled(False)
            self.statusBar().showMessage("Disconnected", 3000)
            return
        port = self.combo_ports.currentText()
        if not port:
            QMessageBox.warning(self, "No port", "No serial port selected.")
            return
        try:
            self.serial_conn = serial.Serial(port, 115200, timeout=1)
        except Exception as exc:
            QMessageBox.critical(self, "Connection failed", str(exc))
            return
        self.btn_connect.setText("Disconnect")
        self.btn_connect.setEnabled(False)
        self.statusBar().showMessage(f"Opened {port}, waiting for controller to boot...")
        QTimer.singleShot(1800, self._serial_ready)

    def _serial_ready(self):
        if self.serial_conn and self.serial_conn.is_open:
            self.serial_conn.reset_input_buffer()
            self.btn_send.setEnabled(True)
            self.statusBar().showMessage("Controller connected", 4000)
        self.btn_connect.setEnabled(True)

    def stream_gcode(self):
        if not (self.serial_conn and self.serial_conn.is_open):
            QMessageBox.warning(self, "Not connected", "Connect to plotter first.")
            return
        text = self.gcode_text.toPlainText()
        lines = [ln.split(";")[0].strip() for ln in text.splitlines()]
        lines = [ln for ln in lines if ln]
        if not lines:
            QMessageBox.warning(self, "No G-code", "Generate G-code first.")
            return
        if self._gcode_dirty and QMessageBox.question(
                self, "G-code is out of date",
                "Settings changed since G-code was generated. Stream anyway?") != QMessageBox.Yes:
            return
        self.progress.setMaximum(len(lines))
        self.progress.setValue(0)
        self.btn_send.setEnabled(False)
        self.btn_stop.setEnabled(True)
        self.btn_generate.setEnabled(False)
        self.streamer = GCodeStreamer(self.serial_conn, lines, self)
        self.streamer.progress.connect(lambda i, n: self.progress.setValue(i))
        self.streamer.failed.connect(self._stream_failed)
        self.streamer.finished_ok.connect(self._stream_done)
        self.streamer.finished.connect(self._stream_cleanup)
        self.streamer.start()

    def stop_stream(self):
        if self.streamer and self.streamer.isRunning():
            self.streamer.abort()
            self.streamer.wait(3000)

    def _stream_failed(self, msg):
        self.statusBar().showMessage(msg, 8000)
        QMessageBox.warning(self, "Streaming stopped", msg)

    def _stream_done(self):
        self.statusBar().showMessage("Finished streaming G-code", 6000)

    def _stream_cleanup(self):
        self.btn_stop.setEnabled(False)
        self.btn_generate.setEnabled(True)
        self.btn_send.setEnabled(bool(self.serial_conn and self.serial_conn.is_open))

    def closeEvent(self, e):
        self._save_current_settings()
        self.stop_stream()
        if self.serial_conn and self.serial_conn.is_open:
            self.serial_conn.close()
        super().closeEvent(e)


# ==========================================================
# ENTRY POINT
# ==========================================================
if __name__ == "__main__":
    QApplication.setAttribute(Qt.AA_EnableHighDpiScaling, True)
    app = QApplication(sys.argv)
    apply_dark_theme(app)
    win = MainWindow()
    win.show()
    sys.exit(app.exec_())