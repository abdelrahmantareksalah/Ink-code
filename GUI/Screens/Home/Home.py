import sys
import numpy as np
import serial
import serial.tools.list_ports
from svgpathtools import svg2paths

from PyQt5.QtCore import Qt, QPointF
from PyQt5.QtGui import QColor, QFont, QPen, QBrush
from PyQt5.QtWidgets import (
    QApplication,
    QComboBox,
    QDoubleSpinBox,
    QFileDialog,
    QFrame,
    QGraphicsItem,
    QGraphicsRectItem,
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
)


# ==========================================================
# 1. SVG TO G-CODE CONVERTER LOGIC
# ==========================================================
class SVGToGCodeConverter:
    PAPER_SIZES = {
        "A6": (105.0, 148.0),
        "A5": (148.0, 210.0),
        "A4": (210.0, 297.0),
        "A3": (297.0, 420.0),
    }

    def __init__(self, feed_rate=2000, travel_rate=3000, pen_up_cmd="M5 S0", pen_down_cmd="M3 S1000", samples=15):
        self.feed_rate = feed_rate
        self.travel_rate = travel_rate
        self.pen_up = pen_up_cmd
        self.pen_down = pen_down_cmd
        self.samples = samples

    def parse_svg(self, svg_file):
        paths, _ = svg2paths(svg_file)
        polylines = []

        for path in paths:
            polyline = []
            for segment in path:
                for t in np.linspace(0, 1, self.samples):
                    pt = segment.point(t)
                    polyline.append((float(pt.real), float(pt.imag)))
            if polyline:
                polylines.append(polyline)

        return polylines

    def transform_points(self, polylines, anchor_top_right=(0.0, 0.0), target_paper_size="1:1 (No Scaling)", margin=10.0):
        all_x = [pt[0] for poly in polylines for pt in poly]
        all_y = [pt[1] for poly in polylines for pt in poly]

        if not all_x or not all_y:
            return []

        min_x, max_x = min(all_x), max(all_x)
        min_y, max_y = min(all_y), max(all_y)

        svg_w = (max_x - min_x) or 1.0
        svg_h = (max_y - min_y) or 1.0

        scale_x, scale_y = 1.0, 1.0

        if target_paper_size in self.PAPER_SIZES:
            paper_w, paper_h = self.PAPER_SIZES[target_paper_size]
            usable_w = max(1.0, paper_w - (2 * margin))
            usable_h = max(1.0, paper_h - (2 * margin))

            uniform_scale = min(usable_w / svg_w, usable_h / svg_h)
            scale_x, scale_y = uniform_scale, uniform_scale

        anchor_x, anchor_y = anchor_top_right

        transformed = []
        for polyline in polylines:
            new_poly = []
            for x, y in polyline:
                rel_x_from_right = x - max_x
                rel_y_from_top = y - min_y

                scaled_rel_x = rel_x_from_right * scale_x
                scaled_rel_y = rel_y_from_top * scale_y

                tx = anchor_x + scaled_rel_x
                ty = anchor_y - scaled_rel_y

                new_poly.append((round(tx, 2), round(ty, 2)))
            transformed.append(new_poly)

        return transformed

    def generate_gcode(self, transformed_polylines):
        lines = [
            "; --- Generated for Arduino UNO (GRBL / Laser) ---",
            "G21 ; Set units to millimeters",
            "G90 ; Absolute coordinates",
            f"{self.pen_up} ; Lift Pen / Laser OFF",
            "G4 P0.2 ; Dwell 200ms\n",
        ]

        for i, poly in enumerate(transformed_polylines):
            lines.append(f"; --- Path #{i + 1} ---")
            start_x, start_y = poly[0]

            lines.append(f"G0 X{start_x:.2f} Y{start_y:.2f} F{self.travel_rate}")
            lines.append(f"{self.pen_down} ; Lower Pen / Laser ON")
            lines.append("G4 P0.15 ; Pause 150ms")

            for x, y in poly[1:]:
                lines.append(f"G1 X{x:.2f} Y{y:.2f} F{self.feed_rate}")

            lines.append(f"{self.pen_up} ; Lift Pen / Laser OFF\n")

        lines.extend([
            "; --- End of Job ---",
            f"{self.pen_up}",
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

        self.setRenderHint(self.renderHints())
        self.setViewportUpdateMode(QGraphicsView.FullViewportUpdate)

        self.bed_width = 300  # Default Bed width mm
        self.bed_height = 200  # Default Bed height mm

        self.anchor_point = QPointF(150.0, 100.0)
        self.draw_grid()

    def set_bed_size(self, w, h):
        self.bed_width = w
        self.bed_height = h
        self.draw_grid()

    def draw_grid(self, polylines=None):
        self.scene.clear()

        # Canvas bounds with margin
        margin = 30
        self.scene.setSceneRect(-margin, -self.bed_height - margin, self.bed_width + (margin * 2), self.bed_height + (margin * 2))

        # Bed frame
        bed_rect = QGraphicsRectItem(0, -self.bed_height, self.bed_width, self.bed_height)
        bed_rect.setPen(QPen(QColor("#34495e"), 2))
        bed_rect.setBrush(QBrush(QColor("#2c3e50")))
        self.scene.addItem(bed_rect)

        # Draw grid lines (every 20mm)
        grid_pen = QPen(QColor("#3d566e"), 1, Qt.DotLine)
        for x in range(0, int(self.bed_width) + 1, 20):
            self.scene.addLine(x, 0, x, -self.bed_height, grid_pen)
        for y in range(0, int(self.bed_height) + 1, 20):
            self.scene.addLine(0, -y, self.bed_width, -y, grid_pen)

        # Draw origin (0,0) indicator
        origin_pen = QPen(QColor("#e74c3c"), 2)
        self.scene.addLine(0, 0, 15, 0, origin_pen)
        self.scene.addLine(0, 0, 0, -15, origin_pen)

        # Render transformed polylines if available
        if polylines:
            path_pen = QPen(QColor("#2ecc71"), 1.5)
            for poly in polylines:
                for i in range(len(poly) - 1):
                    x1, y1 = poly[i]
                    x2, y2 = poly[i + 1]
                    # Invert Y for QGraphicsScene (Up is negative Y)
                    self.scene.addLine(x1, -y1, x2, -y2, path_pen)

        # Render Top-Right Anchor Point Indicator (Target Marker)
        ax, ay = self.anchor_point.x(), self.anchor_point.y()
        anchor_pen = QPen(QColor("#f1c40f"), 2)
        self.scene.addLine(ax - 8, -ay, ax + 8, -ay, anchor_pen)
        self.scene.addLine(ax, -ay - 8, ax, -ay + 8, anchor_pen)
        self.scene.addEllipse(ax - 4, -ay - 4, 8, 8, anchor_pen)

    def mousePressEvent(self, event):
        scene_pos = self.mapToScene(event.pos())
        x = max(0.0, min(float(scene_pos.x()), float(self.bed_width)))
        y = max(0.0, min(-float(scene_pos.y()), float(self.bed_height)))

        self.anchor_point = QPointF(x, y)
        self.parent_gui.update_anchor_inputs(x, y)
        super().mousePressEvent(event)


# ==========================================================
# 3. MAIN PYQT5 APPLICATION WINDOW
# ==========================================================
class MainWindow(QWidget):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("Arduino GRBL Plotter - SVG Converter & Controller")
        self.resize(1100, 700)

        self.svg_file_path = None
        self.converted_gcode = ""
        self.serial_conn = None

        self.init_ui()
        self.apply_styles()

    def init_ui(self):
        main_layout = QHBoxLayout(self)

        # Splitter for adjustable panel layout
        splitter = QSplitter(Qt.Horizontal)

        # --------------------------------------------------
        # LEFT PANEL: Controls & Settings
        # --------------------------------------------------
        left_widget = QWidget()
        left_layout = QVBoxLayout(left_widget)

        # 1. File Selection Group
        file_group = QGroupBox("1. Select SVG File")
        file_layout = QHBoxLayout(file_group)
        self.file_path_input = QLineEdit()
        self.file_path_input.setReadOnly(True)
        self.file_path_input.setPlaceholderText("No SVG file loaded...")
        btn_browse = QPushButton("Browse")
        btn_browse.clicked.connect(self.browse_svg)
        file_layout.addWidget(self.file_path_input)
        file_layout.addWidget(btn_browse)
        left_layout.addWidget(file_group)

        # 2. Position & Anchor Options Group
        anchor_group = QGroupBox("2. Top-Right Anchor Position (mm)")
        anchor_layout = QHBoxLayout(anchor_group)

        anchor_layout.addWidget(QLabel("Anchor X:"))
        self.spin_anchor_x = QDoubleSpinBox()
        self.spin_anchor_x.setRange(0, 1000)
        self.spin_anchor_x.setValue(150.0)
        self.spin_anchor_x.valueChanged.connect(self.on_anchor_spin_changed)
        anchor_layout.addWidget(self.spin_anchor_x)

        anchor_layout.addWidget(QLabel("Anchor Y:"))
        self.spin_anchor_y = QDoubleSpinBox()
        self.spin_anchor_y.setRange(0, 1000)
        self.spin_anchor_y.setValue(100.0)
        self.spin_anchor_y.valueChanged.connect(self.on_anchor_spin_changed)
        anchor_layout.addWidget(self.spin_anchor_y)

        left_layout.addWidget(anchor_group)

        # 3. Paper Scaling Options
        scale_group = QGroupBox("3. Paper Preset Scaling")
        scale_layout = QVBoxLayout(scale_group)

        self.combo_paper = QComboBox()
        self.combo_paper.addItems(["1:1 (No Scaling)", "A6", "A5", "A4", "A3"])
        self.combo_paper.currentIndexChanged.connect(self.update_preview)
        scale_layout.addWidget(self.combo_paper)
        left_layout.addWidget(scale_group)

        # 4. GRBL Motor Settings
        grbl_group = QGroupBox("4. GRBL Speeds & Commands")
        grbl_layout = QVBoxLayout(grbl_group)

        speed_layout = QHBoxLayout()
        speed_layout.addWidget(QLabel("Draw Speed:"))
        self.spin_feed = QSpinBox()
        self.spin_feed.setRange(100, 10000)
        self.spin_feed.setValue(2000)
        speed_layout.addWidget(self.spin_feed)

        speed_layout.addWidget(QLabel("Travel Speed:"))
        self.spin_travel = QSpinBox()
        self.spin_travel.setRange(100, 10000)
        self.spin_travel.setValue(3000)
        speed_layout.addWidget(self.spin_travel)
        grbl_layout.addLayout(speed_layout)

        left_layout.addWidget(grbl_group)

        # Convert Action Button
        self.btn_convert = QPushButton("Convert to G-Code")
        self.btn_convert.setFixedHeight(40)
        self.btn_convert.clicked.connect(self.convert_svg)
        left_layout.addWidget(self.btn_convert)

        # 5. Serial Connection & Direct Streaming
        serial_group = QGroupBox("5. Arduino UNO Serial Control")
        serial_layout = QVBoxLayout(serial_group)

        port_layout = QHBoxLayout()
        self.combo_ports = QComboBox()
        btn_refresh_ports = QPushButton("Refresh Ports")
        btn_refresh_ports.clicked.connect(self.refresh_serial_ports)
        port_layout.addWidget(self.combo_ports)
        port_layout.addWidget(btn_refresh_ports)
        serial_layout.addLayout(port_layout)

        conn_layout = QHBoxLayout()
        self.btn_connect = QPushButton("Connect Serial")
        self.btn_connect.clicked.connect(self.toggle_serial)
        self.btn_send = QPushButton("Send G-Code to Arduino")
        self.btn_send.setEnabled(False)
        self.btn_send.clicked.connect(self.send_gcode_to_arduino)
        conn_layout.addWidget(self.btn_connect)
        conn_layout.addWidget(self.btn_send)
        serial_layout.addLayout(conn_layout)

        left_layout.addWidget(serial_group)

        # --------------------------------------------------
        # RIGHT PANEL: Preview Canvas & G-Code Output
        # --------------------------------------------------
        right_widget = QWidget()
        right_layout = QVBoxLayout(right_widget)

        right_layout.addWidget(QLabel("Bed Visualizer (Click bed to set Top-Right Anchor):"))
        self.bed_view = BedView(self)
        right_layout.addWidget(self.bed_view, stretch=2)

        right_layout.addWidget(QLabel("G-Code Output Preview:"))
        self.gcode_text = QTextEdit()
        self.gcode_text.setFont(QFont("Courier", 9))
        right_layout.addWidget(self.gcode_text, stretch=1)

        # Add panels to splitter
        splitter.addWidget(left_widget)
        splitter.addWidget(right_widget)
        splitter.setSizes([420, 680])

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

    def update_anchor_inputs(self, x, y):
        self.spin_anchor_x.blockSignals(True)
        self.spin_anchor_y.blockSignals(True)
        self.spin_anchor_x.setValue(x)
        self.spin_anchor_y.setValue(y)
        self.spin_anchor_x.blockSignals(False)
        self.spin_anchor_y.blockSignals(False)
        self.update_preview()

    def on_anchor_spin_changed(self):
        x = self.spin_anchor_x.value()
        y = self.spin_anchor_y.value()
        self.bed_view.anchor_point = QPointF(x, y)
        self.update_preview()

    def update_preview(self):
        if not self.svg_file_path:
            self.bed_view.draw_grid()
            return

        try:
            converter = SVGToGCodeConverter(samples=15)
            polylines = converter.parse_svg(self.svg_file_path)
            anchor = (self.spin_anchor_x.value(), self.spin_anchor_y.value())
            paper = self.combo_paper.currentText()

            transformed = converter.transform_points(polylines, anchor_top_right=anchor, target_paper_size=paper)
            self.bed_view.draw_grid(transformed)
        except Exception as e:
            print(f"Preview update error: {e}")

    def convert_svg(self):
        if not self.svg_file_path:
            QMessageBox.warning(self, "Warning", "Please select an SVG file first!")
            return

        try:
            converter = SVGToGCodeConverter(
                feed_rate=self.spin_feed.value(),
                travel_rate=self.spin_travel.value()
            )

            polylines = converter.parse_svg(self.svg_file_path)
            anchor = (self.spin_anchor_x.value(), self.spin_anchor_y.value())
            paper = self.combo_paper.currentText()

            transformed = converter.transform_points(polylines, anchor_top_right=anchor, target_paper_size=paper)
            self.converted_gcode = converter.generate_gcode(transformed)

            self.gcode_text.setText(self.converted_gcode)
            self.bed_view.draw_grid(transformed)

            QMessageBox.information(self, "Success", "SVG successfully converted to G-Code!")
        except Exception as e:
            QMessageBox.critical(self, "Error", f"Failed to convert SVG:\n{str(e)}")

    def refresh_serial_ports(self):
        self.combo_ports.clear()
        ports = serial.tools.list_ports.comports()
        for port in ports:
            self.combo_ports.addItem(port.device)

    def toggle_serial(self):
        if self.serial_conn and self.serial_conn.is_open:
            self.serial_conn.close()
            self.serial_conn = None
            self.btn_connect.setText("Connect Serial")
            self.btn_send.setEnabled(False)
            QMessageBox.information(self, "Serial", "Disconnected from Serial Port.")
        else:
            port = self.combo_ports.currentText()
            if not port:
                QMessageBox.warning(self, "Warning", "No COM/Serial port selected!")
                return
            try:
                self.serial_conn = serial.Serial(port, 115200, timeout=2)
                self.btn_connect.setText("Disconnect")
                self.btn_send.setEnabled(True)
                QMessageBox.information(self, "Serial", f"Connected to {port} at 115200 Baud!")
            except Exception as e:
                QMessageBox.critical(self, "Error", f"Could not open serial port:\n{str(e)}")

    def send_gcode_to_arduino(self):
        if not self.serial_conn or not self.serial_conn.is_open:
            QMessageBox.warning(self, "Warning", "Serial port is not connected!")
            return

        if not self.converted_gcode:
            QMessageBox.warning(self, "Warning", "No G-Code generated to send!")
            return

        lines = self.converted_gcode.split("\n")
        for line in lines:
            clean_line = line.split(";")[0].strip()
            if clean_line:
                self.serial_conn.write(f"{clean_line}\n".encode())
                # Wait for GRBL 'ok' response
                response = self.serial_conn.readline().decode().strip()

        QMessageBox.information(self, "Streaming Finished", "G-Code successfully sent to Arduino GRBL!")

    def apply_styles(self):
        self.setStyleSheet("""
            QWidget {
                background-color: #1e272c;
                color: #ecf0f1;
                font-family: Segoe UI, sans-serif;
            }
            QGroupBox {
                border: 1px solid #34495e;
                border-radius: 5px;
                margin-top: 10px;
                font-weight: bold;
            }
            QGroupBox::title {
                subcontrol-origin: margin;
                left: 10px;
                padding: 0 5px;
                color: #3498db;
            }
            QPushButton {
                background-color: #2980b9;
                border: none;
                border-radius: 4px;
                padding: 6px;
                font-weight: bold;
            }
            QPushButton:hover {
                background-color: #3498db;
            }
            QPushButton:disabled {
                background-color: #7f8c8d;
            }
            QLineEdit, QSpinBox, QDoubleSpinBox, QComboBox, QTextEdit {
                background-color: #2c3e50;
                border: 1px solid #34495e;
                border-radius: 3px;
                padding: 4px;
                color: #ffffff;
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