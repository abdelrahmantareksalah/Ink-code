<<<<<<< HEAD
# Ink Code

[![Release](https://img.shields.io/github/v/release/abdelrahmantareksalah/Ink-code?display_name=tag&style=flat-square&color=1D4ED8)](https://github.com/abdelrahmantareksalah/Ink-code/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64-059669?style=flat-square)](https://github.com/abdelrahmantareksalah/Ink-code/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust%20%2B%20egui-D97706?style=flat-square)](https://www.rust-lang.org/)
[![GRBL](https://img.shields.io/badge/Firmware-GRBL%201.1-DC2626?style=flat-square)](https://github.com/gnea/grbl)

**Ink Code** is a fast, native **Rust** desktop **GRBL pen plotter G-code sender**, **vector studio**, and **image-to-G-code converter** for Windows. Designed for DIY pen plotters, CoreXY plotters, and CNC drawing machines, Ink Code combines live serial machine control, a built-in drawing & image-vectorization studio, path-optimized G-code generation, and **Stepper Music** in one lightweight app.

---

## Download (Windows 64-bit)

Download the latest standalone Windows installer from the **[Releases](https://github.com/abdelrahmantareksalah/Ink-code/releases/latest)** page (`InkCode-v1.0.0-win64-Setup.exe`) and run it — no Rust toolchain or extra dependencies required.

---

## Key Features

### Control Workspace & GRBL 1.1 Serial Sender
- **Live Serial Connection**: Auto-detect COM ports, selectable baud rates (`115200`, `250000`, `57600`), automatic disconnect detection, and interactive GRBL console with command history.
- **DRO & Machine Status**: Real-time `Idle / Run / Hold / ALARM / Home` badge, X/Y/Z coordinates, feed rate readout, and live limit-switch pin indicators.
- **Jog Pad & Pen Quick Actions**: 3×3 directional jog pad with configurable step (`0.1–50 mm`) and feed speed, plus **Pen UP**, **Pen DOWN**, **Pen Tap Test**, **Frame**, **Home (`$H`)**, **Unlock (`$X`)**, **Zero XY**, and **Resume Last Session (`G92`)**.
- **2D Bed Visualizer & Simulator**: Interactive millimeter bed preview with rapid travel (`G0`) toggle, bounds checking, and stroke-by-stroke simulation scrubber.

### Studio & Image-to-Vector Pipeline (`PNG / JPEG / BMP / WebP / SVG → G-Code`)
- **Built-in Vector & Sketch Studio**: Draw shapes, text, and freehand strokes directly on the bed canvas, or import raster images and `.svg` files.
- **Vector Contours**: Sub-pixel Marching Squares outline tracing with optional solid hatch fill, threshold/contrast/brightness tuning, Chaikin smoothing, and Ramer-Douglas-Peucker simplification.
- **Layout & Paper Presets**: Standard paper sizes (`A6`, `A5`, `A4`, `A3`, `1:1`, `Custom / Free`) with drag, resize, rotation, and mirror handles.

### G-Code Editor, Optimizer & Hardware Support
- **Path Optimizer**: Nearest-neighbor stroke ordering with reversal to minimize pen-up rapid travel time.
- **Flexible Pen Actuators**: Supports **Servo PWM (`M3`/`M5`)**, **Z-Axis Stepper (`G0`/`G1 Z`)**, or **Combined Servo + Z** with configurable dwell delay and kinematic time estimation.
- **End-of-Job Chime & Auto-Home**: Plays a cheerful washing-machine-style finish tune on the stepper motor before returning to origin (`X0 Y0`).
- **Limit Switches Setup**: Live pin test (`X / Y / Z / Probe`), `NO ($5=0)` / `NC ($5=1)` toggle, home corner (`$23`), pull-off (`$27`), and board pinout guide (CNC Shield V3, Arduino Uno, MKS/ESP32).

### Stepper Music (Sing)
- **Interactive Piano & Sequencer**: Compose melodies with octave/sharp/flat/duration controls or load built-in song presets.
- **Live Stepper Piano-Roll**: Real-time frequency-to-feedrate timeline and generated `G91` relative G-code preview.
- **Music File Import**: Convert `.mid` / `.rtttl` / audio files into playable stepper-motor G-code.

---

## Build from Source

Requires [Rust](https://rustup.rs/) (stable):

```powershell
cargo run --release
```

To build the versioned Windows `.exe` installer (`dist\InkCode-v<version>-win64-Setup.exe`):

```powershell
.\build-installer.bat
```
=======
# Ink Code

[![Release](https://img.shields.io/github/v/release/abdelrahmantareksalah/Ink-code?display_name=tag&style=flat-square&color=1D4ED8)](https://github.com/abdelrahmantareksalah/Ink-code/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64-059669?style=flat-square)](https://github.com/abdelrahmantareksalah/Ink-code/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust%20%2B%20egui-D97706?style=flat-square)](https://www.rust-lang.org/)
[![GRBL](https://img.shields.io/badge/Firmware-GRBL%201.1-DC2626?style=flat-square)](https://github.com/gnea/grbl)

**Ink Code** is a fast, native **Rust** desktop **GRBL pen plotter G-code sender**, **vector studio**, and **image-to-G-code converter** for Windows. Designed for DIY pen plotters, CoreXY plotters, and CNC drawing machines, Ink Code combines live serial machine control, a built-in drawing & image-vectorization studio, path-optimized G-code generation, and **Stepper Music** in one lightweight app.

---

## Download (Windows 64-bit)

Download the latest standalone Windows installer from the **[Releases](https://github.com/abdelrahmantareksalah/Ink-code/releases/latest)** page (`InkCode-v1.0.0-win64-Setup.exe`) and run it — no Rust toolchain or extra dependencies required.

---

## Key Features

### Control Workspace & GRBL 1.1 Serial Sender
- **Live Serial Connection**: Auto-detect COM ports, selectable baud rates (`115200`, `250000`, `57600`), automatic disconnect detection, and interactive GRBL console with command history.
- **DRO & Machine Status**: Real-time `Idle / Run / Hold / ALARM / Home` badge, X/Y/Z coordinates, feed rate readout, and live limit-switch pin indicators.
- **Jog Pad & Pen Quick Actions**: 3×3 directional jog pad with configurable step (`0.1–50 mm`) and feed speed, plus **Pen UP**, **Pen DOWN**, **Pen Tap Test**, **Frame**, **Home (`$H`)**, **Unlock (`$X`)**, **Zero XY**, and **Resume Last Session (`G92`)**.
- **2D Bed Visualizer & Simulator**: Interactive millimeter bed preview with rapid travel (`G0`) toggle, bounds checking, and stroke-by-stroke simulation scrubber.

### Studio & Image-to-Vector Pipeline (`PNG / JPEG / BMP / WebP / SVG → G-Code`)
- **Built-in Vector & Sketch Studio**: Draw shapes, text, and freehand strokes directly on the bed canvas, or import raster images and `.svg` files.
- **Vector Contours**: Sub-pixel Marching Squares outline tracing with optional solid hatch fill, threshold/contrast/brightness tuning, Chaikin smoothing, and Ramer-Douglas-Peucker simplification.
- **Layout & Paper Presets**: Standard paper sizes (`A6`, `A5`, `A4`, `A3`, `1:1`, `Custom / Free`) with drag, resize, rotation, and mirror handles.

### G-Code Editor, Optimizer & Hardware Support
- **Path Optimizer**: Nearest-neighbor stroke ordering with reversal to minimize pen-up rapid travel time.
- **Flexible Pen Actuators**: Supports **Servo PWM (`M3`/`M5`)**, **Z-Axis Stepper (`G0`/`G1 Z`)**, or **Combined Servo + Z** with configurable dwell delay and kinematic time estimation.
- **End-of-Job Chime & Auto-Home**: Plays a cheerful washing-machine-style finish tune on the stepper motor before returning to origin (`X0 Y0`).
- **Limit Switches Setup**: Live pin test (`X / Y / Z / Probe`), `NO ($5=0)` / `NC ($5=1)` toggle, home corner (`$23`), pull-off (`$27`), and board pinout guide (CNC Shield V3, Arduino Uno, MKS/ESP32).

### Stepper Music (Sing)
- **Interactive Piano & Sequencer**: Compose melodies with octave/sharp/flat/duration controls or load built-in song presets.
- **Live Stepper Piano-Roll**: Real-time frequency-to-feedrate timeline and generated `G91` relative G-code preview.
- **Music File Import**: Convert `.mid` / `.rtttl` / audio files into playable stepper-motor G-code.

---

## Build from Source

Requires [Rust](https://rustup.rs/) (stable):

```powershell
cargo run --release
```

To build the versioned Windows `.exe` installer (`dist\InkCode-v<version>-win64-Setup.exe`):

```powershell
.\build-installer.bat
```
>>>>>>> 7a130b55e884317b2651f1b64b57c841125448ca
