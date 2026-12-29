use std::collections::VecDeque;
use std::f64::consts::PI;

#[derive(Debug, Clone)]
pub struct PlotterPhysicsParams {
    // 1) Datasheet values — NEMA 17 + DRV8825 + SG90
    pub steps_rev: f64,
    pub step_acc: f64,
    pub i_rated: f64,
    pub t_hold: f64,
    pub t_12v: f64,
    pub j_rotor: f64,

    pub microstep: u32,
    pub v_sup: f64,
    pub i_set: f64,
    pub r_sense: f64,
    pub i_acc: f64,
    pub fstep_max: f64,

    pub servo_rate: f64,
    pub pen_angle: f64,

    // 2) Mechanics
    pub pitch: f64,
    pub teeth: f64,
    pub j_pulley: f64,
    pub mx: f64,
    pub my: f64,
    pub ffx: f64,
    pub ffy: f64,
    pub kbelt: f64,
    pub backlash: f64,
    pub scale_err: f64,
    pub zeta: f64,

    // 3) Circle Drawing Job
    pub cx: f64,
    pub cy: f64,
    pub radius: f64,
    pub feed: f64,
    pub rapid: f64,
    pub acc: f64,
    pub dwell: f64,
}

impl Default for PlotterPhysicsParams {
    fn default() -> Self {
        Self {
            steps_rev: 200.0,
            step_acc: 0.05,
            i_rated: 2.0,
            t_hold: 0.48,
            t_12v: 0.34,
            j_rotor: 57e-7,

            microstep: 16,
            v_sup: 12.0,
            i_set: 1.0,
            r_sense: 0.1,
            i_acc: 0.05,
            fstep_max: 250e3,

            servo_rate: 60.0 / 0.12,
            pen_angle: 30.0,

            pitch: 2e-3,
            teeth: 20.0,
            j_pulley: 2e-6,
            mx: 0.25,
            my: 0.90,
            ffx: 1.5,
            ffy: 3.0,
            kbelt: 4e4,
            backlash: 0.10e-3,
            scale_err: 0.001,
            zeta: 0.2,

            cx: 100.0,
            cy: 100.0,
            radius: 40.0,
            feed: 30.0,
            rapid: 60.0,
            acc: 500.0,
            dwell: 0.15,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DerivedChecks {
    pub r_m: f64,
    pub mm_us: f64,
    pub steps_per_mm: f64,
    pub j_total: f64,
    pub t_max: f64,
    pub vref: f64,
    pub fstep: f64,
    pub t_need: f64,
    pub t_avail: f64,
    pub vsup_ok: bool,
    pub fstep_ok: bool,
    pub torque_ok: bool,
}

impl PlotterPhysicsParams {
    pub fn derived(&self) -> DerivedChecks {
        let r_m = (self.pitch * self.teeth) / (2.0 * PI);
        let denom = (self.steps_rev * self.microstep.max(1) as f64).max(1.0);
        let mm_us = (self.pitch * self.teeth * 1000.0) / denom;
        let steps_per_mm = if mm_us > 1e-9 { 1.0 / mm_us } else { 0.0 };
        let j_total = self.j_rotor + self.j_pulley;
        let ratio = (self.i_set / self.i_rated.max(0.01)).max(0.0);
        let t_max = self.t_hold * ratio * (1.0 - self.i_acc);
        let vref = self.i_set * 5.0 * self.r_sense;
        let fstep = if mm_us > 1e-9 { self.rapid / mm_us } else { 0.0 };
        let t_need = (self.ffx.max(self.ffy) + self.mx.max(self.my) * self.acc / 1000.0) * r_m;
        let t_avail = self.t_12v * ratio * (1.0 - self.i_acc);

        DerivedChecks {
            r_m,
            mm_us,
            steps_per_mm,
            j_total,
            t_max,
            vref,
            fstep,
            t_need,
            t_avail,
            vsup_ok: self.v_sup >= 12.0 && self.v_sup <= 36.0,
            fstep_ok: fstep < self.fstep_max,
            torque_ok: t_need < t_avail,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ErrorFlags {
    quant: bool,
    sacc: f64,
    ffx: f64,
    ffy: f64,
    bl: f64,
    sc: f64,
}

#[derive(Debug, Clone, Default)]
pub struct AxisState {
    pub th: f64,
    pub w: f64,
    pub p: f64,
    pub xc: f64,
    pub vc: f64,
}

impl AxisState {
    fn reset_at(&mut self, pos_mm: f64, r_m: f64) {
        let pos_m = pos_mm / 1000.0;
        let th = if r_m > 1e-9 { pos_m / r_m } else { 0.0 };
        self.th = th;
        self.w = 0.0;
        self.p = pos_m;
        self.xc = pos_m;
        self.vc = 0.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        cmd_mm: f64,
        m: f64,
        ff: f64,
        r_m: f64,
        j: f64,
        t_max: f64,
        zeta: f64,
        kb: f64,
        bl: f64,
        sacc: f64,
        sc: f64,
        quant: bool,
        mm_us: f64,
        ts: f64,
    ) -> (f64, f64) {
        let cmd = if quant && mm_us > 1e-9 {
            (cmd_mm / mm_us).round() * mm_us
        } else {
            cmd_mm
        };
        let mut th_cmd = (cmd / 1000.0) / r_m.max(1e-9);
        th_cmd += sacc * (2.0 * PI / 200.0) * (50.0 * th_cmd).sin();

        let b_damp = 2.0 * zeta * (50.0 * t_max * (j + m * r_m * r_m)).max(0.0).sqrt();
        let cb = 0.2 * (kb * m).max(0.0).sqrt();
        let tm = t_max * (50.0 * (th_cmd - self.th)).sin();
        let rr = r_m * (1.0 + sc);
        let p_old = self.p;
        self.p = (self.p).clamp(rr * self.th - bl * 0.5, rr * self.th + bl * 0.5);
        let force = kb * (self.p - self.xc) + cb * ((self.p - p_old) / ts - self.vc);
        self.w += ts * (tm - b_damp * self.w - rr * force) / j.max(1e-9);
        self.th += ts * self.w;
        self.vc += ts * (force - ff * (self.vc / 0.001).tanh()) / m.max(1e-6);
        self.xc += ts * self.vc;

        let pos_mm = self.xc * 1000.0;
        let lag_deg = (th_cmd - self.th) * 180.0 / PI;
        (pos_mm, lag_deg)
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct LivePhysicsSample {
    pub t_sec: f64,
    pub ex_mm: f64,
    pub ey_mm: f64,
    pub lag_x_deg: f64,
    pub lag_y_deg: f64,
}

#[derive(Debug, Clone)]
pub struct LivePhysicsTracker {
    x_axis: AxisState,
    y_axis: AxisState,
    pub pen_angle_deg: f64,
    pub actual_x_mm: f64,
    pub actual_y_mm: f64,
    pub ex_mm: f64,
    pub ey_mm: f64,
    pub lag_x_deg: f64,
    pub lag_y_deg: f64,
    pub peak_lag_deg: f64,
    pub elapsed_sec: f64,
    pub history: VecDeque<LivePhysicsSample>,
    initialized: bool,
}

impl Default for LivePhysicsTracker {
    fn default() -> Self {
        Self {
            x_axis: AxisState::default(),
            y_axis: AxisState::default(),
            pen_angle_deg: 0.0,
            actual_x_mm: 0.0,
            actual_y_mm: 0.0,
            ex_mm: 0.0,
            ey_mm: 0.0,
            lag_x_deg: 0.0,
            lag_y_deg: 0.0,
            peak_lag_deg: 0.0,
            elapsed_sec: 0.0,
            history: VecDeque::with_capacity(320),
            initialized: false,
        }
    }
}

impl LivePhysicsTracker {
    pub fn reset(&mut self, cmd_x: f64, cmd_y: f64, params: &PlotterPhysicsParams) {
        let d = params.derived();
        self.x_axis.reset_at(cmd_x, d.r_m);
        self.y_axis.reset_at(cmd_y, d.r_m);
        self.actual_x_mm = cmd_x;
        self.actual_y_mm = cmd_y;
        self.ex_mm = 0.0;
        self.ey_mm = 0.0;
        self.lag_x_deg = 0.0;
        self.lag_y_deg = 0.0;
        self.peak_lag_deg = 0.0;
        self.elapsed_sec = 0.0;
        self.history.clear();
        self.initialized = true;
    }

    pub fn update(
        &mut self,
        cmd_x: f64,
        cmd_y: f64,
        pen_down: bool,
        dt_sec: f64,
        params: &PlotterPhysicsParams,
    ) {
        let d = params.derived();
        if !self.initialized {
            self.reset(cmd_x, cmd_y, params);
        }

        let dt = dt_sec.clamp(0.001, 0.05);
        let ts = 5e-5_f64;
        let substeps = ((dt / ts).round() as usize).clamp(1, 1000);
        let mut px = self.actual_x_mm;
        let mut py = self.actual_y_mm;
        let mut lx = self.lag_x_deg;
        let mut ly = self.lag_y_deg;

        for _ in 0..substeps {
            let (nx, nlx) = self.x_axis.step(
                cmd_x,
                params.mx,
                params.ffx,
                d.r_m,
                d.j_total,
                d.t_max,
                params.zeta,
                params.kbelt,
                params.backlash,
                params.step_acc,
                params.scale_err,
                true,
                d.mm_us,
                ts,
            );
            let (ny, nly) = self.y_axis.step(
                cmd_y,
                params.my,
                params.ffy,
                d.r_m,
                d.j_total,
                d.t_max,
                params.zeta,
                params.kbelt,
                params.backlash,
                params.step_acc,
                params.scale_err,
                true,
                d.mm_us,
                ts,
            );
            px = nx;
            py = ny;
            lx = nlx;
            ly = nly;
        }

        let target_ang = if pen_down { params.pen_angle } else { 0.0 };
        let max_step = params.servo_rate * dt;
        self.pen_angle_deg += (target_ang - self.pen_angle_deg).clamp(-max_step, max_step);

        self.actual_x_mm = px;
        self.actual_y_mm = py;
        self.ex_mm = cmd_x - px;
        self.ey_mm = cmd_y - py;
        self.lag_x_deg = lx;
        self.lag_y_deg = ly;
        self.peak_lag_deg = self.peak_lag_deg.max(lx.abs()).max(ly.abs());
        self.elapsed_sec += dt;

        if self.history.len() >= 300 {
            self.history.pop_front();
        }
        self.history.push_back(LivePhysicsSample {
            t_sec: self.elapsed_sec,
            ex_mm: self.ex_mm,
            ey_mm: self.ey_mm,
            lag_x_deg: self.lag_x_deg,
            lag_y_deg: self.lag_y_deg,
        });
    }
}

#[derive(Debug, Clone)]
pub struct ErrorCaseSummary {
    pub name: &'static str,
    pub max_err_mm: f64,
    pub rms_err_mm: f64,
}

#[derive(Debug, Clone)]
pub struct CircleAnalysisResult {
    pub cases: Vec<ErrorCaseSummary>,
    /// Sampled (angle_rad, radius_error_mm) from ALL ERRORS run
    pub circle_samples: Vec<(f64, f64)>,
    pub max_load_angle_deg: f64,
}

fn speed_profile(len: f64, v_in: f64, a: f64, ts: f64) -> Vec<f64> {
    if len <= 1e-9 || a <= 1e-9 || v_in <= 1e-9 {
        return vec![0.0];
    }
    let v = v_in.min((a * len).sqrt());
    let ta = v / a;
    let tc = (len - v * ta) / v;
    let total_t = 2.0 * ta + tc;
    let steps = (total_t / ts).floor() as usize + 1;
    let mut out = Vec::with_capacity(steps);
    for k in 0..steps {
        let t = k as f64 * ts;
        let s = if t <= ta {
            0.5 * a * t * t
        } else if t <= ta + tc {
            0.5 * a * ta * ta + v * (t - ta)
        } else {
            len - 0.5 * a * (total_t - t).powi(2)
        };
        out.push(s.clamp(0.0, len));
    }
    out
}

fn make_circle_path(params: &PlotterPhysicsParams, ts: f64) -> Vec<(f64, f64, bool)> {
    let x0 = params.cx + params.radius;
    let y0 = params.cy;
    let d_start = x0.hypot(y0).max(1e-6);
    let mut path = Vec::new();

    for s in speed_profile(d_start, params.rapid, params.acc, ts) {
        let u = s / d_start;
        path.push((u * x0, u * y0, false));
    }
    let nd = (params.dwell / ts).round() as usize;
    for _ in 0..nd {
        path.push((x0, y0, false));
    }
    let circ = 2.0 * PI * params.radius;
    for s in speed_profile(circ, params.feed, params.acc, ts) {
        let a = if params.radius > 1e-6 {
            s / params.radius
        } else {
            0.0
        };
        path.push((
            params.cx + params.radius * a.cos(),
            params.cy + params.radius * a.sin(),
            true,
        ));
    }
    for _ in 0..nd {
        path.push((x0, y0, false));
    }
    for s in speed_profile(d_start, params.rapid, params.acc, ts) {
        let u = 1.0 - s / d_start;
        path.push((u * x0, u * y0, false));
    }
    path
}

pub fn run_circle_error_analysis(params: &PlotterPhysicsParams) -> CircleAnalysisResult {
    let ts = 1e-4_f64;
    let d = params.derived();
    let path = make_circle_path(params, ts);

    let case_defs: [(&'static str, ErrorFlags); 7] = [
        (
            "Motor+belt dynamics only",
            ErrorFlags {
                quant: false,
                sacc: 0.0,
                ffx: 0.0,
                ffy: 0.0,
                bl: 0.0,
                sc: 0.0,
            },
        ),
        (
            "Microstep quantisation",
            ErrorFlags {
                quant: true,
                sacc: 0.0,
                ffx: 0.0,
                ffy: 0.0,
                bl: 0.0,
                sc: 0.0,
            },
        ),
        (
            "Motor step accuracy",
            ErrorFlags {
                quant: false,
                sacc: params.step_acc,
                ffx: 0.0,
                ffy: 0.0,
                bl: 0.0,
                sc: 0.0,
            },
        ),
        (
            "Friction (belt stretch)",
            ErrorFlags {
                quant: false,
                sacc: 0.0,
                ffx: params.ffx,
                ffy: params.ffy,
                bl: 0.0,
                sc: 0.0,
            },
        ),
        (
            "Belt backlash",
            ErrorFlags {
                quant: false,
                sacc: 0.0,
                ffx: 0.0,
                ffy: 0.0,
                bl: params.backlash,
                sc: 0.0,
            },
        ),
        (
            "Pulley/belt pitch",
            ErrorFlags {
                quant: false,
                sacc: 0.0,
                ffx: 0.0,
                ffy: 0.0,
                bl: 0.0,
                sc: params.scale_err,
            },
        ),
        (
            "ALL ERRORS",
            ErrorFlags {
                quant: true,
                sacc: params.step_acc,
                ffx: params.ffx,
                ffy: params.ffy,
                bl: params.backlash,
                sc: params.scale_err,
            },
        ),
    ];

    let mut cases = Vec::with_capacity(7);
    let mut circle_samples = Vec::new();
    let mut max_load_angle_deg = 0.0_f64;

    for (idx, (name, f)) in case_defs.iter().enumerate() {
        let mut ax = AxisState::default();
        let mut ay = AxisState::default();
        let mut max_e = 0.0_f64;
        let mut sum_sq = 0.0_f64;
        let mut count = 0usize;
        let is_last = idx == 6;

        for (step_i, &(xd, yd, is_draw)) in path.iter().enumerate() {
            let (px, lx) = ax.step(
                xd,
                params.mx,
                f.ffx,
                d.r_m,
                d.j_total,
                d.t_max,
                params.zeta,
                params.kbelt,
                f.bl,
                f.sacc,
                f.sc,
                f.quant,
                d.mm_us,
                ts,
            );
            let (py, ly) = ay.step(
                yd,
                params.my,
                f.ffy,
                d.r_m,
                d.j_total,
                d.t_max,
                params.zeta,
                params.kbelt,
                f.bl,
                f.sacc,
                f.sc,
                f.quant,
                d.mm_us,
                ts,
            );
            if is_last {
                max_load_angle_deg = max_load_angle_deg.max(lx.abs()).max(ly.abs());
            }
            if is_draw {
                let er = (px - params.cx).hypot(py - params.cy) - params.radius;
                max_e = max_e.max(er.abs());
                sum_sq += er * er;
                count += 1;
                if is_last && step_i % 60 == 0 {
                    let ang = (py - params.cy).atan2(px - params.cx);
                    circle_samples.push((ang, er));
                }
            }
        }

        let rms = if count > 0 {
            (sum_sq / count as f64).sqrt()
        } else {
            0.0
        };
        cases.push(ErrorCaseSummary {
            name,
            max_err_mm: max_e,
            rms_err_mm: rms,
        });
    }

    CircleAnalysisResult {
        cases,
        circle_samples,
        max_load_angle_deg,
    }
}
