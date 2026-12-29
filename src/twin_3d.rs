use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText, Sense, Stroke, StrokeKind, Vec2};
use eframe::glow::{self, HasContext};

use crate::glb_loader::{load_glb_scene, GlbScene};
use crate::types::ToolpathSegment;

const VERT_SRC: &str = r#"#version 330 core
layout (location = 0) in vec3 a_pos;
layout (location = 1) in vec3 a_norm;
layout (location = 2) in vec3 a_col;

uniform mat4 u_mvp;
uniform vec3 u_offset;

out vec3 v_norm;
out vec3 v_col;

void main() {
    gl_Position = u_mvp * vec4(a_pos + u_offset, 1.0);
    v_norm = a_norm;
    v_col = a_col;
}
"#;

const FRAG_SRC: &str = r#"#version 330 core
in vec3 v_norm;
in vec3 v_col;
out vec4 frag_color;

void main() {
    vec3 n = normalize(v_norm);
    vec3 l1 = normalize(vec3(0.45, 0.85, 0.55));
    vec3 l2 = normalize(vec3(-0.6, 0.35, -0.5));
    float d1 = max(dot(n, l1), 0.0);
    float d2 = max(dot(n, l2), 0.0) * 0.35;
    float hemi = 0.28 + 0.14 * n.y;
    vec3 lit = v_col * (hemi + 0.68 * d1 + d2);
    frag_color = vec4(clamp(lit, 0.0, 1.0), 1.0);
}
"#;

const LINE_VERT_SRC: &str = r#"#version 330 core
layout (location = 0) in vec3 a_pos;
layout (location = 1) in vec3 a_col;

uniform mat4 u_mvp;
out vec3 v_col;

void main() {
    gl_Position = u_mvp * vec4(a_pos, 1.0);
    v_col = a_col;
}
"#;

const LINE_FRAG_SRC: &str = r#"#version 330 core
in vec3 v_col;
out vec4 frag_color;

void main() {
    frag_color = vec4(v_col, 1.0);
}
"#;

struct GlGroupBuffer {
    vao: glow::VertexArray,
    _vbo: glow::Buffer,
    _ebo: glow::Buffer,
    index_count: i32,
}

struct GlTwinResources {
    mesh_prog: glow::Program,
    u_mvp_loc: Option<glow::UniformLocation>,
    u_offset_loc: Option<glow::UniformLocation>,
    groups: Vec<GlGroupBuffer>,

    line_prog: glow::Program,
    line_mvp_loc: Option<glow::UniformLocation>,
    line_vao: glow::VertexArray,
    line_vbo: glow::Buffer,
    paper_vao: glow::VertexArray,
    paper_vbo: glow::Buffer,
}

impl GlTwinResources {
    unsafe fn new(gl: &glow::Context, scene: &GlbScene) -> Result<Self, String> {
        let mesh_prog = compile_program(gl, VERT_SRC, FRAG_SRC)?;
        let u_mvp_loc = gl.get_uniform_location(mesh_prog, "u_mvp");
        let u_offset_loc = gl.get_uniform_location(mesh_prog, "u_offset");

        let mut groups = Vec::with_capacity(4);
        for g in &scene.groups {
            let vao = gl.create_vertex_array()?;
            let vbo = gl.create_buffer()?;
            let ebo = gl.create_buffer()?;

            gl.bind_vertex_array(Some(vao));

            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                bytemuck_f32(&g.vertices),
                glow::STATIC_DRAW,
            );

            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
            gl.buffer_data_u8_slice(
                glow::ELEMENT_ARRAY_BUFFER,
                bytemuck_u32(&g.indices),
                glow::STATIC_DRAW,
            );

            let stride = (9 * std::mem::size_of::<f32>()) as i32;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(
                1,
                3,
                glow::FLOAT,
                false,
                stride,
                (3 * std::mem::size_of::<f32>()) as i32,
            );
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(
                2,
                3,
                glow::FLOAT,
                false,
                stride,
                (6 * std::mem::size_of::<f32>()) as i32,
            );

            gl.bind_vertex_array(None);

            groups.push(GlGroupBuffer {
                vao,
                _vbo: vbo,
                _ebo: ebo,
                index_count: g.indices.len() as i32,
            });
        }

        let line_prog = compile_program(gl, LINE_VERT_SRC, LINE_FRAG_SRC)?;
        let line_mvp_loc = gl.get_uniform_location(line_prog, "u_mvp");
        let line_vao = gl.create_vertex_array()?;
        let line_vbo = gl.create_buffer()?;

        gl.bind_vertex_array(Some(line_vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(line_vbo));
        let lstride = (6 * std::mem::size_of::<f32>()) as i32;
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, lstride, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_f32(
            1,
            3,
            glow::FLOAT,
            false,
            lstride,
            (3 * std::mem::size_of::<f32>()) as i32,
        );
        gl.bind_vertex_array(None);

        let paper_vao = gl.create_vertex_array()?;
        let paper_vbo = gl.create_buffer()?;
        gl.bind_vertex_array(Some(paper_vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(paper_vbo));
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, lstride, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_f32(
            1,
            3,
            glow::FLOAT,
            false,
            lstride,
            (3 * std::mem::size_of::<f32>()) as i32,
        );
        gl.bind_vertex_array(None);

        Ok(Self {
            mesh_prog,
            u_mvp_loc,
            u_offset_loc,
            groups,
            line_prog,
            line_mvp_loc,
            line_vao,
            line_vbo,
            paper_vao,
            paper_vbo,
        })
    }
}

unsafe fn compile_program(
    gl: &glow::Context,
    vert_src: &str,
    frag_src: &str,
) -> Result<glow::Program, String> {
    let vs = gl.create_shader(glow::VERTEX_SHADER)?;
    gl.shader_source(vs, vert_src);
    gl.compile_shader(vs);
    if !gl.get_shader_compile_status(vs) {
        let log = gl.get_shader_info_log(vs);
        gl.delete_shader(vs);
        return Err(format!("Vertex shader error: {log}"));
    }

    let fs = gl.create_shader(glow::FRAGMENT_SHADER)?;
    gl.shader_source(fs, frag_src);
    gl.compile_shader(fs);
    if !gl.get_shader_compile_status(fs) {
        let log = gl.get_shader_info_log(fs);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        return Err(format!("Fragment shader error: {log}"));
    }

    let prog = gl.create_program()?;
    gl.attach_shader(prog, vs);
    gl.attach_shader(prog, fs);
    gl.link_program(prog);
    gl.delete_shader(vs);
    gl.delete_shader(fs);
    if !gl.get_program_link_status(prog) {
        let log = gl.get_program_info_log(prog);
        gl.delete_program(prog);
        return Err(format!("Program link error: {log}"));
    }
    Ok(prog)
}

fn bytemuck_f32(slice: &[f32]) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(slice.as_ptr() as *const u8, std::mem::size_of_val(slice))
    }
}

fn bytemuck_u32(slice: &[u32]) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(slice.as_ptr() as *const u8, std::mem::size_of_val(slice))
    }
}

fn mul_m4(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = a[0 * 4 + r] * b[c * 4 + 0]
                + a[1 * 4 + r] * b[c * 4 + 1]
                + a[2 * 4 + r] * b[c * 4 + 2]
                + a[3 * 4 + r] * b[c * 4 + 3];
        }
    }
    out
}

fn perspective_m4(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> [f32; 16] {
    let f = 1.0 / (0.5 * fov_y_rad).tan();
    let nf = 1.0 / (near - far);
    [
        f / aspect.max(0.01),
        0.0,
        0.0,
        0.0,
        0.0,
        f,
        0.0,
        0.0,
        0.0,
        0.0,
        (far + near) * nf,
        -1.0,
        0.0,
        0.0,
        2.0 * far * near * nf,
        0.0,
    ]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = dot3(a, a).sqrt().max(1e-8);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn look_at_m4(eye: [f32; 3], center: [f32; 3], up: [f32; 3]) -> [f32; 16] {
    let f = norm3(sub3(center, eye));
    let s = norm3(cross3(f, up));
    let u = cross3(s, f);
    [
        s[0],
        u[0],
        -f[0],
        0.0,
        s[1],
        u[1],
        -f[1],
        0.0,
        s[2],
        u[2],
        -f[2],
        0.0,
        -dot3(s, eye),
        -dot3(u, eye),
        dot3(f, eye),
        1.0,
    ]
}

pub struct Twin3dViewer {
    pub show_toolpath: bool,
    pub show_travel: bool,
    pub show_grid: bool,
    pub show_frame: bool,
    pub preview_mode: bool,
    pub preview_x_mm: f32,
    pub preview_y_mm: f32,
    pub preview_pen_down: bool,

    yaw: f32,
    pitch: f32,
    distance: f32,
    default_distance: f32,
    target: [f32; 3],

    scene: Option<Arc<GlbScene>>,
    load_error: Option<String>,
    gl_res: Arc<Mutex<Option<GlTwinResources>>>,
    written_strokes: Vec<((f32, f32), (f32, f32))>,
    last_pen_pos: Option<(f32, f32)>,
}

impl Default for Twin3dViewer {
    fn default() -> Self {
        let mut candidates = vec![
            PathBuf::from("assets/3d/plotter_raw.glb"),
            PathBuf::from("assets/3d/plotter.glb"),
        ];
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("assets/3d/plotter_raw.glb"));
                candidates.push(dir.join("assets/3d/plotter.glb"));
                candidates.push(dir.join("../../assets/3d/plotter_raw.glb"));
                candidates.push(dir.join("../../assets/3d/plotter.glb"));
            }
        }

        let mut scene = None;
        let mut load_error = None;
        let mut target = [0.0f32, 0.05, 0.0];
        let mut distance = 0.85f32;

        if let Some(path) = candidates.into_iter().find(|p| p.exists()) {
            match load_glb_scene(&path) {
                Ok(s) => {
                    target = [
                        0.5 * (s.bbox_min[0] + s.bbox_max[0]),
                        0.5 * (s.bbox_min[1] + s.bbox_max[1]),
                        0.5 * (s.bbox_min[2] + s.bbox_max[2]),
                    ];
                    let dx = s.bbox_max[0] - s.bbox_min[0];
                    let dy = s.bbox_max[1] - s.bbox_min[1];
                    let dz = s.bbox_max[2] - s.bbox_min[2];
                    let diag = (dx * dx + dy * dy + dz * dz).sqrt();
                    distance = (diag * 1.15).max(0.3);
                    scene = Some(Arc::new(s));
                }
                Err(e) => load_error = Some(e),
            }
        } else {
            load_error = Some("No GLB found in assets/3d/plotter_raw.glb".into());
        }

        Self {
            show_toolpath: true,
            show_travel: false,
            show_grid: true,
            show_frame: true,
            preview_mode: false,
            preview_x_mm: 0.0,
            preview_y_mm: 0.0,
            preview_pen_down: false,
            yaw: 0.75,
            pitch: 0.52,
            distance,
            default_distance: distance,
            target,
            scene,
            load_error,
            gl_res: Arc::new(Mutex::new(None)),
            written_strokes: Vec::new(),
            last_pen_pos: None,
        }
    }
}

impl Twin3dViewer {
    fn reset_camera(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw;
        self.pitch = pitch;
        self.distance = self.default_distance;
        if let Some(ref s) = self.scene {
            self.target = [
                0.5 * (s.bbox_min[0] + s.bbox_max[0]),
                0.5 * (s.bbox_min[1] + s.bbox_max[1]),
                0.5 * (s.bbox_min[2] + s.bbox_max[2]),
            ];
        }
    }

    pub fn draw_sidebar(
        &mut self,
        ui: &mut egui::Ui,
        live_x_mm: f32,
        live_y_mm: f32,
        live_pen_down: bool,
        grbl_status: &str,
        bed_w_mm: f32,
        bed_h_mm: f32,
    ) {
        let (disp_x, disp_y, disp_pen) = if self.preview_mode {
            (self.preview_x_mm, self.preview_y_mm, self.preview_pen_down)
        } else {
            (live_x_mm, live_y_mm, live_pen_down)
        };

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading(RichText::new("3D Digital Twin").strong());
            ui.label(
                RichText::new("CoreXY A3 Live Assembly")
                    .size(11.5)
                    .color(Color32::GRAY),
            );
            ui.add_space(8.0);

            // Card 1: Live Position & Pen State
            egui::Frame::group(ui.style())
                .corner_radius(6.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("MACHINE STATE").size(11.0).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let badge = if self.preview_mode {
                                ("PREVIEW", Color32::from_rgb(230, 165, 50))
                            } else {
                                (grbl_status, Color32::from_rgb(70, 175, 240))
                            };
                            ui.label(
                                RichText::new(badge.0)
                                    .size(11.0)
                                    .strong()
                                    .color(badge.1),
                            );
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("X {:6.1}", disp_x))
                                .monospace()
                                .size(16.0)
                                .strong(),
                        );
                        ui.label(RichText::new("mm").size(11.0).color(Color32::GRAY));
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!("Y {:6.1}", disp_y))
                                .monospace()
                                .size(16.0)
                                .strong(),
                        );
                        ui.label(RichText::new("mm").size(11.0).color(Color32::GRAY));
                    });
                    ui.add_space(4.0);
                    let (pen_lbl, pen_col) = if disp_pen {
                        ("● PEN DOWN", Color32::from_rgb(50, 190, 110))
                    } else {
                        ("○ PEN UP", Color32::from_rgb(225, 160, 45))
                    };
                    ui.label(RichText::new(pen_lbl).strong().size(12.0).color(pen_col));
                });

            ui.add_space(8.0);

            // Card 2: Camera Presets
            egui::Frame::group(ui.style())
                .corner_radius(6.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.label(RichText::new("CAMERA VIEW").size(11.0).strong());
                    ui.add_space(4.0);
                    ui.columns(2, |cols| {
                        if cols[0].button("Isometric").clicked() {
                            self.reset_camera(0.75, 0.52);
                        }
                        if cols[1].button("Top").clicked() {
                            self.reset_camera(0.0, 1.48);
                        }
                    });
                    ui.add_space(3.0);
                    ui.columns(2, |cols| {
                        if cols[0].button("Front").clicked() {
                            self.reset_camera(0.0, 0.12);
                        }
                        if cols[1].button("Side").clicked() {
                            self.reset_camera(1.57, 0.12);
                        }
                    });
                });

            ui.add_space(8.0);

            // Card 3: Display Layers
            egui::Frame::group(ui.style())
                .corner_radius(6.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.label(RichText::new("DISPLAY LAYERS").size(11.0).strong());
                    ui.add_space(4.0);
                    ui.checkbox(&mut self.show_toolpath, "Toolpath (G1 Draw)");
                    ui.checkbox(&mut self.show_travel, "Rapid Travel (G0)");
                    ui.checkbox(&mut self.show_grid, "Bed Outline & 50mm Grid");
                    ui.checkbox(&mut self.show_frame, "Machine Frame");
                    ui.add_space(4.0);
                    if ui.button("Clear Written Ink").clicked() {
                        self.written_strokes.clear();
                        self.last_pen_pos = None;
                    }
                });

            ui.add_space(8.0);

            // Card 4: Offline Preview Jog
            egui::Frame::group(ui.style())
                .corner_radius(6.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.checkbox(&mut self.preview_mode, "Preview Jog (Offline Test)");
                    if self.preview_mode {
                        ui.add_space(4.0);
                        ui.add(
                            egui::Slider::new(&mut self.preview_x_mm, 0.0..=bed_w_mm.max(10.0))
                                .text("X (mm)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.preview_y_mm, 0.0..=bed_h_mm.max(10.0))
                                .text("Y (mm)"),
                        );
                        ui.checkbox(&mut self.preview_pen_down, "Pen Down");
                        if ui.button("Home (0, 0)").clicked() {
                            self.preview_x_mm = 0.0;
                            self.preview_y_mm = 0.0;
                            self.preview_pen_down = false;
                        }
                    }
                });
        });
    }

    pub fn draw_viewport(
        &mut self,
        ui: &mut egui::Ui,
        live_x_mm: f32,
        live_y_mm: f32,
        live_pen_down: bool,
        bed_w_mm: f32,
        bed_h_mm: f32,
        pen_tip_mm: f32,
        sim_progress: f32,
        segments: &[ToolpathSegment],
    ) {
        if let Some(ref err) = self.load_error {
            ui.centered_and_justified(|ui| {
                ui.colored_label(Color32::from_rgb(240, 90, 90), err);
            });
            return;
        }
        let Some(scene) = self.scene.clone() else {
            return;
        };

        let (pos_x_mm, pos_y_mm, pen_down) = if self.preview_mode {
            (self.preview_x_mm, self.preview_y_mm, self.preview_pen_down)
        } else {
            (live_x_mm, live_y_mm, live_pen_down)
        };

        let avail = ui.available_size().max(Vec2::new(100.0, 100.0));
        let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());

        if response.dragged_by(egui::PointerButton::Primary) {
            let delta = response.drag_delta();
            self.yaw -= delta.x * 0.008;
            self.pitch = (self.pitch + delta.y * 0.008).clamp(-1.48, 1.52);
        }
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            let delta = response.drag_delta();
            let pan_scale = self.distance * 0.0014;
            let right = [self.yaw.cos(), 0.0, -self.yaw.sin()];
            self.target[0] -= right[0] * delta.x * pan_scale;
            self.target[2] -= right[2] * delta.x * pan_scale;
            self.target[1] += delta.y * pan_scale;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                self.distance = (self.distance * (1.0 - scroll * 0.0015)).clamp(0.12, 4.0);
            }
        }

        let painter = ui.painter();
        painter.rect_filled(rect, 6.0, Color32::from_rgb(14, 18, 25));
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0_f32, Color32::from_rgb(42, 50, 64)),
            StrokeKind::Inside,
        );

        let eye = [
            self.target[0] + self.distance * self.pitch.cos() * self.yaw.sin(),
            self.target[1] + self.distance * self.pitch.sin(),
            self.target[2] + self.distance * self.pitch.cos() * self.yaw.cos(),
        ];
        let view = look_at_m4(eye, self.target, [0.0, 1.0, 0.0]);
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
        let proj = perspective_m4(42.0_f32.to_radians(), aspect, 0.01, 20.0);
        let mvp = mul_m4(&proj, &view);

        let frame_cx = 0.5 * (scene.bbox_min[0] + scene.bbox_max[0]);
        let frame_cz = 0.5 * (scene.bbox_min[2] + scene.bbox_max[2]);
        let dir_x = if scene.pen_home[2] > frame_cz { -1.0 } else { 1.0 };
        let dir_y = if scene.pen_home[0] > frame_cx { -1.0 } else { 1.0 };

        let dx_m = pos_x_mm * 0.001 * dir_x;
        let dy_m = pos_y_mm * 0.001 * dir_y;
        let dz_m = if pen_down { 0.0 } else { 0.008 };

        let offsets: [[f32; 3]; 4] = [
            [0.0, 0.0, 0.0],
            [0.0, 0.0, dx_m],
            [dy_m, 0.0, dx_m],
            [dy_m, dz_m, dx_m],
        ];

        let mut line_verts: Vec<f32> = Vec::new();
        let mut tri_verts: Vec<f32> = Vec::new();
        let bed_cx = scene.pen_home[0];
        let bed_y = scene.pen_home[1];
        let bed_cz = scene.pen_home[2];
        let map_mm = |xmm: f32, ymm: f32, y_lift: f32| -> [f32; 3] {
            [
                bed_cx + ymm * 0.001 * dir_y,
                bed_y + y_lift,
                bed_cz + xmm * 0.001 * dir_x,
            ]
        };

        // Record live pen-down ink strokes
        if pen_down {
            if let Some(prev) = self.last_pen_pos {
                let d = (pos_x_mm - prev.0).hypot(pos_y_mm - prev.1);
                if d >= 0.25 && d <= 150.0 {
                    if self.written_strokes.len() >= 15000 {
                        self.written_strokes.remove(0);
                    }
                    self.written_strokes.push((prev, (pos_x_mm, pos_y_mm)));
                    self.last_pen_pos = Some((pos_x_mm, pos_y_mm));
                }
            } else {
                self.last_pen_pos = Some((pos_x_mm, pos_y_mm));
            }
        } else {
            self.last_pen_pos = None;
        }

        // White paper sheet (2 triangles)
        {
            let p00 = map_mm(0.0, 0.0, -0.0004);
            let p10 = map_mm(bed_w_mm, 0.0, -0.0004);
            let p11 = map_mm(bed_w_mm, bed_h_mm, -0.0004);
            let p01 = map_mm(0.0, bed_h_mm, -0.0004);
            let pc = [0.96_f32, 0.96, 0.94];
            for p in [p00, p10, p11, p00, p11, p01] {
                tri_verts.extend_from_slice(&[p[0], p[1], p[2], pc[0], pc[1], pc[2]]);
            }
        }

        // Helper to emit a 3D ink ribbon of exact pen_tip_mm width on the paper
        let half_w_m = (pen_tip_mm.max(0.2) * 0.5) * 0.001;
        let ink_col = [0.06_f32, 0.08, 0.14];
        let mut push_ink = |x0: f32, y0: f32, x1: f32, y1: f32| {
            let a = map_mm(x0, y0, 0.0003);
            let b = map_mm(x1, y1, 0.0003);
            let dx = b[0] - a[0];
            let dz = b[2] - a[2];
            let len = (dx * dx + dz * dz).sqrt();
            if len < 1e-6 {
                return;
            }
            let nx = (-dz / len) * half_w_m;
            let nz = (dx / len) * half_w_m;
            let v0 = [a[0] - nx, a[1], a[2] - nz];
            let v1 = [a[0] + nx, a[1], a[2] + nz];
            let v2 = [b[0] + nx, b[1], b[2] + nz];
            let v3 = [b[0] - nx, b[1], b[2] - nz];
            for v in [v0, v1, v2, v0, v2, v3] {
                tri_verts.extend_from_slice(&[v[0], v[1], v[2], ink_col[0], ink_col[1], ink_col[2]]);
            }
        };

        for &(p0, p1) in &self.written_strokes {
            push_ink(p0.0, p0.1, p1.0, p1.1);
        }

        if sim_progress > 0.0001 && !segments.is_empty() {
            if sim_progress >= 0.9999 {
                for seg in segments {
                    if seg.is_draw {
                        push_ink(
                            seg.from.x as f32,
                            seg.from.y as f32,
                            seg.to.x as f32,
                            seg.to.y as f32,
                        );
                    }
                }
            } else {
                let (active_idx, frac) = crate::ui::canvas::sample_sim_segment(segments, sim_progress);
                for (idx, seg) in segments.iter().enumerate() {
                    if !seg.is_draw {
                        continue;
                    }
                    if idx < active_idx {
                        push_ink(
                            seg.from.x as f32,
                            seg.from.y as f32,
                            seg.to.x as f32,
                            seg.to.y as f32,
                        );
                    } else if idx == active_idx && frac > 0.0 {
                        let f = frac as f64;
                        let tx = seg.from.x + (seg.to.x - seg.from.x) * f;
                        let ty = seg.from.y + (seg.to.y - seg.from.y) * f;
                        push_ink(seg.from.x as f32, seg.from.y as f32, tx as f32, ty as f32);
                    }
                }
            }
        }

        if self.show_grid {
            // Bed outline
            let c00 = map_mm(0.0, 0.0, 0.0);
            let c10 = map_mm(bed_w_mm, 0.0, 0.0);
            let c11 = map_mm(bed_w_mm, bed_h_mm, 0.0);
            let c01 = map_mm(0.0, bed_h_mm, 0.0);
            let bc = [0.38, 0.46, 0.58];
            for [a, b] in [[c00, c10], [c10, c11], [c11, c01], [c01, c00]] {
                line_verts.extend_from_slice(&[a[0], a[1], a[2], bc[0], bc[1], bc[2]]);
                line_verts.extend_from_slice(&[b[0], b[1], b[2], bc[0], bc[1], bc[2]]);
            }

            // 50 mm interior grid
            let gc = [0.16, 0.21, 0.28];
            let mut gx = 50.0;
            while gx < bed_w_mm {
                let a = map_mm(gx, 0.0, 0.0);
                let b = map_mm(gx, bed_h_mm, 0.0);
                line_verts.extend_from_slice(&[a[0], a[1], a[2], gc[0], gc[1], gc[2]]);
                line_verts.extend_from_slice(&[b[0], b[1], b[2], gc[0], gc[1], gc[2]]);
                gx += 50.0;
            }
            let mut gy = 50.0;
            while gy < bed_h_mm {
                let a = map_mm(0.0, gy, 0.0);
                let b = map_mm(bed_w_mm, gy, 0.0);
                line_verts.extend_from_slice(&[a[0], a[1], a[2], gc[0], gc[1], gc[2]]);
                line_verts.extend_from_slice(&[b[0], b[1], b[2], gc[0], gc[1], gc[2]]);
                gy += 50.0;
            }

            // Home (0, 0) RGB axis triad (30 mm)
            let o = map_mm(0.0, 0.0, 0.001);
            let ax = map_mm(30.0, 0.0, 0.001);
            let ay = map_mm(0.0, 30.0, 0.001);
            let az = [o[0], o[1] + 0.030, o[2]];
            line_verts.extend_from_slice(&[o[0], o[1], o[2], 0.95, 0.30, 0.30]);
            line_verts.extend_from_slice(&[ax[0], ax[1], ax[2], 0.95, 0.30, 0.30]);
            line_verts.extend_from_slice(&[o[0], o[1], o[2], 0.30, 0.90, 0.45]);
            line_verts.extend_from_slice(&[ay[0], ay[1], ay[2], 0.30, 0.90, 0.45]);
            line_verts.extend_from_slice(&[o[0], o[1], o[2], 0.35, 0.65, 1.00]);
            line_verts.extend_from_slice(&[az[0], az[1], az[2], 0.35, 0.65, 1.00]);
        }

        if (self.show_toolpath || self.show_travel) && !segments.is_empty() {
            for seg in segments {
                if seg.is_draw && !self.show_toolpath {
                    continue;
                }
                if !seg.is_draw && !self.show_travel {
                    continue;
                }
                let (lift, col) = if seg.is_draw {
                    (0.0006, [0.25, 0.85, 1.0])
                } else {
                    (0.0020, [0.55, 0.42, 0.22])
                };
                let p0 = map_mm(seg.from.x as f32, seg.from.y as f32, lift);
                let p1 = map_mm(seg.to.x as f32, seg.to.y as f32, lift);
                line_verts.extend_from_slice(&[p0[0], p0[1], p0[2], col[0], col[1], col[2]]);
                line_verts.extend_from_slice(&[p1[0], p1[1], p1[2], col[0], col[1], col[2]]);
            }
        }

        let show_frame = self.show_frame;
        let gl_res = self.gl_res.clone();
        let cb = eframe::egui_glow::CallbackFn::new(move |_info, painter| {
            let gl = painter.gl();
            unsafe {
                let mut guard = gl_res.lock().unwrap();
                if guard.is_none() {
                    if let Ok(res) = GlTwinResources::new(gl, &scene) {
                        *guard = Some(res);
                    }
                }
                let Some(res) = guard.as_ref() else {
                    return;
                };

                gl.enable(glow::DEPTH_TEST);
                gl.depth_func(glow::LESS);
                gl.clear(glow::DEPTH_BUFFER_BIT);

                gl.use_program(Some(res.mesh_prog));
                if let Some(ref loc) = res.u_mvp_loc {
                    gl.uniform_matrix_4_f32_slice(Some(loc), false, &mvp);
                }

                for (idx, grp) in res.groups.iter().enumerate() {
                    if idx == 0 && !show_frame {
                        continue;
                    }
                    if grp.index_count == 0 {
                        continue;
                    }
                    if let Some(ref loc) = res.u_offset_loc {
                        let o = offsets[idx];
                        gl.uniform_3_f32(Some(loc), o[0], o[1], o[2]);
                    }
                    gl.bind_vertex_array(Some(grp.vao));
                    gl.draw_elements(glow::TRIANGLES, grp.index_count, glow::UNSIGNED_INT, 0);
                }

                if !tri_verts.is_empty() {
                    gl.use_program(Some(res.line_prog));
                    if let Some(ref loc) = res.line_mvp_loc {
                        gl.uniform_matrix_4_f32_slice(Some(loc), false, &mvp);
                    }
                    gl.bind_vertex_array(Some(res.paper_vao));
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(res.paper_vbo));
                    gl.buffer_data_u8_slice(
                        glow::ARRAY_BUFFER,
                        bytemuck_f32(&tri_verts),
                        glow::DYNAMIC_DRAW,
                    );
                    gl.draw_arrays(glow::TRIANGLES, 0, (tri_verts.len() / 6) as i32);
                }

                if !line_verts.is_empty() {
                    gl.use_program(Some(res.line_prog));
                    if let Some(ref loc) = res.line_mvp_loc {
                        gl.uniform_matrix_4_f32_slice(Some(loc), false, &mvp);
                    }
                    gl.bind_vertex_array(Some(res.line_vao));
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(res.line_vbo));
                    gl.buffer_data_u8_slice(
                        glow::ARRAY_BUFFER,
                        bytemuck_f32(&line_verts),
                        glow::DYNAMIC_DRAW,
                    );
                    gl.draw_arrays(glow::LINES, 0, (line_verts.len() / 6) as i32);
                }

                gl.bind_vertex_array(None);
                gl.use_program(None);
                gl.disable(glow::DEPTH_TEST);
            }
        });

        painter.add(egui::PaintCallback {
            rect,
            callback: Arc::new(cb),
        });

        // Subtle HUD overlays
        let mode_str = if self.preview_mode {
            format!("PREVIEW  |  {:.0} x {:.0} mm", bed_w_mm, bed_h_mm)
        } else {
            format!("LIVE TWIN  |  {:.0} x {:.0} mm", bed_w_mm, bed_h_mm)
        };
        painter.text(
            rect.left_top() + Vec2::new(12.0, 10.0),
            egui::Align2::LEFT_TOP,
            mode_str,
            egui::FontId::monospace(11.5),
            Color32::from_rgb(175, 195, 220),
        );
        painter.text(
            rect.right_bottom() - Vec2::new(12.0, 10.0),
            egui::Align2::RIGHT_BOTTOM,
            "LMB Orbit  ·  RMB Pan  ·  Scroll Zoom",
            egui::FontId::proportional(11.0),
            Color32::from_rgb(130, 145, 168),
        );
    }
}
