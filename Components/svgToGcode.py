import numpy as np
from svgpathtools import svg2paths


class SVGToGCodeConverter:
    # Standard ISO Paper Dimensions (Width x Height in mm)
    PAPER_SIZES = {
        "A6": (105.0, 148.0),
        "A5": (148.0, 210.0),
        "A4": (210.0, 297.0),
        "A3": (297.0, 420.0),
    }

    def __init__(
        self,
        feed_rate=2000,         # Drawing feedrate in mm/min
        travel_rate=3000,       # Pen UP travel feedrate in mm/min
        pen_up_cmd="M5 S0",     # GRBL Laser/Servo Pen UP command
        pen_down_cmd="M3 S1000", # GRBL Laser/Servo Pen DOWN command
        samples_per_segment=15  # Density of curve discretization
    ):
        self.feed_rate = feed_rate
        self.travel_rate = travel_rate
        self.pen_up = pen_up_cmd
        self.pen_down = pen_down_cmd
        self.samples = samples_per_segment

    def parse_svg(self, svg_file):
        """Phase 1: Extract discrete (X, Y) points from SVG paths."""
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

    def transform_points(
        self,
        polylines,
        anchor_top_right=None,  # Tuple (X, Y) or None (defaults to 0,0)
        target_paper_size=None, # Preset string: "A6", "A5", "A4", "A3" or None
        margin=10.0             # Margin in mm applied when paper scale is selected
    ):
        """Phase 2: Apply top-right anchor positioning and optional paper-size scaling."""
        all_x = [pt[0] for poly in polylines for pt in poly]
        all_y = [pt[1] for poly in polylines for pt in poly]

        if not all_x or not all_y:
            return []

        min_x, max_x = min(all_x), max(all_x)
        min_y, max_y = min(all_y), max(all_y)

        svg_w = (max_x - min_x) or 1.0
        svg_h = (max_y - min_y) or 1.0

        # --- 1. Handle Optional Paper Scaling ---
        scale_x = 1.0
        scale_y = 1.0

        if target_paper_size and target_paper_size.upper() in self.PAPER_SIZES:
            paper_w, paper_h = self.PAPER_SIZES[target_paper_size.upper()]
            usable_w = paper_w - (2 * margin)
            usable_h = paper_h - (2 * margin)

            # Uniform scale to fit target paper dimensions
            uniform_scale = min(usable_w / svg_w, usable_h / svg_h)
            scale_x = uniform_scale
            scale_y = uniform_scale

        # --- 2. Calculate Top-Right Alignment Offsets ---
        # After scaling, the width and height of the bounding box become:
        effective_w = svg_w * scale_x
        effective_h = svg_h * scale_y

        if anchor_top_right is not None:
            anchor_x, anchor_y = anchor_top_right
        else:
            # If no anchor selected, default so top-right is at (0, 0)
            anchor_x, anchor_y = 4.0, 4.0

        transformed = []
        for polyline in polylines:
            new_poly = []
            for x, y in polyline:
                # 1. Normalize relative to top-right of original SVG bounding box
                # (max_x - x) gives distance leftward from original right edge
                # (y - min_y) gives distance downward from original top edge
                rel_x_from_right = x - max_x
                rel_y_from_top = y - min_y

                # 2. Apply scale
                scaled_rel_x = rel_x_from_right * scale_x
                scaled_rel_y = rel_y_from_top * scale_y

                # 3. Translate to requested Top-Right Anchor point
                # SVG Y axis is inverted relative to CNC Y axis
                tx = anchor_x + scaled_rel_x
                ty = anchor_y - scaled_rel_y

                new_poly.append((round(tx, 2), round(ty, 2)))
            transformed.append(new_poly)

        return transformed

    def generate_gcode(self, transformed_polylines):
        """Phase 3: Generate GRBL / Laser compatible G-Code stream."""
        lines = [
            "; --- Generated for Arduino UNO (GRBL / Laser) ---",
            "G21 ; Set units to millimeters",
            "G90 ; Set positioning to absolute",
            f"{self.pen_up} ; Lift Pen / Turn off Laser",
            "G4 P0.2 ; Dwell 200ms\n"
        ]

        for i, poly in enumerate(transformed_polylines):
            lines.append(f"; --- Path #{i + 1} ---")
            start_x, start_y = poly[0]

            # Move to start position (Pen UP)
            lines.append(f"G0 X{start_x:.2f} Y{start_y:.2f} F{self.travel_rate}")
            lines.append(f"{self.pen_down} ; Lower Pen / Turn on Laser")
            lines.append("G4 P0.15 ; Wait 150ms for pen motion")

            # Draw lines
            for x, y in poly[1:]:
                lines.append(f"G1 X{x:.2f} Y{y:.2f} F{self.feed_rate}")

            # Raise Pen
            lines.append(f"{self.pen_up} ; Lift Pen / Turn off Laser\n")

        # Footer
        lines.extend([
            "; --- End of Job ---",
            f"{self.pen_up}",
            "G0 X0 Y0 F3000 ; Return to home origin",
            "M84 ; Disable motors"
        ])

        return "\n".join(lines)

    def convert(self, input_svg, output_gcode, anchor_top_right=None, paper_size=None):
        polylines = self.parse_svg(input_svg)
        transformed = self.transform_points(
            polylines,
            anchor_top_right=anchor_top_right,
            target_paper_size=paper_size
        )
        gcode_str = self.generate_gcode(transformed)

        with open(output_gcode, "w") as f:
            f.write(gcode_str)

        print(f"Successfully generated '{output_gcode}'!")