use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::music::{generate_music_gcode, MusicAxis, MusicSettings};

/// Supported music file categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicFileKind {
    Midi,
    Audio,
    Rtttl,
    TextNotes,
}

impl MusicFileKind {
    pub fn label(self) -> &'static str {
        match self {
            MusicFileKind::Midi => "MIDI",
            MusicFileKind::Audio => "Audio (Pitch-Detected)",
            MusicFileKind::Rtttl => "RTTTL Ringtone",
            MusicFileKind::TextNotes => "Text Notes",
        }
    }
}

/// Supported file extensions for drag-and-drop & file pickers.
pub const MUSIC_FILE_EXTENSIONS: &[&str] = &[
    "mid", "midi", "mp3", "wav", "ogg", "flac", "m4a", "aac", "rtttl", "rttl", "txt",
];

pub fn is_music_file_extension(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "mid" | "midi" | "mp3" | "wav" | "ogg" | "flac" | "m4a" | "aac" | "rtttl" | "rttl"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicVoiceMode {
    /// Single melody voice played on the selected axis (Y, X, or XY diagonal).
    SingleAxis,
    /// Two simultaneous voices: melody on X axis + harmony/bass on Y axis!
    DualAxisXY,
}

impl MusicVoiceMode {
    pub fn label(self) -> &'static str {
        match self {
            MusicVoiceMode::SingleAxis => "1-Voice Melody (Single Axis)",
            MusicVoiceMode::DualAxisXY => "2-Voice Harmony (X + Y Simultaneous)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct MidiTrackInfo {
    pub index: usize,
    pub name: String,
    pub note_count: usize,
    pub is_percussion: bool,
}

#[derive(Debug, Clone)]
pub struct TimedNote {
    pub start_sec: f64,
    pub end_sec: f64,
    pub midi: u8,
    pub track: usize,
    pub channel: u8,
}

#[derive(Debug, Clone)]
pub struct DecodedAudio {
    pub sample_rate: u32,
    pub mono_samples: Vec<f32>,
    pub duration_sec: f64,
}

#[derive(Debug, Clone)]
pub struct LoadedMusicFile {
    pub path: PathBuf,
    pub filename: String,
    pub kind: MusicFileKind,
    pub detected_bpm: f64,
    pub duration_sec: f64,
    pub tracks: Vec<MidiTrackInfo>,
    pub notes: Vec<TimedNote>,
    pub raw_audio: Option<DecodedAudio>,
    pub raw_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MusicImportOptions {
    /// For MIDI: `None` = all melodic tracks combined, `Some(idx)` = single track.
    pub selected_track: Option<usize>,
    /// Skip MIDI Channel 10 percussion (channel index 9).
    pub skip_percussion: bool,
    /// 1-voice melody vs 2-voice simultaneous X+Y harmony.
    pub voice_mode: MusicVoiceMode,
    /// Semitone shift (-24..=+24) to put melody into the stepper motor's sweet spot.
    pub transpose_semitones: i32,
    /// Playback speed multiplier (0.25..=3.0).
    pub speed_scale: f64,
    /// Articulation gap between re-attacked notes in milliseconds.
    pub gap_ms: f64,
    /// Audio pitch-detection: minimum note duration in ms.
    pub audio_min_note_ms: f64,
    /// Audio pitch-detection: silence gate in dB relative to peak RMS (e.g. -34 dB).
    pub audio_silence_db: f32,
    /// Optional trim duration in seconds (`0.0` = full song).
    pub max_duration_sec: f64,
}

impl Default for MusicImportOptions {
    fn default() -> Self {
        Self {
            selected_track: None,
            skip_percussion: true,
            voice_mode: MusicVoiceMode::SingleAxis,
            transpose_semitones: 0,
            speed_scale: 1.0,
            gap_ms: 18.0,
            audio_min_note_ms: 70.0,
            audio_silence_db: -34.0,
            max_duration_sec: 0.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MusicGcodeStats {
    pub note_events: usize,
    pub gcode_lines: usize,
    pub duration_sec: f64,
    pub dual_voice_events: usize,
}

#[derive(Debug, Clone)]
struct VoiceSlice {
    start_sec: f64,
    end_sec: f64,
    midi_x: Option<u8>,
    midi_y: Option<u8>,
    reattack_x: bool,
    reattack_y: bool,
}

pub fn midi_to_hz(midi: i32) -> f64 {
    440.0 * 2.0_f64.powf((midi - 69) as f64 / 12.0)
}

pub fn midi_to_note_name(midi: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let pitch = (midi % 12) as usize;
    let octave = (midi as i32 / 12) - 1;
    format!("{}{}", NAMES[pitch], octave)
}

/// Load any supported music file (`.mid`, `.midi`, `.mp3`, `.wav`, `.ogg`, `.flac`, `.m4a`, `.aac`, `.rtttl`, `.txt`).
pub fn load_music_file(path: &Path, opts: &MusicImportOptions) -> Result<LoadedMusicFile, String> {
    let filename = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "mid" | "midi" => {
            let bytes = fs::read(path).map_err(|e| format!("Failed to read MIDI file: {e}"))?;
            parse_midi_bytes(path.to_path_buf(), filename, &bytes)
        }
        "rtttl" | "rttl" => {
            let text =
                fs::read_to_string(path).map_err(|e| format!("Failed to read RTTTL file: {e}"))?;
            parse_rtttl_str(path.to_path_buf(), filename, &text)
        }
        "txt" => {
            let text =
                fs::read_to_string(path).map_err(|e| format!("Failed to read text notes: {e}"))?;
            // Auto-detect RTTTL inside .txt if it looks like `Name:d=...,o=...,b=...:...`
            let trimmed = text.trim();
            if let Some((_, rest)) = trimmed.split_once(':') {
                if rest.contains("b=") && rest.contains(':') {
                    if let Ok(rtttl) = parse_rtttl_str(path.to_path_buf(), filename.clone(), trimmed)
                    {
                        if !rtttl.notes.is_empty() {
                            return Ok(rtttl);
                        }
                    }
                }
            }
            Ok(LoadedMusicFile {
                path: path.to_path_buf(),
                filename,
                kind: MusicFileKind::TextNotes,
                detected_bpm: 130.0,
                duration_sec: 0.0,
                tracks: Vec::new(),
                notes: Vec::new(),
                raw_audio: None,
                raw_text: Some(text),
            })
        }
        "mp3" | "wav" | "ogg" | "flac" | "m4a" | "aac" => {
            let audio = decode_audio_file(path, &ext)?;
            let notes = extract_notes_from_audio(
                &audio,
                opts.audio_min_note_ms,
                opts.audio_silence_db,
                opts.max_duration_sec,
            );
            let duration = notes
                .iter()
                .map(|n| n.end_sec)
                .fold(0.0_f64, f64::max)
                .max(audio.duration_sec.min(if opts.max_duration_sec > 0.0 {
                    opts.max_duration_sec
                } else {
                    audio.duration_sec
                }));
            Ok(LoadedMusicFile {
                path: path.to_path_buf(),
                filename,
                kind: MusicFileKind::Audio,
                detected_bpm: 120.0,
                duration_sec: duration,
                tracks: Vec::new(),
                notes,
                raw_audio: Some(audio),
                raw_text: None,
            })
        }
        _ => Err(format!(
            "Unsupported music format '.{ext}'. Supported: .mid, .midi, .mp3, .wav, .ogg, .flac, .m4a, .aac, .rtttl, .txt"
        )),
    }
}

/// Re-run YIN pitch detection on already-decoded audio when the user tweaks sensitivity / min note length / trim.
pub fn reanalyze_loaded_audio(loaded: &mut LoadedMusicFile, opts: &MusicImportOptions) {
    if let Some(ref audio) = loaded.raw_audio {
        loaded.notes = extract_notes_from_audio(
            audio,
            opts.audio_min_note_ms,
            opts.audio_silence_db,
            opts.max_duration_sec,
        );
        loaded.duration_sec = loaded
            .notes
            .iter()
            .map(|n| n.end_sec)
            .fold(0.0_f64, f64::max);
    }
}

// ============================================================================
// 1. PURE-RUST STANDARD MIDI FILE (SMF 0/1/2) PARSER
// ============================================================================

fn read_be_u16(data: &[u8], pos: &mut usize) -> Result<u16, String> {
    if *pos + 2 > data.len() {
        return Err("Unexpected EOF reading MIDI u16".into());
    }
    let v = u16::from_be_bytes([data[*pos], data[*pos + 1]]);
    *pos += 2;
    Ok(v)
}

fn read_be_u32(data: &[u8], pos: &mut usize) -> Result<u32, String> {
    if *pos + 4 > data.len() {
        return Err("Unexpected EOF reading MIDI u32".into());
    }
    let v = u32::from_be_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]]);
    *pos += 4;
    Ok(v)
}

fn read_vlq(data: &[u8], pos: &mut usize) -> Result<u32, String> {
    let mut val: u32 = 0;
    for _ in 0..4 {
        if *pos >= data.len() {
            return Err("Unexpected EOF in MIDI VLQ".into());
        }
        let b = data[*pos];
        *pos += 1;
        val = (val << 7) | (b & 0x7F) as u32;
        if b & 0x80 == 0 {
            return Ok(val);
        }
    }
    Ok(val)
}

struct RawTickNote {
    start_tick: u64,
    end_tick: u64,
    midi: u8,
    track: usize,
    channel: u8,
}

pub fn parse_midi_bytes(
    path: PathBuf,
    filename: String,
    data: &[u8],
) -> Result<LoadedMusicFile, String> {
    if data.len() < 14 || &data[0..4] != b"MThd" {
        return Err("Invalid MIDI file (missing MThd header)".into());
    }
    let mut pos = 4usize;
    let hdr_len = read_be_u32(data, &mut pos)? as usize;
    if hdr_len < 6 || pos + hdr_len > data.len() {
        return Err("Corrupt MIDI header length".into());
    }
    let _format = read_be_u16(data, &mut pos)?;
    let num_tracks = read_be_u16(data, &mut pos)? as usize;
    let division = read_be_u16(data, &mut pos)?;
    pos = 8 + hdr_len;

    let smpte_ticks_per_sec: Option<f64> = if (division & 0x8000) != 0 {
        let fps_byte = ((division >> 8) as i8).unsigned_abs() as f64;
        let fps = if (fps_byte - 29.0).abs() < 0.1 {
            29.97
        } else {
            fps_byte.max(1.0)
        };
        let tpf = (division & 0xFF).max(1) as f64;
        Some(fps * tpf)
    } else {
        None
    };
    let ticks_per_quarter = (division & 0x7FFF).max(1) as f64;

    let mut tempo_events: Vec<(u64, u32)> = vec![(0, 500_000)]; // Default 120 BPM
    let mut raw_notes: Vec<RawTickNote> = Vec::new();
    let mut tracks: Vec<MidiTrackInfo> = Vec::new();

    for track_idx in 0..num_tracks {
        // Seek to next MTrk chunk (skipping unknown chunks cleanly)
        while pos + 8 <= data.len() && &data[pos..pos + 4] != b"MTrk" {
            pos += 4;
            let skip = read_be_u32(data, &mut pos)? as usize;
            pos = pos.saturating_add(skip);
        }
        if pos + 8 > data.len() {
            break;
        }
        pos += 4; // skip "MTrk"
        let trk_len = read_be_u32(data, &mut pos)? as usize;
        let trk_end = (pos + trk_len).min(data.len());
        let trk_slice = &data[pos..trk_end];
        pos = trk_end;

        let mut tp = 0usize;
        let mut abs_tick: u64 = 0;
        let mut running_status: u8 = 0;
        let mut track_name = String::new();
        let mut active: HashMap<(u8, u8), u64> = HashMap::new(); // (channel, midi) -> start_tick
        let mut note_count = 0usize;
        let mut perc_notes = 0usize;

        while tp < trk_slice.len() {
            let delta = match read_vlq(trk_slice, &mut tp) {
                Ok(d) => d as u64,
                Err(_) => break,
            };
            abs_tick = abs_tick.saturating_add(delta);
            if tp >= trk_slice.len() {
                break;
            }

            let status = if trk_slice[tp] & 0x80 != 0 {
                let s = trk_slice[tp];
                tp += 1;
                if s < 0xF0 {
                    running_status = s;
                } else if s < 0xF8 {
                    running_status = 0;
                }
                s
            } else {
                if running_status == 0 {
                    break;
                }
                running_status
            };

            if status == 0xFF {
                if tp >= trk_slice.len() {
                    break;
                }
                let meta_type = trk_slice[tp];
                tp += 1;
                let meta_len = match read_vlq(trk_slice, &mut tp) {
                    Ok(l) => l as usize,
                    Err(_) => break,
                };
                if tp + meta_len > trk_slice.len() {
                    break;
                }
                let payload = &trk_slice[tp..tp + meta_len];
                tp += meta_len;

                if meta_type == 0x51 && payload.len() == 3 {
                    let us = ((payload[0] as u32) << 16)
                        | ((payload[1] as u32) << 8)
                        | (payload[2] as u32);
                    if us > 0 {
                        tempo_events.push((abs_tick, us));
                    }
                } else if meta_type == 0x03 && track_name.is_empty() {
                    track_name = String::from_utf8_lossy(payload).trim().to_string();
                } else if meta_type == 0x2F {
                    break;
                }
            } else if status == 0xF0 || status == 0xF7 {
                let sysex_len = match read_vlq(trk_slice, &mut tp) {
                    Ok(l) => l as usize,
                    Err(_) => break,
                };
                tp = tp.saturating_add(sysex_len).min(trk_slice.len());
            } else {
                let msg_type = status & 0xF0;
                let ch = status & 0x0F;
                match msg_type {
                    0x80 | 0x90 => {
                        if tp + 2 > trk_slice.len() {
                            break;
                        }
                        let key = trk_slice[tp] & 0x7F;
                        let vel = trk_slice[tp + 1] & 0x7F;
                        tp += 2;
                        let is_note_on = msg_type == 0x90 && vel > 0;
                        if is_note_on {
                            if let Some(prev_start) = active.insert((ch, key), abs_tick) {
                                if abs_tick > prev_start {
                                    raw_notes.push(RawTickNote {
                                        start_tick: prev_start,
                                        end_tick: abs_tick,
                                        midi: key,
                                        track: track_idx,
                                        channel: ch,
                                    });
                                    note_count += 1;
                                    if ch == 9 {
                                        perc_notes += 1;
                                    }
                                }
                            }
                        } else if let Some(start_tick) = active.remove(&(ch, key)) {
                            let end_tick = abs_tick.max(start_tick + 1);
                            raw_notes.push(RawTickNote {
                                start_tick,
                                end_tick,
                                midi: key,
                                track: track_idx,
                                channel: ch,
                            });
                            note_count += 1;
                            if ch == 9 {
                                perc_notes += 1;
                            }
                        }
                    }
                    0xA0 | 0xB0 | 0xE0 => {
                        tp = (tp + 2).min(trk_slice.len());
                    }
                    0xC0 | 0xD0 => {
                        tp = (tp + 1).min(trk_slice.len());
                    }
                    _ => {}
                }
            }
        }

        // Close any still-open notes at end of track
        for ((ch, key), start_tick) in active {
            let end_tick = abs_tick.max(start_tick + (ticks_per_quarter as u64 / 4).max(1));
            raw_notes.push(RawTickNote {
                start_tick,
                end_tick,
                midi: key,
                track: track_idx,
                channel: ch,
            });
            note_count += 1;
            if ch == 9 {
                perc_notes += 1;
            }
        }

        if note_count > 0 {
            let is_perc = perc_notes * 2 >= note_count;
            let name = if track_name.is_empty() {
                if is_perc {
                    format!("Track {} (Drums)", track_idx + 1)
                } else {
                    format!("Track {}", track_idx + 1)
                }
            } else {
                track_name
            };
            tracks.push(MidiTrackInfo {
                index: track_idx,
                name,
                note_count,
                is_percussion: is_perc,
            });
        }
    }

    if raw_notes.is_empty() {
        return Err("No playable notes found in this MIDI file.".into());
    }

    // Build sorted tempo map (deduplicating same tick by keeping last tempo change at that tick)
    tempo_events.sort_by_key(|&(t, _)| t);
    let mut merged_tempos: Vec<(u64, u32)> = Vec::new();
    for (tick, us) in tempo_events {
        if let Some(last) = merged_tempos.last_mut() {
            if last.0 == tick {
                last.1 = us;
                continue;
            }
        }
        merged_tempos.push((tick, us));
    }

    // Precompute cumulative seconds at each tempo segment boundary
    let mut tempo_segs: Vec<(u64, f64, f64)> = Vec::with_capacity(merged_tempos.len()); // (tick, start_sec, sec_per_tick)
    let mut cum_sec = 0.0_f64;
    for i in 0..merged_tempos.len() {
        let (t, us) = merged_tempos[i];
        if i > 0 {
            let (prev_t, _, prev_spt) = tempo_segs[i - 1];
            cum_sec += (t - prev_t) as f64 * prev_spt;
        }
        let spt = (us as f64 / 1_000_000.0) / ticks_per_quarter;
        tempo_segs.push((t, cum_sec, spt));
    }

    let tick_to_sec = |tick: u64| -> f64 {
        if let Some(tps) = smpte_ticks_per_sec {
            return tick as f64 / tps;
        }
        let idx = match tempo_segs.binary_search_by_key(&tick, |&(t, _, _)| t) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let (base_t, base_sec, spt) = tempo_segs[idx];
        base_sec + (tick.saturating_sub(base_t) as f64) * spt
    };

    let mut notes: Vec<TimedNote> = raw_notes
        .into_iter()
        .map(|n| TimedNote {
            start_sec: tick_to_sec(n.start_tick),
            end_sec: tick_to_sec(n.end_tick),
            midi: n.midi,
            track: n.track,
            channel: n.channel,
        })
        .collect();
    notes.sort_by(|a, b| {
        a.start_sec
            .total_cmp(&b.start_sec)
            .then_with(|| b.midi.cmp(&a.midi))
    });

    let duration_sec = notes.iter().map(|n| n.end_sec).fold(0.0_f64, f64::max);
    let first_us = merged_tempos
        .iter()
        .find(|&&(t, _)| t == 0)
        .or_else(|| merged_tempos.first())
        .map(|&(_, us)| us)
        .unwrap_or(500_000);
    let detected_bpm = (60_000_000.0 / first_us as f64).clamp(30.0, 300.0);

    Ok(LoadedMusicFile {
        path,
        filename,
        kind: MusicFileKind::Midi,
        detected_bpm,
        duration_sec,
        tracks,
        notes,
        raw_audio: None,
        raw_text: None,
    })
}

// ============================================================================
// 2. PURE-RUST RTTTL RINGTONE PARSER
// ============================================================================

pub fn parse_rtttl_str(
    path: PathBuf,
    filename: String,
    input: &str,
) -> Result<LoadedMusicFile, String> {
    let trimmed = input.trim();
    let mut parts = trimmed.splitn(3, ':');
    let _title = parts
        .next()
        .ok_or_else(|| "Invalid RTTTL: missing title".to_string())?;
    let defaults_str = parts
        .next()
        .ok_or_else(|| "Invalid RTTTL: missing defaults section".to_string())?;
    let body = parts
        .next()
        .ok_or_else(|| "Invalid RTTTL: missing notes section".to_string())?;

    let mut def_dur: f64 = 4.0;
    let mut def_oct: i32 = 6;
    let mut bpm: f64 = 120.0;

    for kv in defaults_str.split(',') {
        if let Some((k, v)) = kv.split_once('=') {
            match k.trim().to_ascii_lowercase().as_str() {
                "d" => {
                    if let Ok(d) = v.trim().parse::<f64>() {
                        if d > 0.0 {
                            def_dur = d;
                        }
                    }
                }
                "o" => {
                    if let Ok(o) = v.trim().parse::<i32>() {
                        def_oct = o.clamp(2, 7);
                    }
                }
                "b" => {
                    if let Ok(b) = v.trim().parse::<f64>() {
                        if b >= 25.0 {
                            bpm = b.clamp(25.0, 400.0);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let whole_sec = (60.0 / bpm) * 4.0;
    let mut t = 0.0_f64;
    let mut notes = Vec::new();

    for raw in body.split(',') {
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        let bytes = tok.as_bytes();
        let mut i = 0;

        // Leading duration digits (1, 2, 4, 8, 16, 32)
        let dur_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let dur_val: f64 = if i > dur_start {
            tok[dur_start..i].parse::<f64>().unwrap_or(def_dur).max(1.0)
        } else {
            def_dur
        };

        if i >= bytes.len() {
            continue;
        }
        let letter = (bytes[i] as char).to_ascii_lowercase();
        i += 1;

        let mut sharp = false;
        let mut dotted = false;
        let mut oct = def_oct;

        while i < bytes.len() {
            let ch = bytes[i] as char;
            match ch {
                '#' => sharp = true,
                '.' => dotted = true,
                '0'..='9' => oct = (ch as i32) - ('0' as i32),
                _ => {}
            }
            i += 1;
        }

        let mut sec = whole_sec / dur_val;
        if dotted {
            sec *= 1.5;
        }

        let base = match letter {
            'c' => Some(0),
            'd' => Some(2),
            'e' => Some(4),
            'f' => Some(5),
            'g' => Some(7),
            'a' => Some(9),
            'b' => Some(11),
            _ => None, // 'p' pause
        };
        if let Some(semi) = base {
            let midi = ((oct + 1) * 12 + semi + if sharp { 1 } else { 0 }).clamp(24, 108) as u8;
            notes.push(TimedNote {
                start_sec: t,
                end_sec: t + sec,
                midi,
                track: 0,
                channel: 0,
            });
        }
        t += sec;
    }

    if notes.is_empty() {
        return Err("No playable notes found in RTTTL file.".into());
    }

    Ok(LoadedMusicFile {
        path,
        filename,
        kind: MusicFileKind::Rtttl,
        detected_bpm: bpm,
        duration_sec: t,
        tracks: Vec::new(),
        notes,
        raw_audio: None,
        raw_text: None,
    })
}

// ============================================================================
// 3. PURE-RUST AUDIO DECODER (SYMPHONIA) + YIN PITCH DETECTOR
// ============================================================================

fn decode_audio_file(path: &Path, ext: &str) -> Result<DecodedAudio, String> {
    let file = File::open(path).map_err(|e| format!("Failed to open audio file: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if !ext.is_empty() {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("Unsupported or invalid audio file: {e}"))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "No decodable audio track found.".to_string())?;

    let track_id = track.id;
    let src_sr = track.codec_params.sample_rate.unwrap_or(44_100);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Failed to initialize audio decoder: {e}"))?;

    let mut mono = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    // Cap raw decode at 12 minutes of audio so huge files don't blow memory
    let max_src_samples = (src_sr as usize).saturating_mul(12 * 60);

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        };

        let spec = *decoded.spec();
        let channels = spec.channels.count().max(1);
        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }

        let buf = sample_buf.get_or_insert_with(|| {
            SampleBuffer::<f32>::new(decoded.capacity() as u64, spec)
        });
        if buf.capacity() < decoded.capacity() * channels {
            *buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        buf.copy_interleaved_ref(decoded);
        let interleaved = buf.samples();

        for frame in interleaved.chunks_exact(channels) {
            let sum: f32 = frame.iter().copied().sum();
            mono.push(sum / channels as f32);
        }

        if mono.len() >= max_src_samples {
            break;
        }
    }

    if mono.is_empty() {
        return Err("Audio file contained no decodable samples.".into());
    }

    let duration_sec = mono.len() as f64 / src_sr as f64;

    // Downsample to 22050 Hz if higher so YIN pitch tracking is fast & sharp for musical notes (65..2400 Hz)
    const TARGET_SR: u32 = 22_050;
    let (sample_rate, mono_samples) = if src_sr > TARGET_SR + 1000 {
        let ratio = src_sr as f64 / TARGET_SR as f64;
        let out_len = (mono.len() as f64 / ratio) as usize;
        let mut out = Vec::with_capacity(out_len);
        for i in 0..out_len {
            let src_pos = i as f64 * ratio;
            let idx = src_pos as usize;
            let frac = (src_pos - idx as f64) as f32;
            let a = mono[idx.min(mono.len() - 1)];
            let b = mono[(idx + 1).min(mono.len() - 1)];
            out.push(a + (b - a) * frac);
        }
        (TARGET_SR, out)
    } else {
        (src_sr, mono)
    };

    Ok(DecodedAudio {
        sample_rate,
        mono_samples,
        duration_sec,
    })
}

/// Estimate pitch in Hz for a mono frame using the YIN algorithm (Cheveigné & Kawahara, 2002).
fn yin_detect_pitch_hz(frame: &[f32], sample_rate: u32) -> Option<f64> {
    let n = frame.len();
    let half = n / 2;
    let tau_min = ((sample_rate as f64) / 2200.0).floor().max(2.0) as usize;
    let tau_max = ((sample_rate as f64) / 65.0).ceil() as usize;
    let tau_max = tau_max.min(half.saturating_sub(2));
    if tau_max <= tau_min + 2 {
        return None;
    }

    let mut diff = vec![0.0_f64; tau_max + 2];
    for tau in 1..=tau_max + 1 {
        let mut sum = 0.0_f64;
        for j in 0..half {
            let d = (frame[j] - frame[j + tau]) as f64;
            sum += d * d;
        }
        diff[tau] = sum;
    }

    let mut cmnd = vec![1.0_f64; tau_max + 2];
    let mut running_sum = 0.0_f64;
    for tau in 1..=tau_max + 1 {
        running_sum += diff[tau];
        cmnd[tau] = if running_sum > 1e-12 {
            diff[tau] * tau as f64 / running_sum
        } else {
            1.0
        };
    }

    // Search for the first local minimum below strict threshold (avoids subharmonic octave errors!)
    const THRESHOLD: f64 = 0.22;
    let mut best_tau: Option<usize> = None;
    let mut tau = tau_min;
    while tau <= tau_max {
        if cmnd[tau] < THRESHOLD {
            while tau + 1 <= tau_max && cmnd[tau + 1] < cmnd[tau] {
                tau += 1;
            }
            best_tau = Some(tau);
            break;
        }
        tau += 1;
    }

    // Fallback to global minimum if moderately periodic
    let tau = match best_tau {
        Some(t) => t,
        None => {
            let mut min_t = tau_min;
            let mut min_v = cmnd[tau_min];
            for t in (tau_min + 1)..=tau_max {
                if cmnd[t] < min_v {
                    min_v = cmnd[t];
                    min_t = t;
                }
            }
            if min_v > 0.32 {
                return None;
            }
            min_t
        }
    };

    // Parabolic interpolation around `tau` for sub-sample frequency precision
    let better_tau = if tau > 1 && tau + 1 < cmnd.len() {
        let s0 = cmnd[tau - 1];
        let s1 = cmnd[tau];
        let s2 = cmnd[tau + 1];
        let denom = 2.0 * (2.0 * s1 - s2 - s0);
        if denom.abs() > 1e-9 {
            let delta = ((s2 - s0) / denom).clamp(-0.5, 0.5);
            tau as f64 + delta
        } else {
            tau as f64
        }
    } else {
        tau as f64
    };

    if better_tau <= 1.0 {
        None
    } else {
        Some(sample_rate as f64 / better_tau)
    }
}

/// Extract monophonic melody notes from decoded mono PCM audio using windowed YIN + median smoothing.
pub fn extract_notes_from_audio(
    audio: &DecodedAudio,
    min_note_ms: f64,
    silence_db: f32,
    max_duration_sec: f64,
) -> Vec<TimedNote> {
    let sr = audio.sample_rate.max(8000);
    let max_samples = if max_duration_sec > 0.5 {
        ((max_duration_sec * sr as f64) as usize).min(audio.mono_samples.len())
    } else {
        audio.mono_samples.len()
    };
    let samples = &audio.mono_samples[..max_samples];

    let frame_size = ((sr as f64 * 0.046) as usize).clamp(512, 2048);
    let hop_size = (frame_size / 2).max(256);
    if samples.len() < frame_size {
        return Vec::new();
    }

    // Pass 1: find peak RMS to compute relative silence gate
    let mut peak_rms: f32 = 1e-6;
    let mut frame_rms = Vec::new();
    let mut start = 0usize;
    while start + frame_size <= samples.len() {
        let slice = &samples[start..start + frame_size];
        let sq: f32 = slice.iter().map(|&s| s * s).sum();
        let rms = (sq / frame_size as f32).sqrt();
        if rms > peak_rms {
            peak_rms = rms;
        }
        frame_rms.push(rms);
        start += hop_size;
    }

    let rms_gate = peak_rms * 10.0_f32.powf(silence_db.clamp(-60.0, -6.0) / 20.0);

    // Pass 2: detect MIDI note per frame
    let mut raw_midi: Vec<Option<u8>> = Vec::with_capacity(frame_rms.len());
    for (idx, &rms) in frame_rms.iter().enumerate() {
        if rms < rms_gate {
            raw_midi.push(None);
            continue;
        }
        let s0 = idx * hop_size;
        let frame = &samples[s0..s0 + frame_size];
        if let Some(hz) = yin_detect_pitch_hz(frame, sr) {
            let midi = (69.0 + 12.0 * (hz / 440.0).log2()).round() as i32;
            if (36..=96).contains(&midi) {
                raw_midi.push(Some(midi as u8));
            } else {
                raw_midi.push(None);
            }
        } else {
            raw_midi.push(None);
        }
    }

    // Pass 3: 3-frame glitch filter (remove isolated single-frame jumps)
    let mut smoothed = raw_midi.clone();
    for i in 1..raw_midi.len().saturating_sub(1) {
        if raw_midi[i - 1] == raw_midi[i + 1] && raw_midi[i] != raw_midi[i - 1] {
            smoothed[i] = raw_midi[i - 1];
        }
    }

    // Pass 4: merge adjacent identical MIDI pitches into TimedNote spans
    let hop_sec = hop_size as f64 / sr as f64;
    let min_sec = (min_note_ms / 1000.0).clamp(0.025, 0.5);
    let mut notes = Vec::new();
    let mut cur_note: Option<(u8, usize)> = None;

    for (i, &m) in smoothed.iter().enumerate() {
        match (cur_note, m) {
            (Some((cm, s_idx)), Some(nm)) if cm == nm => {
                let _ = (cm, s_idx);
            }
            (Some((cm, s_idx)), other) => {
                let t0 = s_idx as f64 * hop_sec;
                let t1 = i as f64 * hop_sec;
                if t1 - t0 >= min_sec {
                    notes.push(TimedNote {
                        start_sec: t0,
                        end_sec: t1,
                        midi: cm,
                        track: 0,
                        channel: 0,
                    });
                }
                cur_note = other.map(|nm| (nm, i));
            }
            (None, Some(nm)) => {
                cur_note = Some((nm, i));
            }
            (None, None) => {}
        }
    }
    if let Some((cm, s_idx)) = cur_note {
        let t0 = s_idx as f64 * hop_sec;
        let t1 = smoothed.len() as f64 * hop_sec;
        if t1 - t0 >= min_sec {
            notes.push(TimedNote {
                start_sec: t0,
                end_sec: t1,
                midi: cm,
                track: 0,
                channel: 0,
            });
        }
    }

    notes
}

// ============================================================================
// 4. TIMELINE SLICER -> STEPPER G-CODE & EDITABLE NOTES TEXT
// ============================================================================

fn build_voice_slices(loaded: &LoadedMusicFile, opts: &MusicImportOptions) -> Vec<VoiceSlice> {
    let speed = opts.speed_scale.clamp(0.2, 4.0);
    let max_t = if opts.max_duration_sec > 0.5 {
        Some(opts.max_duration_sec)
    } else {
        None
    };

    // Filter notes by track, percussion, and optional max duration
    let mut filtered: Vec<(f64, f64, u8)> = Vec::new();
    for n in &loaded.notes {
        if let Some(trk) = opts.selected_track {
            if n.track != trk {
                continue;
            }
        } else if opts.skip_percussion && n.channel == 9 {
            continue;
        }
        let s = n.start_sec / speed;
        let mut e = n.end_sec / speed;
        if let Some(lim) = max_t {
            if s >= lim {
                continue;
            }
            e = e.min(lim);
        }
        if e - s < 0.005 {
            continue;
        }
        let shifted = (n.midi as i32 + opts.transpose_semitones).clamp(24, 108) as u8;
        filtered.push((s, e, shifted));
    }

    if filtered.is_empty() {
        return Vec::new();
    }

    // Normalize leading silence so song begins immediately (trim dead silence > 0.25s at start)
    let first_start = filtered
        .iter()
        .map(|&(s, _, _)| s)
        .fold(f64::INFINITY, f64::min);
    if first_start > 0.25 && first_start.is_finite() {
        for item in &mut filtered {
            item.0 -= first_start;
            item.1 -= first_start;
        }
    }

    // O(N log N) sweep-line over note start/end events
    #[derive(Clone, Copy)]
    struct SweepEv {
        t: f64,
        is_start: bool,
        id: usize,
        midi: u8,
    }
    let mut events = Vec::with_capacity(filtered.len() * 2);
    for (id, &(s, e, midi)) in filtered.iter().enumerate() {
        events.push(SweepEv {
            t: s,
            is_start: true,
            id,
            midi,
        });
        events.push(SweepEv {
            t: e,
            is_start: false,
            id,
            midi,
        });
    }
    // Sort by time; process Note Offs before Note Ons at identical timestamps
    events.sort_by(|a, b| {
        a.t.total_cmp(&b.t)
            .then_with(|| a.is_start.cmp(&b.is_start))
    });

    let mut active: Vec<(usize, u8, f64)> = Vec::new(); // (id, midi, start_t)
    let mut slices: Vec<VoiceSlice> = Vec::new();
    let mut i = 0usize;

    while i < events.len() {
        let t0 = events[i].t;
        // Apply all events at timestamp t0 (within 0.1 ms tolerance)
        while i < events.len() && (events[i].t - t0).abs() < 1e-4 {
            let ev = events[i];
            if ev.is_start {
                active.push((ev.id, ev.midi, ev.t));
            } else if let Some(pos) = active.iter().position(|&(id, _, _)| id == ev.id) {
                active.swap_remove(pos);
            }
            i += 1;
        }
        if i >= events.len() {
            break;
        }
        let t1 = events[i].t;
        if t1 - t0 < 0.004 {
            continue;
        }

        // Pick highest pitch (melody) and lowest distinct pitch (harmony/bass in DualAxisXY)
        let mut top: Option<(u8, bool)> = None;
        for &(_, midi, st) in &active {
            let started_here = (st - t0).abs() < 0.004;
            match top {
                None => top = Some((midi, started_here)),
                Some((tm, tre)) if midi > tm || (midi == tm && started_here && !tre) => {
                    top = Some((midi, started_here));
                }
                _ => {}
            }
        }

        let (midi_x, reattack_x, midi_y, reattack_y) = match top {
            None => (None, false, None, false),
            Some((top_m, top_re)) => {
                if opts.voice_mode == MusicVoiceMode::DualAxisXY {
                    let mut bot: Option<(u8, bool)> = None;
                    for &(_, midi, st) in &active {
                        if midi == top_m {
                            continue;
                        }
                        let started_here = (st - t0).abs() < 0.004;
                        match bot {
                            None => bot = Some((midi, started_here)),
                            Some((bm, bre))
                                if midi < bm || (midi == bm && started_here && !bre) =>
                            {
                                bot = Some((midi, started_here));
                            }
                            _ => {}
                        }
                    }
                    match bot {
                        Some((bm, bre)) => (Some(top_m), top_re, Some(bm), bre),
                        None => (Some(top_m), top_re, None, false),
                    }
                } else {
                    (Some(top_m), top_re, None, false)
                }
            }
        };

        // Merge consecutive identical slices unless there is an explicit re-attack
        if let Some(prev) = slices.last_mut() {
            if prev.midi_x == midi_x
                && prev.midi_y == midi_y
                && !reattack_x
                && !reattack_y
                && (prev.end_sec - t0).abs() < 0.004
            {
                prev.end_sec = t1;
                continue;
            }
        }

        slices.push(VoiceSlice {
            start_sec: t0,
            end_sec: t1,
            midi_x,
            midi_y,
            reattack_x,
            reattack_y,
        });
    }

    slices
}

/// Convert a loaded music file directly into GRBL stepper G-code + statistics.
pub fn generate_gcode_from_music_file(
    loaded: &LoadedMusicFile,
    opts: &MusicImportOptions,
    music_settings: &MusicSettings,
    pen_up_cmd: &str,
) -> (Vec<String>, MusicGcodeStats) {
    // Plain text notes file uses the existing Stepper Music parser directly!
    if loaded.kind == MusicFileKind::TextNotes {
        if let Some(ref text) = loaded.raw_text {
            let mut tmp = music_settings.clone();
            tmp.notes_text = text.clone();
            let cmds = generate_music_gcode(&tmp, pen_up_cmd);
            let g1s = cmds.iter().filter(|l| l.starts_with("G1 ")).count();
            return (
                cmds.clone(),
                MusicGcodeStats {
                    note_events: g1s,
                    gcode_lines: cmds.len(),
                    duration_sec: 0.0,
                    dual_voice_events: 0,
                },
            );
        }
    }

    let slices = build_voice_slices(loaded, opts);
    let steps_per_mm = music_settings.steps_per_mm.max(1.0);
    let max_travel = music_settings.max_travel_mm.clamp(10.0, 300.0);
    let gap_sec = (opts.gap_ms / 1000.0).clamp(0.0, 0.12);

    let mut cmds = Vec::new();
    cmds.push(format!(
        "; Ink Code Stepper Music — Source: {} ({})",
        loaded.filename,
        loaded.kind.label()
    ));
    cmds.push(format!(
        "; Mode: {} | Travel: {:.0} mm | Steps/mm: {:.1} | Speed: {:.2}x | Transpose: {:+} st",
        opts.voice_mode.label(),
        max_travel,
        steps_per_mm,
        opts.speed_scale,
        opts.transpose_semitones
    ));

    if !pen_up_cmd.trim().is_empty() {
        cmds.push(pen_up_cmd.trim().to_string());
    }
    cmds.push("G21".to_string());
    cmds.push("G91".to_string());

    let mut pos_x: f64 = 0.0;
    let mut dir_x: f64 = 1.0;
    let mut pos_y: f64 = 0.0;
    let mut dir_y: f64 = 1.0;

    let mut note_events = 0usize;
    let mut dual_voice_events = 0usize;
    let mut total_dur = 0.0_f64;

    for (idx, sl) in slices.iter().enumerate() {
        let mut dur = sl.end_sec - sl.start_sec;
        if dur < 0.004 {
            continue;
        }
        total_dur += dur;

        // Check if current slice has a note and next slice re-attacks a note so we can insert a crisp articulation gap
        let has_note = sl.midi_x.is_some() || sl.midi_y.is_some();
        let next_reattacks = slices
            .get(idx + 1)
            .map(|nxt| {
                (nxt.reattack_x && nxt.midi_x.is_some()) || (nxt.reattack_y && nxt.midi_y.is_some())
            })
            .unwrap_or(false);
        let pause_after = if has_note && next_reattacks && gap_sec > 0.001 && dur > gap_sec * 2.2 {
            dur -= gap_sec;
            gap_sec
        } else {
            0.0
        };

        match opts.voice_mode {
            MusicVoiceMode::SingleAxis => {
                if let Some(midi) = sl.midi_x {
                    note_events += 1;
                    let hz = midi_to_hz(midi as i32);
                    let mm_per_sec = hz / steps_per_mm;
                    let feed = (mm_per_sec * 60.0).max(10.0);
                    let mut rem_dist = mm_per_sec * dur;

                    while rem_dist > 0.01 {
                        let room = if dir_y > 0.0 {
                            (max_travel - pos_y).max(0.0)
                        } else {
                            pos_y.max(0.0)
                        };
                        if room < 0.05 {
                            dir_y = -dir_y;
                            continue;
                        }
                        let step_dist = rem_dist.min(room);
                        let signed = step_dist * dir_y;
                        pos_y = (pos_y + signed).clamp(0.0, max_travel);
                        rem_dist -= step_dist;

                        let move_cmd = match music_settings.axis {
                            MusicAxis::Y => format!("G1 Y{signed:.3} F{feed:.1}"),
                            MusicAxis::X => format!("G1 X{signed:.3} F{feed:.1}"),
                            MusicAxis::XY => {
                                let comp = signed * std::f64::consts::FRAC_1_SQRT_2;
                                format!("G1 X{comp:.3} Y{comp:.3} F{feed:.1}")
                            }
                        };
                        cmds.push(move_cmd);

                        if (dir_y > 0.0 && pos_y >= max_travel - 0.05)
                            || (dir_y < 0.0 && pos_y <= 0.05)
                        {
                            dir_y = -dir_y;
                        }
                    }
                } else {
                    cmds.push(format!("G4 P{dur:.3}"));
                }
            }
            MusicVoiceMode::DualAxisXY => {
                let vx = sl
                    .midi_x
                    .map(|m| midi_to_hz(m as i32) / steps_per_mm)
                    .unwrap_or(0.0);
                let vy = sl
                    .midi_y
                    .map(|m| midi_to_hz(m as i32) / steps_per_mm)
                    .unwrap_or(0.0);

                if vx <= 0.0 && vy <= 0.0 {
                    cmds.push(format!("G4 P{dur:.3}"));
                } else {
                    note_events += 1;
                    if vx > 0.0 && vy > 0.0 {
                        dual_voice_events += 1;
                    }
                    // Combined Euclidean feed rate makes GRBL move X at exact velocity vx and Y at exact velocity vy!
                    let feed = ((vx * vx + vy * vy).sqrt() * 60.0).max(10.0);
                    let mut rem_t = dur;

                    while rem_t > 0.002 {
                        let mut dt = rem_t;
                        if vx > 0.0 {
                            let room_x = if dir_x > 0.0 {
                                (max_travel - pos_x).max(0.0)
                            } else {
                                pos_x.max(0.0)
                            };
                            if room_x < 0.05 {
                                dir_x = -dir_x;
                                continue;
                            }
                            dt = dt.min(room_x / vx);
                        }
                        if vy > 0.0 {
                            let room_y = if dir_y > 0.0 {
                                (max_travel - pos_y).max(0.0)
                            } else {
                                pos_y.max(0.0)
                            };
                            if room_y < 0.05 {
                                dir_y = -dir_y;
                                continue;
                            }
                            dt = dt.min(room_y / vy);
                        }
                        if dt < 1e-4 {
                            break;
                        }

                        let dx = vx * dt * dir_x;
                        let dy = vy * dt * dir_y;
                        pos_x = (pos_x + dx).clamp(0.0, max_travel);
                        pos_y = (pos_y + dy).clamp(0.0, max_travel);
                        rem_t -= dt;

                        if vx > 0.0 && vy > 0.0 {
                            cmds.push(format!("G1 X{dx:.3} Y{dy:.3} F{feed:.1}"));
                        } else if vx > 0.0 {
                            cmds.push(format!("G1 X{dx:.3} F{feed:.1}"));
                        } else {
                            cmds.push(format!("G1 Y{dy:.3} F{feed:.1}"));
                        }

                        if vx > 0.0
                            && ((dir_x > 0.0 && pos_x >= max_travel - 0.05)
                                || (dir_x < 0.0 && pos_x <= 0.05))
                        {
                            dir_x = -dir_x;
                        }
                        if vy > 0.0
                            && ((dir_y > 0.0 && pos_y >= max_travel - 0.05)
                                || (dir_y < 0.0 && pos_y <= 0.05))
                        {
                            dir_y = -dir_y;
                        }
                    }
                }
            }
        }

        if pause_after > 0.001 {
            cmds.push(format!("G4 P{pause_after:.3}"));
        }
    }

    // Return back to relative origin (0, 0)
    match opts.voice_mode {
        MusicVoiceMode::SingleAxis => {
            if pos_y.abs() > 0.05 {
                let back = -pos_y;
                let return_cmd = match music_settings.axis {
                    MusicAxis::Y => format!("G0 Y{back:.3}"),
                    MusicAxis::X => format!("G0 X{back:.3}"),
                    MusicAxis::XY => {
                        let comp = back * std::f64::consts::FRAC_1_SQRT_2;
                        format!("G0 X{comp:.3} Y{comp:.3}")
                    }
                };
                cmds.push(return_cmd);
            }
        }
        MusicVoiceMode::DualAxisXY => {
            if pos_x.abs() > 0.05 || pos_y.abs() > 0.05 {
                cmds.push(format!("G0 X{:.3} Y{:.3}", -pos_x, -pos_y));
            }
        }
    }

    cmds.push("G90".to_string());

    let stats = MusicGcodeStats {
        note_events,
        gcode_lines: cmds.len(),
        duration_sec: total_dur,
        dual_voice_events,
    };
    (cmds, stats)
}

/// Convert the extracted melody from any loaded music file into Ink Code editable Stepper Music text!
pub fn export_music_file_to_notes_text(
    loaded: &LoadedMusicFile,
    opts: &MusicImportOptions,
) -> String {
    if loaded.kind == MusicFileKind::TextNotes {
        return loaded.raw_text.clone().unwrap_or_default();
    }

    let mut mono_opts = opts.clone();
    mono_opts.voice_mode = MusicVoiceMode::SingleAxis;
    let slices = build_voice_slices(loaded, &mono_opts);
    if slices.is_empty() {
        return String::new();
    }

    let bpm = (loaded.detected_bpm * opts.speed_scale).clamp(30.0, 360.0);
    let mut out = format!("# Imported from {}\nBPM={:.0}\n", loaded.filename, bpm);
    let mut col = 0usize;

    for sl in &slices {
        let dur_ms = ((sl.end_sec - sl.start_sec) * 1000.0).round() as u64;
        if dur_ms < 10 {
            continue;
        }
        let tok = match sl.midi_x {
            Some(midi) => format!("{}:{}ms", midi_to_note_name(midi), dur_ms),
            None => format!("R:{}ms", dur_ms),
        };
        if col > 0 {
            out.push(' ');
        }
        out.push_str(&tok);
        col += 1;
        if col >= 8 {
            out.push('\n');
            col = 0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal valid Format-0 MIDI file with two simultaneous voices (A4 + A3) and a rest.
    fn make_test_midi_bytes() -> Vec<u8> {
        let mut trk = Vec::new();
        // Set tempo = 500,000 us/quarter (120 BPM) at tick 0
        trk.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]);
        // Track name "Lead"
        trk.extend_from_slice(&[0x00, 0xFF, 0x03, 0x04, b'L', b'e', b'a', b'd']);
        // Note On A4 (69) and A3 (57) at tick 0
        trk.extend_from_slice(&[0x00, 0x90, 69, 100]);
        trk.extend_from_slice(&[0x00, 0x90, 57, 90]);
        // Note Off both after 480 ticks (0.5s at 120 BPM, tpq=480) -> VLQ 480 = 0x83 0x60
        trk.extend_from_slice(&[0x83, 0x60, 0x80, 69, 0]);
        trk.extend_from_slice(&[0x00, 0x80, 57, 0]);
        // Rest 480 ticks, then C#5 (73) for 480 ticks
        trk.extend_from_slice(&[0x83, 0x60, 0x90, 73, 100]);
        trk.extend_from_slice(&[0x83, 0x60, 0x80, 73, 0]);
        // End of track
        trk.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);

        let mut midi = Vec::new();
        midi.extend_from_slice(b"MThd");
        midi.extend_from_slice(&6u32.to_be_bytes());
        midi.extend_from_slice(&0u16.to_be_bytes()); // format 0
        midi.extend_from_slice(&1u16.to_be_bytes()); // 1 track
        midi.extend_from_slice(&480u16.to_be_bytes()); // 480 tpq
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(trk.len() as u32).to_be_bytes());
        midi.extend_from_slice(&trk);
        midi
    }

    #[test]
    fn midi_parser_and_dual_axis_gcode_work() {
        let bytes = make_test_midi_bytes();
        let loaded = parse_midi_bytes(PathBuf::from("test.mid"), "test.mid".into(), &bytes)
            .expect("MIDI parse should succeed");
        assert_eq!(loaded.kind, MusicFileKind::Midi);
        assert_eq!(loaded.notes.len(), 3);
        assert!((loaded.detected_bpm - 120.0).abs() < 0.5);
        assert_eq!(loaded.tracks.len(), 1);
        assert_eq!(loaded.tracks[0].name, "Lead");

        let opts = MusicImportOptions {
            voice_mode: MusicVoiceMode::DualAxisXY,
            ..Default::default()
        };
        let music_cfg = MusicSettings::default();
        let (cmds, stats) = generate_gcode_from_music_file(&loaded, &opts, &music_cfg, "M3 S0");
        assert!(stats.dual_voice_events >= 1, "Expected 2-voice X+Y chord");
        assert!(
            cmds.iter().any(|c| c.starts_with("G1 X") && c.contains(" Y")),
            "Expected simultaneous G1 X.. Y.. command"
        );
        assert!(
            cmds.iter().any(|c| c.starts_with("G4 P0.500")),
            "Expected 0.5s rest dwell"
        );
    }

    #[test]
    fn rtttl_parser_extracts_notes_and_rests() {
        let rtttl = "Test:d=4,o=5,b=120:8c,8c#,p,2g.";
        let loaded = parse_rtttl_str(PathBuf::from("test.rtttl"), "test.rtttl".into(), rtttl)
            .expect("RTTTL parse should succeed");
        assert_eq!(loaded.notes.len(), 3);
        assert_eq!(loaded.notes[0].midi, 72); // C5
        assert_eq!(loaded.notes[1].midi, 73); // C#5
        assert_eq!(loaded.notes[2].midi, 79); // G5
        // Verify rest gap between C#5 and G5
        assert!(loaded.notes[2].start_sec > loaded.notes[1].end_sec + 0.4);
    }

    #[test]
    fn yin_pitch_detector_finds_sine_melody() {
        let sr = 22_050u32;
        let mut samples = Vec::new();
        // 0.35s of A4 (440 Hz), 0.25s silence, 0.35s of E5 (659.25 Hz)
        for i in 0..(sr as f64 * 0.35) as usize {
            let t = i as f64 / sr as f64;
            samples.push((2.0 * std::f64::consts::PI * 440.0 * t).sin() as f32 * 0.8);
        }
        samples.resize(samples.len() + (sr as f64 * 0.25) as usize, 0.0);
        for i in 0..(sr as f64 * 0.35) as usize {
            let t = i as f64 / sr as f64;
            samples.push((2.0 * std::f64::consts::PI * 659.255 * t).sin() as f32 * 0.8);
        }
        let audio = DecodedAudio {
            sample_rate: sr,
            duration_sec: samples.len() as f64 / sr as f64,
            mono_samples: samples,
        };
        let notes = extract_notes_from_audio(&audio, 70.0, -34.0, 0.0);
        assert_eq!(notes.len(), 2, "Expected 2 detected notes, got {notes:?}");
        assert_eq!(notes[0].midi, 69, "Expected A4 (69)");
        assert_eq!(notes[1].midi, 76, "Expected E5 (76)");
    }
}
