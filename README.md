# Pen Plotter G-Code Editor

A high-performance **Rust** desktop application for GRBL-based pen plotters featuring a **LaserGRBL-inspired UI**, built-in **PNG / JPEG → Vector (SVG) → G-Code** pipeline, interactive bed layout canvas, editable G-code workspace, and direct GRBL serial streaming.

## Features

- **Raster Image → Vector (PNG / JPEG / BMP / WebP → SVG)**:
  - Side-by-side Original vs Processed B&W preview
  - 5 pen-plotter vectorization modes:
    1. **Vectorize (Outline Contours)** — sub-pixel Marching Squares + optional solid hatch fill
    2. **Edge Trace (Line Art)** — Sobel gradient + non-maximum suppression
    3. **Centerline (Single-Stroke)** — Zhang-Suen skeleton thinning
    4. **Line-to-Line (Horizontal Hatch)** — bidirectional scanlines
    5. **Cross-Hatch Shading (Photo)** — 4-level tonal hatching (`0° / 45° / -45° / 90°`)
  - Brightness, Contrast, Threshold + Auto Otsu, Denoise Blur, Invert, Chaikin smoothing, and Ramer-Douglas-Peucker simplification
  - Export intermediate vector files directly to `.svg` (or open existing `.svg` files)
- **Pen Plotter G-Code Editor & Optimizer**:
  - Pen actuator modes: **Servo PWM (`M3 S0` / `M3 S90`)**, **Z-Axis Stepper (`G0/G1 Z`)**, or **Combined Servo + Z**
  - Nearest-neighbor path order optimization (with stroke reversal) to minimize pen-up travel
  - Editable G-Code tab with live re-parsing back onto the 2D visualizer
  - Paper presets (`A6`, `A5`, `A4`, `A3`, `1:1`, `Custom / Free`), rotation, mirroring, and bed bounds validation
- **LaserGRBL-Inspired Plotter Control UI**:
  - Top COM Port / Baud / Connect toolbar and `Plot / Hold / Resume / Stop / Frame` job controls
  - Live GRBL status badge (`Idle / Run / Hold / ALARM`), X/Y/Z DRO readout, and interactive G-code console
  - 3×3 directional Jog Pad, step/feed controls, and dedicated **Pen UP / Pen DOWN / Pen Tap Test** controls
  - GPU-accelerated 2D bed visualizer with mm grid, rapid travel toggle, drag/resize/rotate handles, and stroke-by-stroke simulation scrubber

## Build & Run

```powershell
cargo run --release
```
