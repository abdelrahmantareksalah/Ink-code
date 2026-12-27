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
    /// Active octave (0..=8) for the quick-insert sharp/flat keyboard
    pub pad_octave: i32,
    /// Show flats (Db/Eb/Gb/Ab/Bb) instead of sharps (C#/D#/F#/G#/A#) on the quick-insert pad
    pub pad_use_flats: bool,
    /// Active note/rest beat duration for the quick-insert pad (0.25, 0.5, 1.0, 2.0, 4.0)
    pub pad_beats: f64,
}

impl Default for MusicSettings {
    fn default() -> Self {
        Self {
            notes_text: "C4 C4 G4 G4 A4 A4 G4:2 F4 F4 E4 E4 D4 D4 C4:2".to_string(),
            bpm: 130,
            steps_per_mm: 80.0,
            max_travel_mm: 100.0, // 10 cm up and 10 cm down
            axis: MusicAxis::Y,
            pad_octave: 4,
            pad_use_flats: false,
            pad_beats: 1.0,
        }
    }
}

/// Ready-to-paste prompt template so any AI generates valid Ink Code Stepper Music songs!
pub const AI_SONG_PROMPT_TEMPLATE: &str = "\
Write the melody for \"[SONG NAME]\" in Ink Code Stepper Music format so a 1-axis CNC pen plotter stepper motor can play it.

STRICT FORMAT RULES:
1. Start the first line with: BPM=<number>
2. Output ONLY plain text (no markdown code fences, no explanation).
3. Separate notes with spaces; you may use | to group bars (measures).
4. Each note is: <Note><Accidental><Octave>:<Beats>
   - Notes: C, D, E, F, G, A, B
   - Sharps & Flats: # or b (e.g., C#4, F#5, Bb3, Eb4, Ab4)
   - Octaves: 3 to 6 (octaves 4 and 5 sound clearest on stepper motors)
   - Timing (beats): 0.25 (16th), 0.5 (8th), 0.75 (dotted 8th), 1 (quarter), 1.5 (dotted quarter), 2 (half), 4 (whole), fractions like 1/3, or exact time like 250ms / 0.5s
   - Empty notes (rests/silence): R:<Beats> (e.g., R:0.25, R:0.5, R:1, R:2, R:4, or R:300ms)
   - Smooth tie (no gap after note): add ~ at the end (e.g., G4:1~)
5. Monophonic single-voice melody only (one note at a time, no chords).
6. Keep it recognizable and faithful to the real rhythm, using empty notes (R) for pauses.

EXAMPLE:
BPM=130
| E5:0.5 D#5:0.5 E5:0.5 D#5:0.5 E5:0.5 B4:0.5 D5:0.5 C5:0.5 | A4:1.5 R:0.5 C4:0.5 E4:0.5 A4:0.5 | B4:1.5 R:0.5 E4:0.5 G#4:0.5 B4:0.5 | C5:2 R:1 |

Now write the melody for: [PUT YOUR SONG NAME HERE]";

pub const SONG_PRESETS: &[(&str, &str)] = &[
    ("Scale", "C4 D4 E4 F4 G4 A4 B4 C5"),
    (
        "Chromatic",
        "C4:0.5 C#4:0.5 D4:0.5 Eb4:0.5 E4:0.5 F4:0.5 F#4:0.5 G4:0.5 Ab4:0.5 A4:0.5 Bb4:0.5 B4:0.5 C5:1",
    ),
    (
        "Fur Elise",
        "E5:0.5 D#5:0.5 E5:0.5 D#5:0.5 E5:0.5 B4:0.5 D5:0.5 C5:0.5 A4:1.5 R:0.5 C4:0.5 E4:0.5 A4:0.5 B4:1.5 R:0.5 E4:0.5 G#4:0.5 B4:0.5 C5:1.5",
    ),
    (
        "Megalovania",
        "D4:0.25 D4:0.25 D5:0.5 A4:0.75 R:0.25 Ab4:0.5 G4:0.5 F4:0.5 D4:0.25 F4:0.25 G4:0.25",
    ),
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

/// Strip comments (`// ...`, `; ...`, or `# ...` ONLY at line start / after whitespace so `C#4` / `F#5` are preserved!).
fn strip_music_comment(raw_line: &str) -> &str {
    let bytes = raw_line.as_bytes();
    for i in 0..bytes.len() {
        let b = bytes[i];
        if b == b';' {
            return &raw_line[..i];
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &raw_line[..i];
        }
        if b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            return &raw_line[..i];
        }
    }
    raw_line
}

enum NoteDuration {
    Beats(f64),
    Seconds(f64),
}

/// Parse timing string:
/// - Beats: `"0.5"`, `"2"`, `"1/2"`, `"3/4"`, `"1/3"`
/// - Musical shorthand: `"w"` (4), `"h"` (2), `"q"` (1), `"e"` (0.5), `"s"` (0.25), `"t"` (0.125),
///   plus dotted (`"h."` = 3, `"q."` = 1.5, `"e."` = 0.75)
/// - Exact time: `"250ms"`, `"0.5s"`
fn parse_duration(s: &str) -> NoteDuration {
    let t = s.trim();
    if let Some(ms_str) = t.strip_suffix("ms").or_else(|| t.strip_suffix("MS")) {
        if let Ok(ms) = ms_str.trim().parse::<f64>() {
            return NoteDuration::Seconds((ms / 1000.0).clamp(0.005, 30.0));
        }
    }
    if let Some(sec_str) = t
        .strip_suffix("sec")
        .or_else(|| t.strip_suffix("SEC"))
        .or_else(|| {
            // Distinguish `"0.5s"` (seconds) from `"s"` (sixteenth note)!
            if t.len() > 1 && (t.ends_with('s') || t.ends_with('S')) {
                let prefix = &t[..t.len() - 1];
                if prefix.chars().all(|c| c.is_ascii_digit() || c == '.') {
                    return Some(prefix);
                }
            }
            None
        })
    {
        if let Ok(sec) = sec_str.trim().parse::<f64>() {
            return NoteDuration::Seconds(sec.clamp(0.005, 30.0));
        }
    }

    // Musical letter shorthands (with optional trailing dot for dotted notes!)
    let dotted = t.ends_with('.');
    let core = t.trim_end_matches('.');
    let shorthand_beats: Option<f64> = match core.to_ascii_lowercase().as_str() {
        "w" | "whole" => Some(4.0),
        "h" | "half" => Some(2.0),
        "q" | "quarter" => Some(1.0),
        "e" | "eighth" => Some(0.5),
        "s" | "sixteenth" => Some(0.25),
        "t" | "thirtysecond" => Some(0.125),
        _ => None,
    };
    if let Some(b) = shorthand_beats {
        let mult = if dotted { 1.5 } else { 1.0 };
        return NoteDuration::Beats((b * mult).clamp(0.03, 16.0));
    }

    if let Some((num, den)) = t.split_once('/') {
        if let (Ok(n), Ok(d)) = (num.trim().parse::<f64>(), den.trim().parse::<f64>()) {
            if d.abs() > 1e-6 {
                return NoteDuration::Beats((n / d).clamp(0.03, 16.0));
            }
        }
    }
    NoteDuration::Beats(t.parse::<f64>().unwrap_or(1.0).clamp(0.03, 16.0))
}

/// Parse ANY musical note into frequency in Hz (returns `None` for empty notes / rests like `"R"`, `"P"`, `"REST"`, `"PAUSE"`, `"-"`, `"_"`, `"."`, `"0"`).
/// Supports:
/// - All naturals (`C`..`B`), sharps (`#`, `♯`, `s`, `S`), flats (`b`, `B`, `♭`),
///   double sharps (`##`, `♯♯`, `x`), double flats (`bb`, `♭♭`), and all enharmonics (`E#`, `Fb`, `B#`, `Cb`)
/// - Both `F#4` / `Bb3` AND `F4#` / `B3b` ordering across octaves `-1..=9` (defaults to octave `4`)
/// - Direct Hz (`440Hz`) and MIDI numbers (`M69`)
pub fn note_to_hz(note: &str) -> Option<f64> {
    let n = note.trim();
    if n.is_empty()
        || n.eq_ignore_ascii_case("R")
        || n.eq_ignore_ascii_case("P")
        || n.eq_ignore_ascii_case("REST")
        || n.eq_ignore_ascii_case("PAUSE")
        || n.eq_ignore_ascii_case("SILENCE")
        || n.eq_ignore_ascii_case("EMPTY")
        || n == "-"
        || n == "_"
        || n == "."
        || n == "0"
    {
        return None;
    }

    // Direct Hz notation (e.g. "440Hz" or "440hz") — UTF-8 safe!
    if let Some(hz_str) = n
        .strip_suffix("Hz")
        .or_else(|| n.strip_suffix("hz"))
        .or_else(|| n.strip_suffix("HZ"))
        .or_else(|| n.strip_suffix("hZ"))
    {
        if let Ok(hz) = hz_str.trim().parse::<f64>() {
            if hz > 1.0 {
                return Some(hz);
            }
        }
    }

    // Direct MIDI note number (e.g. "M69" -> A4 = 440Hz)
    if (n.starts_with('M') || n.starts_with('m')) && n.len() >= 2 {
        if let Ok(midi) = n[1..].parse::<i32>() {
            if (0..=127).contains(&midi) {
                return Some(440.0 * 2.0_f64.powf((midi - 69) as f64 / 12.0));
            }
        }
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

    let mut accidental: i32 = 0;
    let mut oct_digits = String::new();

    // Parse accidentals and octave digits in any order (supports both `F#4`, `Bb3`, `F##4`, `Fx4`, AND `F4#`, `B3b`!)
    while let Some(ch) = chars.next() {
        match ch {
            '#' | '♯' | 's' | 'S' => accidental += 1,
            'x' | 'X' => accidental += 2,
            'b' | 'B' | '♭' => accidental -= 1,
            '-' if oct_digits.is_empty() => oct_digits.push(ch),
            '0'..='9' => oct_digits.push(ch),
            _ => {}
        }
    }

    let octave: i32 = if oct_digits.is_empty() {
        4
    } else {
        oct_digits.parse::<i32>().unwrap_or(4).clamp(-1, 9)
    };

    // MIDI note number (A4 = 69 = 440 Hz; works seamlessly for enharmonics like E#4==F4, Cb4==B3, B#3==C4)
    let midi = (octave + 1) * 12 + base_semitone + accidental;
    let hz = 440.0 * 2.0_f64.powf((midi - 69) as f64 / 12.0);
    Some(hz)
}

/// Generate GRBL G-code lines to play the notes on the stepper motor(s).
/// Oscillates cleanly within `0..=max_travel_mm` (default 100 mm = 10 cm up and 10 cm down)
/// and always lifts the pen first so it never marks the paper.
pub fn generate_music_gcode(settings: &MusicSettings, pen_up_cmd: &str) -> Vec<String> {
    let mut cmds = Vec::new();
    let mut bpm = settings.bpm.max(30) as f64;
    let mut gap_sec = 0.03_f64; // Tiny articulation pause between notes (overridable via GAP=..ms or ~ tie)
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
        let line = strip_music_comment(raw_line);
        for raw_tok in line.split(|c: char| c.is_whitespace() || c == ',' || c == '|') {
            let token = raw_tok.trim();
            if token.is_empty() {
                continue;
            }

            // Inline directives: BPM=140, TEMPO=120, GAP=20ms, LEGATO, STACCATO
            if let Some((key, val)) = token.split_once('=') {
                let ku = key.trim().to_ascii_uppercase();
                let vt = val.trim();
                if ku == "BPM" || ku == "TEMPO" {
                    if let Ok(b) = vt.parse::<f64>() {
                        if b >= 20.0 {
                            bpm = b.clamp(20.0, 480.0);
                        }
                    }
                    continue;
                } else if ku == "GAP" {
                    if let NoteDuration::Seconds(s) = parse_duration(vt) {
                        gap_sec = s.clamp(0.0, 0.5);
                    } else if let Ok(ms) = vt.parse::<f64>() {
                        gap_sec = (ms / 1000.0).clamp(0.0, 0.5);
                    }
                    continue;
                }
            }
            if token.eq_ignore_ascii_case("LEGATO") {
                gap_sec = 0.0;
                continue;
            }
            if token.eq_ignore_ascii_case("STACCATO") {
                gap_sec = 0.06;
                continue;
            }

            let tied = token.ends_with('~');
            let clean_tok = token.trim_end_matches('~');
            let (note_part, dur) = if let Some((n, b)) = clean_tok.split_once(':') {
                (n, parse_duration(b))
            } else {
                (clean_tok, NoteDuration::Beats(1.0))
            };

            let beat_sec = 60.0 / bpm;
            let dur_sec = match dur {
                NoteDuration::Beats(b) => b * beat_sec,
                NoteDuration::Seconds(s) => s,
            };

            if let Some(hz) = note_to_hz(note_part) {
                // Feed rate (mm/min) required to step at `hz` steps/sec (no artificial upper cap!)
                let mm_per_sec = hz / steps_per_mm;
                let feed = (mm_per_sec * 60.0).max(10.0);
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
                // Articulation gap between notes (omitted when tied with `~` or LEGATO!)
                if !tied && gap_sec > 0.001 {
                    cmds.push(format!("G4 P{gap_sec:.3}"));
                }
            } else {
                // Empty note / Rest (pure silence dwell!)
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

/// Cheerful washing-machine-style end-of-cycle chime played on the stepper motor before homing.
pub fn generate_finish_tune_gcode(music: &MusicSettings, pen_up_cmd: &str) -> Vec<String> {
    let tune_settings = MusicSettings {
        notes_text: "BPM=160 GAP=20ms E5:0.4 G#5:0.4 B5:0.4 E6:0.8 R:0.25 B5:0.35 E6:1.2".to_string(),
        bpm: 160,
        steps_per_mm: music.steps_per_mm,
        max_travel_mm: 10.0,
        axis: music.axis,
        pad_octave: 5,
        pad_use_flats: false,
        pad_beats: 0.5,
    };
    generate_music_gcode(&tune_settings, pen_up_cmd)
}

#[derive(Debug, Clone)]
pub struct MusicRollNote {
    pub label: String,
    pub hz: f64,
    pub start_sec: f64,
    pub dur_sec: f64,
}

/// Parse `settings.notes_text` into timed pitch blocks for the Live Stepper Piano-Roll.
pub fn parse_music_roll(settings: &MusicSettings) -> Vec<MusicRollNote> {
    let mut bpm = settings.bpm.max(30) as f64;
    let mut cur_t = 0.0f64;
    let mut out = Vec::new();

    for raw_line in settings.notes_text.lines() {
        let code = raw_line.split(';').next().unwrap_or("").trim();
        if code.is_empty() {
            continue;
        }
        for raw_tok in code.split_whitespace() {
            let token = raw_tok.trim();
            if token.is_empty() || token == "|" {
                continue;
            }
            if let Some((key, val)) = token.split_once('=') {
                let ku = key.trim().to_ascii_uppercase();
                let vt = val.trim();
                if ku == "BPM" || ku == "TEMPO" {
                    if let Ok(b) = vt.parse::<f64>() {
                        if b >= 20.0 {
                            bpm = b.clamp(20.0, 480.0);
                        }
                    }
                }
                continue;
            }
            if token.eq_ignore_ascii_case("LEGATO") || token.eq_ignore_ascii_case("STACCATO") {
                continue;
            }
            let clean_tok = token.trim_end_matches('~');
            let (note_part, dur) = if let Some((n, b)) = clean_tok.split_once(':') {
                (n, parse_duration(b))
            } else {
                (clean_tok, NoteDuration::Beats(1.0))
            };
            let dur_sec = match dur {
                NoteDuration::Beats(b) => b * (60.0 / bpm),
                NoteDuration::Seconds(s) => s,
            };
            if let Some(hz) = note_to_hz(note_part) {
                out.push(MusicRollNote {
                    label: note_part.to_string(),
                    hz,
                    start_sec: cur_t,
                    dur_sec,
                });
            }
            cur_t += dur_sec;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_sharps_flats_enharmonics_and_octaves() {
        let a4 = note_to_hz("A4").unwrap();
        assert!((a4 - 440.0).abs() < 1e-4);

        // Sharps & flats match enharmonic pitches
        let pairs = [
            ("C#4", "Db4"),
            ("C♯4", "D♭4"),
            ("Cs4", "DB4"),
            ("D#4", "Eb4"),
            ("F#4", "Gb4"),
            ("F4#", "G4b"),
            ("G#4", "Ab4"),
            ("A#4", "Bb4"),
            ("E#4", "F4"),
            ("Fb4", "E4"),
            ("B#3", "C4"),
            ("Cb4", "B3"),
            ("C##4", "D4"),
            ("Fx4", "G4"),
            ("Bbb4", "A4"),
            ("M69", "440Hz"),
        ];
        for (a, b) in pairs {
            let ha = note_to_hz(a).unwrap_or_else(|| panic!("Failed to parse {a}"));
            let hb = note_to_hz(b).unwrap_or_else(|| panic!("Failed to parse {b}"));
            assert!(
                (ha - hb).abs() < 1e-3,
                "{a} ({ha} Hz) should equal {b} ({hb} Hz)"
            );
        }

        // Rests return None
        for r in ["R", "P", "REST", "-", "_"] {
            assert!(note_to_hz(r).is_none(), "Expected rest for {r}");
        }
    }

    #[test]
    fn sharp_notes_not_stripped_as_comments() {
        let s = MusicSettings {
            notes_text: "# comment line\nBPM=120\n| C#4:0.5~ R:250ms F#4:e G#4:q. Bb4:1/2 PAUSE:0.5s | ; trailing comment\n".into(),
            ..Default::default()
        };
        let cmds = generate_music_gcode(&s, "M3 S0");
        let g1_count = cmds.iter().filter(|c| c.starts_with("G1 ")).count();
        assert!(
            g1_count >= 4,
            "All 4 sharp/flat notes must emit G1 commands, got {g1_count}"
        );
        assert!(cmds.iter().any(|c| c == "G4 P0.250"), "Expected 250ms empty note rest");
        assert!(cmds.iter().any(|c| c == "G4 P0.500"), "Expected 0.5s empty note rest");
    }
}
