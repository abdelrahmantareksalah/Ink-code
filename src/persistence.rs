use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::music::MusicAxis;
use crate::types::{BedSettings, PaperPreset, PenMechanism, PenSettings, TransformSettings, VectorQuality};

#[derive(Debug, Clone)]
pub struct PlotterProfile {
    pub name: String,
    pub bed: BedSettings,
    pub transform: TransformSettings,
    pub pen: PenSettings,
}

#[derive(Debug, Clone)]
pub struct PersistedState {
    pub last_port: String,
    pub last_baud: u32,
    pub last_mpos: [f64; 3],
    pub has_last_pos: bool,
    pub active_profile: String,
    pub theme_dark: bool,
    pub jog_step_mm: f64,
    pub jog_feed: u32,
    pub show_travel_moves: bool,
    pub show_grid: bool,
    pub music_bpm: u32,
    pub music_max_travel_mm: f64,
    pub music_steps_per_mm: f64,
    pub music_axis: MusicAxis,
    pub music_notes_text: String,
    pub bed: BedSettings,
    pub transform: TransformSettings,
    pub pen: PenSettings,
    pub command_history: Vec<String>,
    pub profiles: Vec<PlotterProfile>,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            last_port: String::new(),
            last_baud: 115200,
            last_mpos: [0.0; 3],
            has_last_pos: false,
            active_profile: String::new(),
            theme_dark: false,
            jog_step_mm: 10.0,
            jog_feed: 2000,
            show_travel_moves: true,
            show_grid: true,
            music_bpm: 130,
            music_max_travel_mm: 90.0,
            music_steps_per_mm: 80.0,
            music_axis: MusicAxis::X,
            music_notes_text: String::new(),
            bed: BedSettings::default(),
            transform: TransformSettings::default(),
            pen: PenSettings::default(),
            command_history: Vec::new(),
            profiles: Vec::new(),
        }
    }
}

fn state_file_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // If running from target/release or target/debug, prefer current working dir if Cargo.toml exists there
            if PathBuf::from("Cargo.toml").exists() {
                return PathBuf::from("ink_code_state.cfg");
            }
            return dir.join("ink_code_state.cfg");
        }
    }
    PathBuf::from("ink_code_state.cfg")
}

fn escape_val(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "")
}

fn unescape_val(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn write_settings_block(
    out: &mut String,
    prefix: &str,
    bed: &BedSettings,
    tr: &TransformSettings,
    pen: &PenSettings,
) {
    out.push_str(&format!("{prefix}bed_w={}\n", bed.width_mm));
    out.push_str(&format!("{prefix}bed_h={}\n", bed.height_mm));
    out.push_str(&format!("{prefix}grid={}\n", bed.grid_size_mm));
    out.push_str(&format!("{prefix}snap={}\n", bed.snap_to_grid));

    out.push_str(&format!("{prefix}tr_x={}\n", tr.anchor_x));
    out.push_str(&format!("{prefix}tr_y={}\n", tr.anchor_y));
    out.push_str(&format!("{prefix}tr_rot={}\n", tr.rotation_deg));
    out.push_str(&format!("{prefix}tr_mh={}\n", tr.mirror_h));
    out.push_str(&format!("{prefix}tr_mv={}\n", tr.mirror_v));
    out.push_str(&format!("{prefix}tr_w={}\n", tr.custom_width_mm));
    out.push_str(&format!("{prefix}tr_h={}\n", tr.custom_height_mm));
    out.push_str(&format!("{prefix}tr_aspect={}\n", tr.keep_aspect_ratio));
    out.push_str(&format!("{prefix}tr_margin={}\n", tr.margin_mm));
    out.push_str(&format!("{prefix}tr_preset={:?}\n", tr.paper_preset));

    out.push_str(&format!("{prefix}pen_mech={:?}\n", pen.mechanism));
    out.push_str(&format!("{prefix}pen_feed={}\n", pen.feed_rate));
    out.push_str(&format!("{prefix}pen_travel={}\n", pen.travel_rate));
    out.push_str(&format!("{prefix}pen_zfeed={}\n", pen.z_feed_rate));
    out.push_str(&format!("{prefix}pen_up={}\n", escape_val(&pen.pen_up_cmd)));
    out.push_str(&format!("{prefix}pen_down={}\n", escape_val(&pen.pen_down_cmd)));
    out.push_str(&format!("{prefix}pen_zup={}\n", pen.z_up_mm));
    out.push_str(&format!("{prefix}pen_zdown={}\n", pen.z_down_mm));
    out.push_str(&format!("{prefix}pen_dwell={}\n", pen.dwell_sec));
    out.push_str(&format!("{prefix}pen_tip={}\n", pen.pen_tip_mm));
    out.push_str(&format!("{prefix}pen_fill={}\n", pen.fill_shapes));
    out.push_str(&format!("{prefix}pen_opt={}\n", pen.optimize_paths));
    out.push_str(&format!("{prefix}pen_home={}\n", pen.return_home_at_end));
    out.push_str(&format!("{prefix}pen_m84={}\n", pen.disable_motors_at_end));
    out.push_str(&format!("{prefix}pen_finish_tune={}\n", pen.play_finish_tune));
    out.push_str(&format!("{prefix}pen_qual={:?}\n", pen.quality));
}

fn parse_settings_block(
    map: &HashMap<String, String>,
    prefix: &str,
    bed: &mut BedSettings,
    tr: &mut TransformSettings,
    pen: &mut PenSettings,
) {
    let get = |k: &str| map.get(&format!("{prefix}{k}"));
    if let Some(v) = get("bed_w").and_then(|s| s.parse().ok()) {
        bed.width_mm = v;
    }
    if let Some(v) = get("bed_h").and_then(|s| s.parse().ok()) {
        bed.height_mm = v;
    }
    if let Some(v) = get("grid").and_then(|s| s.parse().ok()) {
        bed.grid_size_mm = v;
    }
    if let Some(v) = get("snap").and_then(|s| s.parse().ok()) {
        bed.snap_to_grid = v;
    }

    if let Some(v) = get("tr_x").and_then(|s| s.parse().ok()) {
        tr.anchor_x = v;
    }
    if let Some(v) = get("tr_y").and_then(|s| s.parse().ok()) {
        tr.anchor_y = v;
    }
    if let Some(v) = get("tr_rot").and_then(|s| s.parse().ok()) {
        tr.rotation_deg = v;
    }
    if let Some(v) = get("tr_mh").and_then(|s| s.parse().ok()) {
        tr.mirror_h = v;
    }
    if let Some(v) = get("tr_mv").and_then(|s| s.parse().ok()) {
        tr.mirror_v = v;
    }
    if let Some(v) = get("tr_w").and_then(|s| s.parse().ok()) {
        tr.custom_width_mm = v;
    }
    if let Some(v) = get("tr_h").and_then(|s| s.parse().ok()) {
        tr.custom_height_mm = v;
    }
    if let Some(v) = get("tr_aspect").and_then(|s| s.parse().ok()) {
        tr.keep_aspect_ratio = v;
    }
    if let Some(v) = get("tr_margin").and_then(|s| s.parse().ok()) {
        tr.margin_mm = v;
    }
    if let Some(s) = get("tr_preset") {
        tr.paper_preset = match s.as_str() {
            "Original1to1" => PaperPreset::Original1to1,
            "A6" => PaperPreset::A6,
            "A5" => PaperPreset::A5,
            "A4" => PaperPreset::A4,
            "A3" => PaperPreset::A3,
            _ => PaperPreset::CustomFree,
        };
    }

    if let Some(s) = get("pen_mech") {
        pen.mechanism = match s.as_str() {
            "ServoPwm" => PenMechanism::ServoPwm,
            "ZAxis" => PenMechanism::ZAxis,
            _ => PenMechanism::CombinedServoAndZ,
        };
    }
    if let Some(v) = get("pen_feed").and_then(|s| s.parse().ok()) {
        pen.feed_rate = v;
    }
    if let Some(v) = get("pen_travel").and_then(|s| s.parse().ok()) {
        pen.travel_rate = v;
    }
    if let Some(v) = get("pen_zfeed").and_then(|s| s.parse().ok()) {
        pen.z_feed_rate = v;
    }
    if let Some(s) = get("pen_up") {
        pen.pen_up_cmd = unescape_val(s);
    }
    if let Some(s) = get("pen_down") {
        pen.pen_down_cmd = unescape_val(s);
    }
    if let Some(v) = get("pen_zup").and_then(|s| s.parse().ok()) {
        pen.z_up_mm = v;
    }
    if let Some(v) = get("pen_zdown").and_then(|s| s.parse().ok()) {
        pen.z_down_mm = v;
    }
    if let Some(v) = get("pen_dwell").and_then(|s| s.parse().ok()) {
        pen.dwell_sec = v;
    }
    if let Some(v) = get("pen_tip").and_then(|s| s.parse().ok()) {
        pen.pen_tip_mm = v;
    }
    if let Some(v) = get("pen_fill").and_then(|s| s.parse().ok()) {
        pen.fill_shapes = v;
    }
    if let Some(v) = get("pen_opt").and_then(|s| s.parse().ok()) {
        pen.optimize_paths = v;
    }
    if let Some(v) = get("pen_home").and_then(|s| s.parse().ok()) {
        pen.return_home_at_end = v;
    }
    if let Some(v) = get("pen_m84").and_then(|s| s.parse().ok()) {
        pen.disable_motors_at_end = v;
    }
    if let Some(v) = get("pen_finish_tune").and_then(|s| s.parse().ok()) {
        pen.play_finish_tune = v;
    }
    if let Some(s) = get("pen_qual") {
        pen.quality = match s.as_str() {
            "High" => VectorQuality::High,
            "Medium" => VectorQuality::Medium,
            "Low" => VectorQuality::Low,
            _ => VectorQuality::Auto,
        };
    }
}

pub fn save_state(state: &PersistedState) {
    let mut out = String::new();
    out.push_str(&format!("last_port={}\n", escape_val(&state.last_port)));
    out.push_str(&format!("last_baud={}\n", state.last_baud));
    out.push_str(&format!(
        "last_mpos={},{},{}\n",
        state.last_mpos[0], state.last_mpos[1], state.last_mpos[2]
    ));
    out.push_str(&format!("has_last_pos={}\n", state.has_last_pos));
    out.push_str(&format!("active_profile={}\n", escape_val(&state.active_profile)));
    out.push_str(&format!("theme_dark={}\n", state.theme_dark));
    out.push_str(&format!("jog_step_mm={}\n", state.jog_step_mm));
    out.push_str(&format!("jog_feed={}\n", state.jog_feed));
    out.push_str(&format!("show_travel_moves={}\n", state.show_travel_moves));
    out.push_str(&format!("show_grid={}\n", state.show_grid));
    out.push_str(&format!("music_bpm={}\n", state.music_bpm));
    out.push_str(&format!("music_max_travel_mm={}\n", state.music_max_travel_mm));
    out.push_str(&format!("music_steps_per_mm={}\n", state.music_steps_per_mm));
    out.push_str(&format!("music_axis={:?}\n", state.music_axis));
    out.push_str(&format!("music_notes_text={}\n", escape_val(&state.music_notes_text)));

    write_settings_block(&mut out, "cur_", &state.bed, &state.transform, &state.pen);

    out.push_str(&format!("history_count={}\n", state.command_history.len()));
    for (i, cmd) in state.command_history.iter().enumerate() {
        out.push_str(&format!("history_{i}={}\n", escape_val(cmd)));
    }

    out.push_str(&format!("profile_count={}\n", state.profiles.len()));
    for (i, prof) in state.profiles.iter().enumerate() {
        out.push_str(&format!("p{i}_name={}\n", escape_val(&prof.name)));
        write_settings_block(&mut out, &format!("p{i}_"), &prof.bed, &prof.transform, &prof.pen);
    }

    let _ = fs::write(state_file_path(), out);
}

pub fn load_state() -> PersistedState {
    let mut state = PersistedState::default();
    let Ok(text) = fs::read_to_string(state_file_path()) else {
        return state;
    };

    let mut map = HashMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.to_string());
        }
    }

    if let Some(v) = map.get("last_port") {
        state.last_port = unescape_val(v);
    }
    if let Some(v) = map.get("last_baud").and_then(|s| s.parse().ok()) {
        state.last_baud = v;
    }
    if let Some(v) = map.get("last_mpos") {
        let parts: Vec<f64> = v.split(',').filter_map(|p| p.parse().ok()).collect();
        if parts.len() == 3 {
            state.last_mpos = [parts[0], parts[1], parts[2]];
        }
    }
    if let Some(v) = map.get("has_last_pos").and_then(|s| s.parse().ok()) {
        state.has_last_pos = v;
    }
    if let Some(v) = map.get("active_profile") {
        state.active_profile = unescape_val(v);
    }
    if let Some(v) = map.get("theme_dark").and_then(|s| s.parse().ok()) {
        state.theme_dark = v;
    }
    if let Some(v) = map.get("jog_step_mm").and_then(|s| s.parse::<f64>().ok()) {
        state.jog_step_mm = v.clamp(0.1, 200.0);
    }
    if let Some(v) = map.get("jog_feed").and_then(|s| s.parse::<u32>().ok()) {
        state.jog_feed = v.clamp(50, 20000);
    }
    if let Some(v) = map.get("show_travel_moves").and_then(|s| s.parse().ok()) {
        state.show_travel_moves = v;
    }
    if let Some(v) = map.get("show_grid").and_then(|s| s.parse().ok()) {
        state.show_grid = v;
    }
    if let Some(v) = map.get("music_bpm").and_then(|s| s.parse::<u32>().ok()) {
        state.music_bpm = v.clamp(40, 300);
    }
    if let Some(v) = map.get("music_max_travel_mm").and_then(|s| s.parse::<f64>().ok()) {
        state.music_max_travel_mm = v.clamp(10.0, 300.0);
    }
    if let Some(v) = map.get("music_steps_per_mm").and_then(|s| s.parse::<f64>().ok()) {
        state.music_steps_per_mm = v.clamp(5.0, 2000.0);
    }
    if let Some(v) = map.get("music_axis") {
        state.music_axis = match v.as_str() {
            "Y" => MusicAxis::Y,
            "XY" => MusicAxis::XY,
            _ => MusicAxis::X,
        };
    }
    if let Some(v) = map.get("music_notes_text") {
        state.music_notes_text = unescape_val(v);
    }

    parse_settings_block(
        &map,
        "cur_",
        &mut state.bed,
        &mut state.transform,
        &mut state.pen,
    );

    if let Some(count) = map.get("history_count").and_then(|s| s.parse::<usize>().ok()) {
        for i in 0..count.min(100) {
            if let Some(cmd) = map.get(&format!("history_{i}")) {
                state.command_history.push(unescape_val(cmd));
            }
        }
    }

    if let Some(count) = map.get("profile_count").and_then(|s| s.parse::<usize>().ok()) {
        for i in 0..count.min(100) {
            if let Some(name) = map.get(&format!("p{i}_name")) {
                let mut prof = PlotterProfile {
                    name: unescape_val(name),
                    bed: BedSettings::default(),
                    transform: TransformSettings::default(),
                    pen: PenSettings::default(),
                };
                parse_settings_block(
                    &map,
                    &format!("p{i}_"),
                    &mut prof.bed,
                    &mut prof.transform,
                    &mut prof.pen,
                );
                state.profiles.push(prof);
            }
        }
    }

    state
}
