#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicAxis {
    Y,
    X,
    XY,
}

impl MusicAxis {
    pub const ALL: [MusicAxis; 3] = [MusicAxis::Y, MusicAxis::X, MusicAxis::XY];

    pub fn label(self) -> &'static str {
        match self {
            MusicAxis::Y => "Y (Up/Down)",
            MusicAxis::X => "X (Left/Right)",
            MusicAxis::XY => "XY (Diagonal)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct MusicSettings {
    pub notes_text: String,
    pub bpm: u32,
    pub steps_per_mm: f64,
    /// Maximum oscillation travel distance in mm (default 100.0 mm = 10 cm).
    pub max_travel_mm: f64,
    pub axis: MusicAxis,
}

impl Default for MusicSettings {
    fn default() -> Self {
        Self {
            notes_text: "C4 C4 G4 G4 A4 A4 G4:2 F4 F4 E4 E4 D4 D4 C4:2".to_string(),
            bpm: 130,
            steps_per_mm: 80.0,
            max_travel_mm: 100.0, // 10 cm up and 10 cm down
            axis: MusicAxis::Y,
        }
    }
}

pub const SONG_PRESETS: &[(&str, &str)] = &[
    ("Scale", "C4 D4 E4 F4 G4 A4 B4 C5"),
    (
        "Twinkle",
        "C4 C4 G4 G4 A4 A4 G4:2 F4 F4 E4 E4 D4 D4 C4:2",
    ),
    (
        "Mario",
        "E5:0.5 E5:0.5 R:0.5 E5:0.5 R:0.5 C5:0.5 E5:1 G5:1 R:1 G4:1",
    ),
    (
        "Imperial",
        "A4:1 A4:1 A4:1 F4:0.75 C5:0.25 A4:1 F4:0.75 C5:0.25 A4:2",
    ),
    (
        "Birthday",
        "C4:0.5 C4:0.5 D4:1 C4:1 F4:1 E4:2 C4:0.5 C4:0.5 D4:1 C4:1 G4:1 F4:2",
    ),
];

/// Parse a note name like "C4", "F#4", "Bb3" into frequency in Hz. Returns None for rests ("R").
fn note_to_hz(note: &str) -> Option<f64> {
    let n = note.trim();
    if n.is_empty() || n.eq_ignore_ascii_case("R") || n == "-" || n == "_" {
        return None;
    }

    let mut chars = n.chars().peekable();
    let letter = chars.next()?.to_ascii_uppercase();
    let base_semitone: i32 = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };

    let mut accidental = 0;
    if let Some(&acc) = chars.peek() {
        if acc == '#' {
            accidental = 1;
            chars.next();
        } else if acc == 'b' || acc == 'B' {
            accidental = -1;
            chars.next();
        }
    }

    let oct_str: String = chars.collect();
    let octave: i32 = oct_str.parse().unwrap_or(4);

    // MIDI note number (A4 = 69 = 440 Hz)
    let midi = (octave + 1) * 12 + base_semitone + accidental;
    let hz = 440.0 * 2.0_f64.powf((midi - 69) as f64 / 12.0);
    Some(hz)
}

/// Generate GRBL G-code lines to play the notes on the stepper motor(s).
/// Oscillates cleanly within `0..=max_travel_mm` (default 100 mm = 10 cm up and 10 cm down)
/// and always lifts the pen first so it never marks the paper.
pub fn generate_music_gcode(settings: &MusicSettings, pen_up_cmd: &str) -> Vec<String> {
    let mut cmds = Vec::new();
    let bpm = settings.bpm.max(30) as f64;
    let beat_sec = 60.0 / bpm;
    let steps_per_mm = settings.steps_per_mm.max(1.0);
    let max_travel = settings.max_travel_mm.clamp(10.0, 300.0);

    // Ensure pen is UP and use relative mm mode so it oscillates safely from current position
    if !pen_up_cmd.trim().is_empty() {
        cmds.push(pen_up_cmd.trim().to_string());
    }
    cmds.push("G21".to_string());
    cmds.push("G91".to_string());

    // Track relative offset within [0.0, max_travel] and current direction (+1.0 = up, -1.0 = down)
    let mut pos: f64 = 0.0;
    let mut dir: f64 = 1.0;

    for raw_line in settings.notes_text.lines() {
        let line = raw_line.split('#').next().unwrap_or("");
        for token in line.split(|c: char| c.is_whitespace() || c == ',') {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            let (note_part, beats) = if let Some((n, b)) = token.split_once(':') {
                (n, b.parse::<f64>().unwrap_or(1.0).clamp(0.1, 8.0))
            } else {
                (token, 1.0)
            };

            let dur_sec = beats * beat_sec;

            if let Some(hz) = note_to_hz(note_part) {
                // Feed rate (mm/min) required to step at `hz` steps/sec
                let mm_per_sec = hz / steps_per_mm;
                let feed = (mm_per_sec * 60.0).clamp(20.0, 12000.0);
                let mut rem_dist = mm_per_sec * dur_sec;

                // Split move if needed so we bounce cleanly at 0 mm and max_travel (e.g. 10 cm up / 10 cm down)
                while rem_dist > 0.01 {
                    let room = if dir > 0.0 {
                        (max_travel - pos).max(0.0)
                    } else {
                        pos.max(0.0)
                    };

                    if room < 0.05 {
                        dir = -dir;
                        continue;
                    }

                    let step_dist = rem_dist.min(room);
                    let signed = step_dist * dir;
                    pos = (pos + signed).clamp(0.0, max_travel);
                    rem_dist -= step_dist;

                    let move_cmd = match settings.axis {
                        MusicAxis::Y => format!("G1 Y{signed:.3} F{feed:.1}"),
                        MusicAxis::X => format!("G1 X{signed:.3} F{feed:.1}"),
                        MusicAxis::XY => {
                            let comp = signed * std::f64::consts::FRAC_1_SQRT_2;
                            format!("G1 X{comp:.3} Y{comp:.3} F{feed:.1}")
                        }
                    };
                    cmds.push(move_cmd);

                    if (dir > 0.0 && pos >= max_travel - 0.05) || (dir < 0.0 && pos <= 0.05) {
                        dir = -dir;
                    }
                }
                // Tiny articulation pause between notes
                cmds.push("G4 P0.03".to_string());
            } else {
                // Rest
                cmds.push(format!("G4 P{dur_sec:.3}"));
            }
        }
    }

    // Return back to starting relative position (0.0) at the end
    if pos.abs() > 0.05 {
        let back = -pos;
        let return_cmd = match settings.axis {
            MusicAxis::Y => format!("G0 Y{back:.3}"),
            MusicAxis::X => format!("G0 X{back:.3}"),
            MusicAxis::XY => {
                let comp = back * std::f64::consts::FRAC_1_SQRT_2;
                format!("G0 X{comp:.3} Y{comp:.3}")
            }
        };
        cmds.push(return_cmd);
    }

    cmds.push("G90".to_string());
    cmds
}
