import sys
import math
import numpy as np
import serial
import serial.tools.list_ports
from svgpathtools import svg2paths

from PyQt5.QtCore import Qt, QPointF, QRectF
from PyQt5.QtGui import QColor, QFont, QPen, QBrush, QPainter
from PyQt5.QtWidgets import (
    QApplication,
    QCheckBox,
    QComboBox,
    QDoubleSpinBox,
    QFileDialog,
    QGraphicsScene,
    QGraphicsView,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPushButton,
    QSpinBox,
    QSplitter,
    QTextEdit,
    QVBoxLayout,
    QWidget,
    QGraphicsRectItem,
)


# ==========================================================
# 1. SVG TO G-CODE CONVERTER LOGIC
# ==========================================================
class SVGToGCodeConverter:
    PAPER_SIZES = {
        "A6": (148.0, 105.0),
        "A5": (210.0, 148.0),
        "A4": (297.0, 210.0),
        "A3": (420.0, 297.0),
    }

    def __init__(
        self,
        feed_rate=2000,
        travel_rate=3000,
        pen_up_cmd="M3 S0",
        pen_down_cmd="M3 S90",
        dwell_time=0.3,
        pen_tip_size=0.4,
        fill_shapes=True,
        quality_preset="Auto (Adaptive)",
        samples=15
    ):
        self.feed_rate = feed_rate
        self.travel_rate = travel_rate
        self.pen_up = pen_up_cmd
        self.pen_down = pen_down_cmd
        self.dwell = dwell_time
        self.pen_tip = max(0.1, pen_tip_size)
        self.fill_shapes = fill_shapes
        self.quality_preset = quality_preset
        self.samples = samples

    def rdp_simplify(self, points, epsilon=0.05):
        if len(points) < 3:
            return points

        dmax = 0.0
        index = 0
        end = len(points) - 1

        for i in range(1, end):
            d = self._perpendicular_distance(points[i], points[0], points[end])
            if d > dmax:
                index = i
                dmax = d

        if dmax > epsilon:
            rec_results1 = self.rdp_simplify(points[:index + 1], epsilon)
            rec_results2 = self.rdp_simplify(points[index:], epsilon)
            return rec_results1[:-1] + rec_results2
        else:
            return [points[0], points[end]]

    def _perpendicular_distance(self, pt, line_start, line_end):
        dx = line_end[0] - line_start[0]
        dy = line_end[1] - line_start[1]
        if dx == 0 and dy == 0:
            return math.hypot(pt[0] - line_start[0], pt[1] - line_start[1])
        num = abs(dy * pt[0] - dx * pt[1] + line_end[0] * line_start[1] - line_end[1] * line_start[0])
        den = math.hypot(dx, dy)
        return num / den

    def generate_global_hatch(self, all_polylines, step_size):
        if not all_polylines:
            return []

        all_ys = [pt[1] for poly in all_polylines for pt in poly]
        if not all_ys:
            return []

        ymin, ymax = min(all_ys), max(all_ys)
        height = ymax - ymin
        min_allowed_step = max(step_size, height / 400.0)

        hatches = []
        curr_y = ymin + (min_allowed_step / 2.0)

        while curr_y < ymax:
            intersections = []

            for polyline in all_polylines:
                n = len(polyline)
                if n < 3:
                    continue

                for i in range(n):
                    p1 = polyline[i]
                    p2 = polyline[(i + 1) % n]

                    y1, y2 = p1[1], p2[1]
                    x1, x2 = p1[0], p2[0]

                    if (y1 <= curr_y < y2) or (y2 <= curr_y < y1):
                        if abs(y2 - y1) > 1e-6:
                            x_int = x1 + (curr_y - y1) * (x2 - x1) / (y2 - y1)
                            intersections.append(x_int)

            intersections.sort()

            for i in range(0, len(intersections) - 1, 2):
                x_start = intersections[i]
                x_end = intersections[i + 1]
                if abs(x_end - x_start) > 0.08:
                    hatches.append([(x_start, curr_y), (x_end, curr_y)])

            curr_y += min_allowed_step

        return hatches

    def parse_svg(self, svg_file):
        paths, attributes = svg2paths(svg_file)

        total_paths = len(paths)
        if "High" in self.quality_preset:
            adaptive_samples = 15
        elif "Medium" in self.quality_preset:
            adaptive_samples = 8
        elif "Low" in self.quality_preset:
            adaptive_samples = 4
        else:
            if total_paths > 500:
                adaptive_samples = 4
            elif total_paths > 100:
                adaptive_samples = 8
            else:
                adaptive_samples = 15

        all_points_raw = []
        parsed_subpaths = []

        for idx, path in enumerate(paths):
            subpaths = path.continuous_subpaths()
            for sub in subpaths:
                polyline = []
                for segment in sub:
                    for t in np.linspace(0, 1, adaptive_samples):
                        pt = segment.point(t)
                        polyline.append((float(pt.real), float(pt.imag)))

                if polyline:
                    simplified = self.rdp_simplify(polyline, epsilon=self.pen_tip * 0.2)
                    parsed_subpaths.append(simplified)
                    all_points_raw.extend(simplified)

        if not all_points_raw:
            return []

        xs = [pt[0] for pt in all_points_raw]
        ys = [pt[1] for pt in all_points_raw]
        g_xmin, g_xmax = min(xs), max(xs)
        g_ymin, g_ymax = min(ys), max(ys)
        total_w = g_xmax - g_xmin
        total_h = g_ymax - g_ymin

        valid_shape_polylines = []
        for poly in parsed_subpaths:
            pxs = [pt[0] for pt in poly]
            pys = [pt[1] for pt in poly]
            pw = max(pxs) - min(pxs)
            ph = max(pys) - min(pys)

            if (pw > total_w * 0.98) and (ph > total_h * 0.98) and len(poly) <= 10:
                continue

            valid_shape_polylines.append(poly)

        output_polylines = list(valid_shape_polylines)

        if self.fill_shapes:
            hatch_lines = self.generate_global_hatch(valid_shape_polylines, self.pen_tip)
            output_polylines.extend(hatch_lines)

        return output_polylines

    def transform_points(
        self,
        polylines,
        anchor_center=(0.0, 0.0),
        rotation_deg=0.0,
        mirror_h=False,
        mirror_v=False,
        custom_width=0.0,
        custom_height=0.0,
        keep_aspect_ratio=True,
        target_paper_size="1:1 (Original)",
        margin=5.0
    ):
        all_x = [pt[0] for poly in polylines for pt in poly]
        all_y = [pt[1] for poly in polylines for pt in poly]

        if not all_x or not all_y:
            return []

        min_x, max_x = min(all_x), max(all_x)
        min_y, max_y = min(all_y), max(all_y)

        svg_w = (max_x - min_x) or 1.0
        svg_h = (max_y - min_y) or 1.0
        center_raw_x = min_x + (svg_w / 2.0)
        center_raw_y = min_y + (svg_h / 2.0)

        rad = math.radians(rotation_deg)
        cos_a = math.cos(rad)
        sin_a = math.sin(rad)

        scale_m_h = -1.0 if mirror_h else 1.0
        scale_m_v = 1.0 if mirror_v else -1.0

        processed_polylines = []
        for poly in polylines:
            new_poly = []
            for x, y in poly:
                rx = (x - center_raw_x) * scale_m_h
                ry = (y - center_raw_y) * scale_m_v

                rot_x = rx * cos_a - ry * sin_a
                rot_y = rx * sin_a + ry * cos_a
                new_poly.append((rot_x, rot_y))
            processed_polylines.append(new_poly)

        rot_x_pts = [pt[0] for poly in processed_polylines for pt in poly]
        rot_y_pts = [pt[1] for poly in processed_polylines for pt in poly]
        rot_w = (max(rot_x_pts) - min(rot_x_pts)) or 1.0
        rot_h = (max(rot_y_pts) - min(rot_y_pts)) or 1.0

        scale_x, scale_y = 1.0, 1.0

        if custom_width > 0 and custom_height > 0:
            if keep_aspect_ratio:
                uniform_scale = min(custom_width / rot_w, custom_height / rot_h)
                scale_x, scale_y = uniform_scale, uniform_scale
            else:
                scale_x = custom_width / rot_w
                scale_y = custom_height / rot_h
        elif target_paper_size in self.PAPER_SIZES:
            target_w, target_h = self.PAPER_SIZES[target_paper_size]
            usable_w = max(1.0, target_w - (2 * margin))
            usable_h = max(1.0, target_h - (2 * margin))

            uniform_scale = min(usable_w / rot_w, usable_h / rot_h)
            scale_x, scale_y = uniform_scale, uniform_scale

        cx, cy = anchor_center
        transformed = []
        for poly in processed_polylines:
            new_poly = []
            for rx, ry in poly:
                scaled_rx = rx * scale_x
                scaled_ry = ry * scale_y
                tx = cx + scaled_rx
                ty = cy + scaled_ry
                new_poly.append((round(tx, 2), round(ty, 2)))
            transformed.append(new_poly)

        return transformed

    def check_bounds(self, polylines, bed_width, bed_height):
        all_x = [pt[0] for poly in polylines for pt in poly]
        all_y = [pt[1] for poly in polylines for pt in poly]

        if not all_x or not all_y:
            return True

        min_x, max_x = min(all_x), max(all_x)
        min_y, max_y = min(all_y), max(all_y)

        if min_x < 0.0 or max_x > bed_width or min_y < 0.0 or max_y > bed_height:
            return False
        return True

    def calculate_estimated_time(self, transformed_polylines):
        total_draw_dist = 0.0
        total_travel_dist = 0.0
        total_dwell_time = 0.0

        current_x, current_y = 0.0, 0.0

        for poly in transformed_polylines:
            if not poly or len(poly) < 2:
                continue

            start_x, start_y = poly[0]
            travel_dist = math.hypot(start_x - current_x, start_y - current_y)
            total_travel_dist += travel_dist
            total_dwell_time += (self.dwell * 2)

            for i in range(len(poly) - 1):
                x1, y1 = poly[i]
                x2, y2 = poly[i + 1]
                draw_dist = math.hypot(x2 - x1, y2 - y1)
                total_draw_dist += draw_dist

            current_x, current_y = poly[-1]

        total_travel_dist += math.hypot(0.0 - current_x, 0.0 - current_y)

        draw_speed_sec = max(1.0, self.feed_rate / 60.0)
        travel_speed_sec = max(1.0, self.travel_rate / 60.0)

        time_drawing = total_draw_dist / draw_speed_sec
        time_traveling = total_travel_dist / travel_speed_sec

        total_seconds = time_drawing + time_traveling + total_dwell_time

        mins = int(total_seconds // 60)
        secs = int(total_seconds % 60)

        return total_seconds, f"{mins}m {secs}s"

    def generate_gcode(self, transformed_polylines):
        _, time_str = self.calculate_estimated_time(transformed_polylines)

        lines = [
            f"; --- Pen Plotter G-Code (Estimated Print Time: {time_str}) ---",
            "G21 ; Set units to millimeters",
            "G90 ; Set positioning to absolute",
            f"{self.pen_up} ; Servo UP",
            "G0 Z5.00 ; Lift Z-axis (Pen UP)",
            f"G4 P{self.dwell:.2f} ; Wait for pen lift",
            "G0 X0 Y0 F3000 ; Home travel start\n",
        ]

        for i, poly in enumerate(transformed_polylines):
            if not poly or len(poly) < 2:
                continue

            lines.append(f"; --- Path #{i + 1} ---")
            start_x, start_y = poly[0]

            lines.append(f"G0 X{start_x:.2f} Y{start_y:.2f} Z5.00 F{self.travel_rate}")
            lines.append(f"{self.pen_down} ; Servo DOWN")
            lines.append("G1 Z0.00 F500 ; Lower pen to paper bed")
            lines.append(f"G4 P{self.dwell:.2f} ; Pause for pen descent")

            for x, y in poly[1:]:
                lines.append(f"G1 X{x:.2f} Y{y:.2f} F{self.feed_rate}")

            lines.append("G0 Z5.00 ; Lift pen off paper")
            lines.append(f"{self.pen_up} ; Servo UP")
            lines.append(f"G4 P{self.dwell:.2f} ; Pause for pen lift\n")

        lines.extend([
            "; --- End of Job ---",
            "G0 Z5.00 ; Lift Pen",
            f"{self.pen_up}",
            f"G4 P{self.dwell:.2f}",
            "G0 X0 Y0 F3000 ; Return Home",
            "M84 ; Disable Steppers",
        ])

        return "\n".join(lines)


# ==========================================================
# 2. INTERACTIVE BED & CANVAS VISUALIZER
# ==========================================================
class BedView(QGraphicsView):
    def __init__(self, parent_gui):
        super().__init__()
        self.parent_gui = parent_gui
        self.scene = QGraphicsScene(self)
        self.setScene(self.scene)

        self.setRenderHint(QPainter.Antialiasing)
        self.setViewportUpdateMode(QGraphicsView.FullViewportUpdate)
        self.setTransformationAnchor(QGraphicsView.AnchorUnderMouse)

        self.bed_width = 420.0   # Default A3 Bed Width mm
        self.bed_height = 297.0  # Default A3 Bed Height mm
        self.grid_size = 10.0    # Default Grid Size mm
        self.snap_to_grid = True

        self.anchor_point = QPointF(210.0, 148.5)
        self.is_dragging_image = False
        self.is_resizing_image = False
        self.is_rotating_image = False
        self.is_panning_canvas = False
        self.resize_handle_idx = -1
        self.last_mouse_pos = QPointF()

        self.bbox_rect = QRectF()
        self.handle_rects = []
        self.rot_handle_rect = QRectF()

        self.draw_grid()

    def set_bed_size(self, w, h):
        self.bed_width = w
        self.bed_height = h
        self.draw_grid()

    def snap_coordinate(self, val):
        if self.snap_to_grid and self.grid_size > 0:
            return round(val / self.grid_size) * self.grid_size
        return val

    def reset_view(self):
        self.resetTransform()
        margin = 30
        self.scene.setSceneRect(-margin, -self.bed_height - margin, self.bed_width + (margin * 2), self.bed_height + (margin * 2))

    def wheelEvent(self, event):
        zoom_in_factor = 1.15
        zoom_out_factor = 1 / zoom_in_factor
        zoom_factor = zoom_in_factor if event.angleDelta().y() > 0 else zoom_out_factor
        self.scale(zoom_factor, zoom_factor)

    def draw_grid(self, polylines=None, is_out_of_bounds=False, is_interacting=False):
        self.scene.clear()

        margin = 30
        self.scene.setSceneRect(-margin, -self.bed_height - margin, self.bed_width + (margin * 2), self.bed_height + (margin * 2))

        # Dynamic Bed Frame
        bed_border_color = QColor("#e74c3c") if is_out_of_bounds else QColor("#34495e")
        bed_rect = QGraphicsRectItem(0, -self.bed_height, self.bed_width, self.bed_height)
        bed_rect.setPen(QPen(bed_border_color, 3 if is_out_of_bounds else 2))
        bed_rect.setBrush(QBrush(QColor("#2c3e50")))
        self.scene.addItem(bed_rect)

        # Grid Lines
        grid_pen = QPen(QColor("#3d566e"), 1, Qt.DotLine)
        step = max(5, int(self.grid_size))
        for x in range(0, int(self.bed_width) + 1, step):
            self.scene.addLine(x, 0, x, -self.bed_height, grid_pen)
        for y in range(0, int(self.bed_height) + 1, step):
            self.scene.addLine(0, -y, self.bed_width, -y, grid_pen)

        # Origin (0,0)
        origin_pen = QPen(QColor("#e74c3c"), 2)
        self.scene.addLine(0, 0, 15, 0, origin_pen)
        self.scene.addLine(0, 0, 0, -15, origin_pen)

        # Render transformed polylines (remains visible even during active drag/resize)
        if polylines:
            path_color = QColor("#e74c3c") if is_out_of_bounds else QColor("#2ecc71")
            path_pen = QPen(path_color, 1.8 if is_out_of_bounds else 1.5)
            for poly in polylines:
                for i in range(len(poly) - 1):
                    x1, y1 = poly[i]
                    x2, y2 = poly[i + 1]
                    self.scene.addLine(x1, -y1, x2, -y2, path_pen)

        # Bounding Box, Handles, and Rotation Node
        if polylines:
            all_x = [pt[0] for poly in polylines for pt in poly]
            all_y = [pt[1] for poly in polylines for pt in poly]
            if all_x and all_y:
                bx_min, bx_max = min(all_x), max(all_x)
                by_min, by_max = min(all_y), max(all_y)
                
                bw = bx_max - bx_min
                bh = by_max - by_min
                self.bbox_rect = QRectF(bx_min, by_min, bw, bh)

                box_pen = QPen(QColor("#f1c40f"), 1.8, Qt.DashLine)
                self.scene.addRect(bx_min, -by_max, bw, bh, box_pen)

                # Resize Corner Handles
                hs = 6.0
                corners = [
                    (bx_min, by_max),
                    (bx_max, by_max),
                    (bx_max, by_min),
                    (bx_min, by_min)
                ]

                self.handle_rects = []
                handle_pen = QPen(QColor("#ffffff"), 1)
                handle_brush = QBrush(QColor("#e67e22"))

                for cx_h, cy_h in corners:
                    h_rect = QRectF(cx_h - (hs/2), -cy_h - (hs/2), hs, hs)
                    self.handle_rects.append(h_rect)
                    self.scene.addRect(h_rect, handle_pen, handle_brush)

                # Top Rotation Handle Node
                mid_x = bx_min + (bw / 2.0)
                stem_top_y = by_max + 20.0
                
                stem_pen = QPen(QColor("#f1c40f"), 1.5)
                self.scene.addLine(mid_x, -by_max, mid_x, -stem_top_y, stem_pen)

                rot_hs = 8.0
                self.rot_handle_rect = QRectF(mid_x - (rot_hs / 2), -stem_top_y - (rot_hs / 2), rot_hs, rot_hs)
                rot_brush = QBrush(QColor("#3498db"))
                self.scene.addEllipse(self.rot_handle_rect, handle_pen, rot_brush)

        # Center Anchor Marker
        ax, ay = self.anchor_point.x(), self.anchor_point.y()
        anchor_pen = QPen(QColor("#f1c40f"), 2)
        self.scene.addLine(ax - 10, -ay, ax + 10, -ay, anchor_pen)
        self.scene.addLine(ax, -ay - 10, ax, -ay + 10, anchor_pen)
        self.scene.addEllipse(ax - 5, -ay - 5, 10, 10, anchor_pen)

    def mousePressEvent(self, event):
        if event.button() == Qt.LeftButton:
            scene_pos = self.mapToScene(event.pos())
            rx, ry = scene_pos.x(), scene_pos.y()

            # Check top rotation node click
            if self.rot_handle_rect.contains(rx, ry):
                self.is_rotating_image = True
                event.accept()
                return

            # Check corner resize handle clicks
            self.resize_handle_idx = -1
            for idx, h_rect in enumerate(self.handle_rects):
                if h_rect.contains(rx, ry):
                    self.resize_handle_idx = idx
                    self.is_resizing_image = True
                    break

            if not self.is_resizing_image:
                self.is_dragging_image = True
                self.update_anchor_from_mouse(event.pos())

        elif event.button() == Qt.RightButton:
            self.is_panning_canvas = True
            self.last_mouse_pos = event.pos()
            self.setCursor(Qt.ClosedHandCursor)

        super().mousePressEvent(event)

    def mouseMoveEvent(self, event):
        scene_pos = self.mapToScene(event.pos())
        rx, ry = scene_pos.x(), -scene_pos.y()

        if self.is_rotating_image:
            cx = self.anchor_point.x()
            cy = self.anchor_point.y()

            angle_rad = math.atan2(ry - cy, rx - cx)
            angle_deg = (math.degrees(angle_rad) - 90.0) % 360.0
            if angle_deg < 0:
                angle_deg += 360.0

            self.parent_gui.spin_rotation.blockSignals(True)
            self.parent_gui.spin_rotation.setValue(round(angle_deg, 1))
            self.parent_gui.spin_rotation.blockSignals(False)
            self.parent_gui.update_preview(is_interacting=True)

        elif self.is_resizing_image:
            cx = self.anchor_point.x()
            cy = self.anchor_point.y()

            new_w = abs(rx - cx) * 2.0
            new_h = abs(ry - cy) * 2.0

            self.parent_gui.update_dimensions_from_resize(new_w, new_h, is_live=True)

        elif self.is_dragging_image:
            self.update_anchor_from_mouse(event.pos())

        elif self.is_panning_canvas:
            delta = event.pos() - self.last_mouse_pos
            self.last_mouse_pos = event.pos()
            self.horizontalScrollBar().setValue(self.horizontalScrollBar().value() - delta.x())
            self.verticalScrollBar().setValue(self.verticalScrollBar().value() - delta.y())

        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event):
        if event.button() == Qt.LeftButton:
            if self.is_rotating_image:
                self.is_rotating_image = False
                self.parent_gui.update_preview(is_interacting=False)

            if self.is_resizing_image:
                self.is_resizing_image = False
                scene_pos = self.mapToScene(event.pos())
                rx, ry = scene_pos.x(), -scene_pos.y()

                cx = self.anchor_point.x()
                cy = self.anchor_point.y()

                new_w = abs(rx - cx) * 2.0
                new_h = abs(ry - cy) * 2.0

                self.parent_gui.update_dimensions_from_resize(new_w, new_h, is_live=False)

            if self.is_dragging_image:
                self.is_dragging_image = False
                self.parent_gui.update_preview(is_interacting=False)

        elif event.button() == Qt.RightButton:
            self.is_panning_canvas = False
            self.setCursor(Qt.ArrowCursor)

        super().mouseReleaseEvent(event)

    def update_anchor_from_mouse(self, pos):
        scene_pos = self.mapToScene(pos)
        raw_x = scene_pos.x()
        raw_y = -scene_pos.y()

        snapped_x = self.snap_coordinate(raw_x)
        snapped_y = self.snap_coordinate(raw_y)

        self.anchor_point = QPointF(snapped_x, snapped_y)
        self.parent_gui.update_anchor_inputs(snapped_x, snapped_y)


# ==========================================================
# 3. MAIN PYQT5 APPLICATION WINDOW
# ==========================================================
class MainWindow(QWidget):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("Arduino GRBL Pen Plotter Suite")
        self.resize(1250, 950)

        self.svg_file_path = None
        self.converted_gcode = ""
        self.serial_conn = None
        self.is_drawing_valid = True

        self.init_ui()
        self.apply_styles()

    def init_ui(self):
        main_layout = QHBoxLayout(self)
        splitter = QSplitter(Qt.Horizontal)

        # --------------------------------------------------
        # LEFT PANEL: Controls & Settings
        # --------------------------------------------------
        left_widget = QWidget()
        left_layout = QVBoxLayout(left_widget)
        left_layout.setContentsMargins(5, 5, 5, 5)

        # File Selection
        file_group = QGroupBox("SVG File Loader")
        file_layout = QHBoxLayout(file_group)
        self.file_path_input = QLineEdit()
        self.file_path_input.setReadOnly(True)
        self.file_path_input.setPlaceholderText("Select vector file...")
        btn_browse = QPushButton("Browse")
        btn_browse.clicked.connect(self.browse_svg)
        file_layout.addWidget(self.file_path_input)
        file_layout.addWidget(btn_browse)
        left_layout.addWidget(file_group)

        # Machine Bed Configuration Group
        bed_group = QGroupBox("Machine Bed & Grid")
        bed_layout = QVBoxLayout(bed_group)

        bed_dims = QHBoxLayout()
        bed_dims.addWidget(QLabel("Bed Width:"))
        self.spin_bed_w = QDoubleSpinBox()
        self.spin_bed_w.setRange(50.0, 2000.0)
        self.spin_bed_w.setValue(420.0)
        self.spin_bed_w.valueChanged.connect(self.on_bed_dimensions_changed)
        bed_dims.addWidget(self.spin_bed_w)

        bed_dims.addWidget(QLabel("Height:"))
        self.spin_bed_h = QDoubleSpinBox()
        self.spin_bed_h.setRange(50.0, 2000.0)
        self.spin_bed_h.setValue(297.0)
        self.spin_bed_h.valueChanged.connect(self.on_bed_dimensions_changed)
        bed_dims.addWidget(self.spin_bed_h)
        bed_layout.addLayout(bed_dims)

        grid_row = QHBoxLayout()
        self.check_snap = QCheckBox("Snap to Grid")
        self.check_snap.setChecked(True)
        self.check_snap.stateChanged.connect(self.on_grid_settings_changed)
        grid_row.addWidget(self.check_snap)

        grid_row.addWidget(QLabel("Grid Size:"))
        self.spin_grid = QDoubleSpinBox()
        self.spin_grid.setRange(1.0, 100.0)
        self.spin_grid.setValue(10.0)
        self.spin_grid.valueChanged.connect(self.on_grid_settings_changed)
        grid_row.addWidget(self.spin_grid)
        bed_layout.addLayout(grid_row)

        left_layout.addWidget(bed_group)

        # Anchor Position Group
        anchor_group = QGroupBox("Center Anchor Position")
        anchor_layout = QHBoxLayout(anchor_group)
        anchor_layout.addWidget(QLabel("X:"))
        self.spin_anchor_x = QDoubleSpinBox()
        self.spin_anchor_x.setRange(-500, 2500)
        self.spin_anchor_x.setValue(210.0)
        self.spin_anchor_x.valueChanged.connect(self.on_anchor_spin_changed)
        anchor_layout.addWidget(self.spin_anchor_x)

        anchor_layout.addWidget(QLabel("Y:"))
        self.spin_anchor_y = QDoubleSpinBox()
        self.spin_anchor_y.setRange(-500, 2500)
        self.spin_anchor_y.setValue(148.5)
        self.spin_anchor_y.valueChanged.connect(self.on_anchor_spin_changed)
        anchor_layout.addWidget(self.spin_anchor_y)
        left_layout.addWidget(anchor_group)

        # Scale & Dimensions Group
        dim_group = QGroupBox("Print Dimensions & Scaling")
        dim_layout = QVBoxLayout(dim_group)

        paper_layout = QHBoxLayout()
        paper_layout.addWidget(QLabel("Preset:"))
        self.combo_paper = QComboBox()
        self.combo_paper.addItems(["Custom / Free", "1:1 (Original)", "A6", "A5", "A4", "A3"])
        self.combo_paper.currentIndexChanged.connect(self.on_paper_preset_changed)
        paper_layout.addWidget(self.combo_paper)
        dim_layout.addLayout(paper_layout)

        custom_dim_layout = QHBoxLayout()
        custom_dim_layout.addWidget(QLabel("Width:"))
        self.spin_width = QDoubleSpinBox()
        self.spin_width.setRange(0.0, 2000.0)
        self.spin_width.setValue(0.0)
        self.spin_width.valueChanged.connect(self.update_preview)
        custom_dim_layout.addWidget(self.spin_width)

        custom_dim_layout.addWidget(QLabel("Height:"))
        self.spin_height = QDoubleSpinBox()
        self.spin_height.setRange(0.0, 2000.0)
        self.spin_height.setValue(0.0)
        self.spin_height.valueChanged.connect(self.update_preview)
        custom_dim_layout.addWidget(self.spin_height)
        dim_layout.addLayout(custom_dim_layout)

        self.check_aspect = QCheckBox("Lock Aspect Ratio")
        self.check_aspect.setChecked(True)
        self.check_aspect.stateChanged.connect(self.update_preview)
        dim_layout.addWidget(self.check_aspect)

        left_layout.addWidget(dim_group)

        # Vector Optimization & Hatching
        pen_group = QGroupBox("Vector & Hatching Fill")
        pen_layout = QVBoxLayout(pen_group)

        tip_layout = QHBoxLayout()
        tip_layout.addWidget(QLabel("Pen Tip Size:"))
        self.spin_tip = QDoubleSpinBox()
        self.spin_tip.setRange(0.1, 10.0)
        self.spin_tip.setValue(0.4)
        self.spin_tip.setSingleStep(0.1)
        self.spin_tip.valueChanged.connect(self.update_preview)
        tip_layout.addWidget(self.spin_tip)
        pen_layout.addLayout(tip_layout)

        fill_row = QHBoxLayout()
        self.check_fill = QCheckBox("Fill Solid Shapes (Hatch)")
        self.check_fill.setChecked(True)
        self.check_fill.stateChanged.connect(self.update_preview)
        fill_row.addWidget(self.check_fill)

        self.combo_quality = QComboBox()
        self.combo_quality.addItems(["Auto", "High", "Medium", "Low"])
        self.combo_quality.currentIndexChanged.connect(self.update_preview)
        fill_row.addWidget(self.combo_quality)
        pen_layout.addLayout(fill_row)

        left_layout.addWidget(pen_group)

        # Rotation & Mirror Group
        transform_group = QGroupBox("Rotation & Mirror")
        transform_layout = QVBoxLayout(transform_group)

        rot_row = QHBoxLayout()
        rot_row.addWidget(QLabel("Angle:"))
        self.spin_rotation = QDoubleSpinBox()
        self.spin_rotation.setRange(0.0, 360.0)
        self.spin_rotation.setValue(0.0)
        self.spin_rotation.setSingleStep(15.0)
        self.spin_rotation.valueChanged.connect(self.update_preview)
        rot_row.addWidget(self.spin_rotation)
        transform_layout.addLayout(rot_row)

        mirror_row = QHBoxLayout()
        self.check_mirror_h = QCheckBox("Flip Horizontal")
        self.check_mirror_h.stateChanged.connect(self.update_preview)
        self.check_mirror_v = QCheckBox("Flip Vertical")
        self.check_mirror_v.stateChanged.connect(self.update_preview)
        mirror_row.addWidget(self.check_mirror_h)
        mirror_row.addWidget(self.check_mirror_v)
        transform_layout.addLayout(mirror_row)

        left_layout.addWidget(transform_group)

        # GRBL Speed Settings
        grbl_group = QGroupBox("GRBL Speeds")
        grbl_layout = QHBoxLayout(grbl_group)
        grbl_layout.addWidget(QLabel("Draw:"))
        self.spin_feed = QSpinBox()
        self.spin_feed.setRange(100, 10000)
        self.spin_feed.setValue(2000)
        self.spin_feed.valueChanged.connect(self.update_preview)
        grbl_layout.addWidget(self.spin_feed)

        grbl_layout.addWidget(QLabel("Travel:"))
        self.spin_travel = QSpinBox()
        self.spin_travel.setRange(100, 10000)
        self.spin_travel.setValue(3000)
        self.spin_travel.valueChanged.connect(self.update_preview)
        grbl_layout.addWidget(self.spin_travel)
        left_layout.addWidget(grbl_group)

        # Status & Time
        self.lbl_status = QLabel("Status: Ready")
        self.lbl_status.setStyleSheet("color: #2ecc71; font-weight: bold;")
        left_layout.addWidget(self.lbl_status)

        self.lbl_est_time = QLabel("Estimated Print Time: 0m 0s")
        self.lbl_est_time.setStyleSheet("color: #f1c40f; font-weight: bold;")
        left_layout.addWidget(self.lbl_est_time)

        self.btn_convert = QPushButton("Generate G-Code")
        self.btn_convert.setFixedHeight(38)
        self.btn_convert.clicked.connect(self.convert_svg)
        left_layout.addWidget(self.btn_convert)

        # Serial Connection Group
        serial_group = QGroupBox("Arduino Serial Control")
        serial_layout = QVBoxLayout(serial_group)
        port_row = QHBoxLayout()
        self.combo_ports = QComboBox()
        btn_refresh_ports = QPushButton("Scan")
        btn_refresh_ports.clicked.connect(self.refresh_serial_ports)
        port_row.addWidget(self.combo_ports)
        port_row.addWidget(btn_refresh_ports)
        serial_layout.addLayout(port_row)

        conn_row = QHBoxLayout()
        self.btn_connect = QPushButton("Connect")
        self.btn_connect.clicked.connect(self.toggle_serial)
        self.btn_send = QPushButton("Stream to Arduino")
        self.btn_send.setEnabled(False)
        self.btn_send.clicked.connect(self.send_gcode_to_arduino)
        conn_row.addWidget(self.btn_connect)
        conn_row.addWidget(self.btn_send)
        serial_layout.addLayout(conn_row)
        left_layout.addWidget(serial_group)

        # --------------------------------------------------
        # RIGHT PANEL: Preview Canvas & G-Code Output
        # --------------------------------------------------
        right_widget = QWidget()
        right_layout = QVBoxLayout(right_widget)

        top_canvas_bar = QHBoxLayout()
        top_canvas_bar.addWidget(QLabel("Visualizer (Top Node: Rotate | Corners: Resize | Left-Click: Move | Right-Click: Pan):"))
        btn_reset_view = QPushButton("Reset View")
        btn_reset_view.setFixedWidth(100)
        btn_reset_view.clicked.connect(lambda: self.bed_view.reset_view())
        top_canvas_bar.addWidget(btn_reset_view)
        right_layout.addLayout(top_canvas_bar)

        self.bed_view = BedView(self)
        right_layout.addWidget(self.bed_view, stretch=2)

        right_layout.addWidget(QLabel("G-Code Output Preview:"))
        self.gcode_text = QTextEdit()
        self.gcode_text.setFont(QFont("Courier", 9))
        right_layout.addWidget(self.gcode_text, stretch=1)

        splitter.addWidget(left_widget)
        splitter.addWidget(right_widget)
        splitter.setSizes([480, 770])

        main_layout.addWidget(splitter)
        self.refresh_serial_ports()

    # --------------------------------------------------
    # UI EVENT HANDLERS & LOGIC
    # --------------------------------------------------
    def browse_svg(self):
        file_path, _ = QFileDialog.getOpenFileName(self, "Select SVG File", "", "SVG Files (*.svg)")
        if file_path:
            self.svg_file_path = file_path
            self.file_path_input.setText(file_path)
            self.update_preview()

    def on_bed_dimensions_changed(self):
        bw = self.spin_bed_w.value()
        bh = self.spin_bed_h.value()
        self.bed_view.set_bed_size(bw, bh)

        self.spin_anchor_x.setValue(bw / 2.0)
        self.spin_anchor_y.setValue(bh / 2.0)
        self.update_preview()

    def update_dimensions_from_resize(self, new_w, new_h, is_live=False):
        self.spin_width.blockSignals(True)
        self.spin_height.blockSignals(True)
        self.spin_width.setValue(round(new_w, 1))
        self.spin_height.setValue(round(new_h, 1))
        self.spin_width.blockSignals(False)
        self.spin_height.blockSignals(False)
        self.update_preview(is_interacting=is_live)

    def on_paper_preset_changed(self):
        preset = self.combo_paper.currentText()
        if preset in SVGToGCodeConverter.PAPER_SIZES:
            pw, ph = SVGToGCodeConverter.PAPER_SIZES[preset]
            self.spin_width.blockSignals(True)
            self.spin_height.blockSignals(True)
            self.spin_width.setValue(pw)
            self.spin_height.setValue(ph)
            self.spin_width.blockSignals(False)
            self.spin_height.blockSignals(False)
        elif preset in ["1:1 (Original)", "Custom / Free"]:
            self.spin_width.blockSignals(True)
            self.spin_height.blockSignals(True)
            self.spin_width.setValue(0.0)
            self.spin_height.setValue(0.0)
            self.spin_width.blockSignals(False)
            self.spin_height.blockSignals(False)
        self.update_preview()

    def on_grid_settings_changed(self):
        self.bed_view.snap_to_grid = self.check_snap.isChecked()
        self.bed_view.grid_size = self.spin_grid.value()
        self.bed_view.draw_grid()
        self.update_preview()

    def update_anchor_inputs(self, x, y):
        self.spin_anchor_x.blockSignals(True)
        self.spin_anchor_y.blockSignals(True)
        self.spin_anchor_x.setValue(x)
        self.spin_anchor_y.setValue(y)
        self.spin_anchor_x.blockSignals(False)
        self.spin_anchor_y.blockSignals(False)
        self.update_preview(is_interacting=self.bed_view.is_dragging_image)

    def on_anchor_spin_changed(self):
        x = self.spin_anchor_x.value()
        y = self.spin_anchor_y.value()
        self.bed_view.anchor_point = QPointF(x, y)
        self.update_preview()

    def update_preview(self, is_interacting=False):
        if not self.svg_file_path:
            self.bed_view.draw_grid()
            self.lbl_est_time.setText("Estimated Print Time: 0m 0s")
            return

        try:
            should_fill = self.check_fill.isChecked() and not is_interacting

            converter = SVGToGCodeConverter(
                feed_rate=self.spin_feed.value(),
                travel_rate=self.spin_travel.value(),
                pen_tip_size=self.spin_tip.value(),
                fill_shapes=should_fill,
                quality_preset=self.combo_quality.currentText()
            )
            polylines = converter.parse_svg(self.svg_file_path)
            anchor = (self.spin_anchor_x.value(), self.spin_anchor_y.value())
            paper = self.combo_paper.currentText()

            transformed = converter.transform_points(
                polylines,
                anchor_center=anchor,
                rotation_deg=self.spin_rotation.value(),
                mirror_h=self.check_mirror_h.isChecked(),
                mirror_v=self.check_mirror_v.isChecked(),
                custom_width=self.spin_width.value(),
                custom_height=self.spin_height.value(),
                keep_aspect_ratio=self.check_aspect.isChecked(),
                target_paper_size=paper
            )

            self.is_drawing_valid = converter.check_bounds(
                transformed, self.bed_view.bed_width, self.bed_view.bed_height
            )

            _, time_str = converter.calculate_estimated_time(transformed)
            self.lbl_est_time.setText(f"Estimated Print Time: {time_str}")

            if self.is_drawing_valid:
                self.lbl_status.setText("Status: Ready to Print")
                self.lbl_status.setStyleSheet("color: #2ecc71; font-weight: bold;")
            else:
                self.lbl_status.setText("Status: OUT OF BOUNDS!")
                self.lbl_status.setStyleSheet("color: #e74c3c; font-weight: bold;")

            self.bed_view.draw_grid(
                transformed,
                is_out_of_bounds=not self.is_drawing_valid,
                is_interacting=is_interacting
            )
        except Exception as e:
            print(f"Preview update error: {e}")

    def convert_svg(self):
        if not self.svg_file_path:
            QMessageBox.warning(self, "Warning", "Please select an SVG file first!")
            return

        if not self.is_drawing_valid:
            QMessageBox.critical(self, "Error", "Cannot print! Drawing extends outside the bed border.")
            return

        try:
            converter = SVGToGCodeConverter(
                feed_rate=self.spin_feed.value(),
                travel_rate=self.spin_travel.value(),
                pen_tip_size=self.spin_tip.value(),
                fill_shapes=self.check_fill.isChecked(),
                quality_preset=self.combo_quality.currentText()
            )

            polylines = converter.parse_svg(self.svg_file_path)
            anchor = (self.spin_anchor_x.value(), self.spin_anchor_y.value())
            paper = self.combo_paper.currentText()

            transformed = converter.transform_points(
                polylines,
                anchor_center=anchor,
                rotation_deg=self.spin_rotation.value(),
                mirror_h=self.check_mirror_h.isChecked(),
                mirror_v=self.check_mirror_v.isChecked(),
                custom_width=self.spin_width.value(),
                custom_height=self.spin_height.value(),
                keep_aspect_ratio=self.check_aspect.isChecked(),
                target_paper_size=paper
            )
            self.converted_gcode = converter.generate_gcode(transformed)

            self.gcode_text.setText(self.converted_gcode)
            self.bed_view.draw_grid(transformed, is_out_of_bounds=False)

            QMessageBox.information(self, "Success", "G-Code successfully generated!")
        except Exception as e:
            QMessageBox.critical(self, "Error", f"Failed to convert:\n{str(e)}")

    def refresh_serial_ports(self):
        self.combo_ports.clear()
        ports = serial.tools.list_ports.comports()
        for port in ports:
            self.combo_ports.addItem(port.device)

    def toggle_serial(self):
        if self.serial_conn and self.serial_conn.is_open:
            self.serial_conn.close()
            self.serial_conn = None
            self.btn_connect.setText("Connect")
            self.btn_send.setEnabled(False)
            QMessageBox.information(self, "Serial", "Disconnected.")
        else:
            port = self.combo_ports.currentText()
            if not port:
                QMessageBox.warning(self, "Warning", "No serial port selected!")
                return
            try:
                self.serial_conn = serial.Serial(port, 115200, timeout=2)
                self.btn_connect.setText("Disconnect")
                self.btn_send.setEnabled(True)
                QMessageBox.information(self, "Serial", f"Connected to {port}!")
            except Exception as e:
                QMessageBox.critical(self, "Error", f"Connection failed:\n{str(e)}")

    def send_gcode_to_arduino(self):
        if not self.serial_conn or not self.serial_conn.is_open:
            QMessageBox.warning(self, "Warning", "Serial port not connected!")
            return

        if not self.is_drawing_valid or not self.converted_gcode:
            QMessageBox.critical(self, "Error", "Invalid drawing or no G-Code ready.")
            return

        lines = self.converted_gcode.split("\n")
        for line in lines:
            clean_line = line.split(";")[0].strip()
            if clean_line:
                self.serial_conn.write(f"{clean_line}\n".encode())
                _ = self.serial_conn.readline().decode().strip()

        QMessageBox.information(self, "Finished", "G-Code streamed to Arduino!")

    def apply_styles(self):
        self.setStyleSheet("""
            QWidget {
                background-color: #12181b;
                color: #e0e6ed;
                font-family: Segoe UI, sans-serif;
                font-size: 13px;
            }
            QGroupBox {
                border: 1px solid #2c3e50;
                border-radius: 6px;
                margin-top: 8px;
                font-weight: bold;
                color: #3498db;
            }
            QGroupBox::title {
                subcontrol-origin: margin;
                left: 10px;
                padding: 0 4px;
            }
            QPushButton {
                background-color: #2980b9;
                border: none;
                border-radius: 4px;
                padding: 5px 10px;
                font-weight: bold;
                color: #ffffff;
            }
            QPushButton:hover {
                background-color: #3498db;
            }
            QPushButton:disabled {
                background-color: #4f5b66;
                color: #95a5a6;
            }
            QLineEdit, QSpinBox, QDoubleSpinBox, QComboBox, QTextEdit {
                background-color: #1b262c;
                border: 1px solid #2c3e50;
                border-radius: 4px;
                padding: 3px;
                color: #ffffff;
            }
            QCheckBox {
                spacing: 6px;
                color: #ecf0f1;
            }
        """)


# ==========================================================
# 4. ENTRY POINT
# ==========================================================
if __name__ == "__main__":
    app = QApplication(sys.argv)
    window = MainWindow()
    window.show()
    sys.exit(app.exec_())