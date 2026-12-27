use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serialport::SerialPort;

use crate::gcode::strip_gcode_comments;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineStatus {
    Disconnected,
    Idle,
    Run,
    Hold,
    Jog,
    Alarm,
    Home,
    Unknown,
}

impl MachineStatus {
    pub fn label(self) -> &'static str {
        match self {
            MachineStatus::Disconnected => "Disconnected",
            MachineStatus::Idle => "Idle",
            MachineStatus::Run => "Run",
            MachineStatus::Hold => "Hold",
            MachineStatus::Jog => "Jog",
            MachineStatus::Alarm => "ALARM",
            MachineStatus::Home => "Homing",
            MachineStatus::Unknown => "Connected",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogDirection {
    Tx,
    Rx,
    Info,
    Error,
}

#[derive(Debug, Clone)]
pub struct ConsoleEntry {
    pub direction: LogDirection,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct GrblSharedState {
    pub connected: bool,
    pub port_name: String,
    pub baud_rate: u32,
    pub status: MachineStatus,
    pub mpos: [f64; 3],
    pub wpos: [f64; 3],
    pub cmd_pos: [f64; 3],
    pub pen_down: bool,
    pub feed_rate: f64,
    pub limit_pins: String,
    pub streaming: bool,
    pub paused: bool,
    pub stream_sent: usize,
    pub stream_total: usize,
    pub stream_elapsed_sec: f64,
    pub logs: Vec<ConsoleEntry>,
}

impl Default for GrblSharedState {
    fn default() -> Self {
        Self {
            connected: false,
            port_name: String::new(),
            baud_rate: 115200,
            status: MachineStatus::Disconnected,
            mpos: [0.0; 3],
            wpos: [0.0; 3],
            cmd_pos: [0.0; 3],
            pen_down: false,
            feed_rate: 0.0,
            limit_pins: String::new(),
            streaming: false,
            paused: false,
            stream_sent: 0,
            stream_total: 0,
            stream_elapsed_sec: 0.0,
            logs: vec![ConsoleEntry {
                direction: LogDirection::Info,
                message: "Ink Code ready. Select COM port & Connect, or open PNG/JPEG/SVG/G-Code.".into(),
            }],
        }
    }
}

impl GrblSharedState {
    fn push_log(&mut self, direction: LogDirection, message: impl Into<String>) {
        self.logs.push(ConsoleEntry {
            direction,
            message: message.into(),
        });
        if self.logs.len() > 600 {
            let overflow = self.logs.len() - 500;
            self.logs.drain(0..overflow);
        }
    }
}

enum WorkerCommand {
    Connect { port: String, baud: u32 },
    Disconnect,
    SendLine(String),
    SendBatch(Vec<String>),
    RealtimeByte(u8),
    StartStream(Vec<String>),
    PauseStream,
    ResumeStream,
    AbortStream,
}

pub struct GrblController {
    tx: Sender<WorkerCommand>,
    state: Arc<Mutex<GrblSharedState>>,
}

impl GrblController {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(GrblSharedState::default()));
        let worker_state = Arc::clone(&state);

        thread::spawn(move || {
            grbl_worker_loop(rx, worker_state);
        });

        Self { tx, state }
    }

    pub fn snapshot(&self) -> GrblSharedState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn list_ports() -> Vec<String> {
        match serialport::available_ports() {
            Ok(ports) => ports.into_iter().map(|p| p.port_name).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn connect(&self, port: String, baud: u32) {
        let _ = self.tx.send(WorkerCommand::Connect { port, baud });
    }

    pub fn disconnect(&self) {
        let _ = self.tx.send(WorkerCommand::Disconnect);
    }

    pub fn send_line(&self, line: impl Into<String>) {
        let _ = self.tx.send(WorkerCommand::SendLine(line.into()));
    }

    pub fn send_batch(&self, lines: Vec<String>) {
        let _ = self.tx.send(WorkerCommand::SendBatch(lines));
    }

    pub fn feed_hold(&self) {
        let _ = self.tx.send(WorkerCommand::RealtimeByte(b'!'));
        let _ = self.tx.send(WorkerCommand::PauseStream);
    }

    pub fn cycle_resume(&self) {
        let _ = self.tx.send(WorkerCommand::RealtimeByte(b'~'));
        let _ = self.tx.send(WorkerCommand::ResumeStream);
    }

    pub fn soft_reset(&self) {
        let _ = self.tx.send(WorkerCommand::AbortStream);
        let _ = self.tx.send(WorkerCommand::RealtimeByte(0x18));
    }

    pub fn start_stream(&self, gcode: &str) {
        let clean_lines: Vec<String> = gcode
            .lines()
            .map(|l| strip_gcode_comments(l).trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let _ = self.tx.send(WorkerCommand::StartStream(clean_lines));
    }

    #[allow(dead_code)]
    pub fn abort_stream(&self) {
        let _ = self.tx.send(WorkerCommand::AbortStream);
    }

    pub fn clear_logs(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.logs.clear();
        }
    }

    pub fn log_info(&self, msg: impl Into<String>) {
        if let Ok(mut s) = self.state.lock() {
            s.push_log(LogDirection::Info, msg);
        }
    }
}

fn grbl_worker_loop(rx: Receiver<WorkerCommand>, state: Arc<Mutex<GrblSharedState>>) {
    let mut port: Option<Box<dyn SerialPort>> = None;
    let mut reader: Option<BufReader<Box<dyn SerialPort>>> = None;

    let mut stream_queue: Vec<String> = Vec::new();
    let mut stream_idx: usize = 0;
    let mut streaming = false;
    let mut paused = false;
    let mut awaiting_ok = false;
    let mut last_poll = Instant::now();
    let mut stream_start: Option<Instant> = None;
    let mut consecutive_eof: u8 = 0;

    let drop_connection = |port: &mut Option<Box<dyn serialport::SerialPort>>,
                           reader: &mut Option<BufReader<Box<dyn serialport::SerialPort>>>,
                           streaming: &mut bool,
                           paused: &mut bool,
                           awaiting_ok: &mut bool,
                           stream_queue: &mut Vec<String>,
                           stream_idx: &mut usize,
                           reason: String| {
        *port = None;
        *reader = None;
        *streaming = false;
        *paused = false;
        *awaiting_ok = false;
        stream_queue.clear();
        *stream_idx = 0;
        if let Ok(mut s) = state.lock() {
            s.connected = false;
            s.streaming = false;
            s.paused = false;
            s.status = MachineStatus::Disconnected;
            s.limit_pins.clear();
            s.push_log(LogDirection::Error, reason);
        }
    };

    loop {
        // 1. Drain any incoming UI commands
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                WorkerCommand::Connect {
                    port: port_name,
                    baud,
                } => {
                    port = None;
                    reader = None;
                    streaming = false;
                    paused = false;
                    awaiting_ok = false;

                    match serialport::new(&port_name, baud)
                        .timeout(Duration::from_millis(60))
                        .open()
                    {
                        Ok(mut p) => {
                            let cloned = p.try_clone().ok();
                            // Wake GRBL
                            let _ = p.write_all(b"\r\n\r\n");
                            let _ = p.flush();
                            port = Some(p);
                            reader = cloned.map(BufReader::new);
                            if let Ok(mut s) = state.lock() {
                                s.connected = true;
                                s.port_name = port_name.clone();
                                s.baud_rate = baud;
                                s.status = MachineStatus::Idle;
                                s.push_log(
                                    LogDirection::Info,
                                    format!("Connected to {port_name} @ {baud} baud"),
                                );
                            }
                        }
                        Err(e) => {
                            if let Ok(mut s) = state.lock() {
                                s.connected = false;
                                s.status = MachineStatus::Disconnected;
                                s.push_log(
                                    LogDirection::Error,
                                    format!("Failed to open {port_name}: {e}"),
                                );
                            }
                        }
                    }
                }
                WorkerCommand::Disconnect => {
                    port = None;
                    reader = None;
                    streaming = false;
                    paused = false;
                    awaiting_ok = false;
                    if let Ok(mut s) = state.lock() {
                        s.connected = false;
                        s.streaming = false;
                        s.paused = false;
                        s.status = MachineStatus::Disconnected;
                        s.push_log(LogDirection::Info, "Serial disconnected.");
                    }
                }
                WorkerCommand::SendLine(line) => {
                    let clean = strip_gcode_comments(&line).trim().to_string();
                    if clean.is_empty() {
                        continue;
                    }
                    if let Some(p) = port.as_mut() {
                        if let Err(e) = writeln!(p, "{clean}") {
                            if e.kind() != std::io::ErrorKind::TimedOut {
                                drop_connection(
                                    &mut port,
                                    &mut reader,
                                    &mut streaming,
                                    &mut paused,
                                    &mut awaiting_ok,
                                    &mut stream_queue,
                                    &mut stream_idx,
                                    format!("Connection lost (write failed): {e}"),
                                );
                            } else if let Ok(mut s) = state.lock() {
                                s.push_log(LogDirection::Error, format!("Write timeout: {e}"));
                            }
                        } else {
                            let _ = p.flush();
                            if let Ok(mut s) = state.lock() {
                                update_commanded_state(&mut s, &clean);
                                s.push_log(LogDirection::Tx, clean);
                            }
                        }
                    } else if let Ok(mut s) = state.lock() {
                        s.push_log(
                            LogDirection::Error,
                            format!("Not connected (cannot send '{clean}')"),
                        );
                    }
                }
                WorkerCommand::SendBatch(lines) => {
                    if port.is_none() {
                        if let Ok(mut s) = state.lock() {
                            s.push_log(LogDirection::Error, "Not connected to GRBL controller.");
                        }
                        continue;
                    }
                    if !streaming {
                        stream_queue = lines;
                        stream_idx = 0;
                        streaming = !stream_queue.is_empty();
                        paused = false;
                        awaiting_ok = false;
                        if let Ok(mut s) = state.lock() {
                            s.streaming = streaming;
                            s.paused = false;
                            s.stream_sent = 0;
                            s.stream_total = stream_queue.len();
                        }
                    }
                }
                WorkerCommand::RealtimeByte(b) => {
                    if let Some(p) = port.as_mut() {
                        let _ = p.write_all(&[b]);
                        let _ = p.flush();
                        let label = match b {
                            b'!' => "Feed Hold (!)",
                            b'~' => "Cycle Resume (~)",
                            0x18 => "Soft Reset (Ctrl-X)",
                            _ => "Realtime cmd",
                        };
                        if let Ok(mut s) = state.lock() {
                            s.push_log(LogDirection::Tx, label);
                        }
                    }
                }
                WorkerCommand::StartStream(lines) => {
                    if port.is_none() {
                        if let Ok(mut s) = state.lock() {
                            s.push_log(LogDirection::Error, "Connect to a GRBL serial port before streaming.");
                        }
                        continue;
                    }
                    stream_queue = lines;
                    stream_idx = 0;
                    streaming = !stream_queue.is_empty();
                    paused = false;
                    awaiting_ok = false;
                    stream_start = if streaming { Some(Instant::now()) } else { None };
                    if let Ok(mut s) = state.lock() {
                        s.streaming = streaming;
                        s.paused = false;
                        s.stream_sent = 0;
                        s.stream_total = stream_queue.len();
                        s.stream_elapsed_sec = 0.0;
                        s.push_log(
                            LogDirection::Info,
                            format!("Started streaming {} G-code lines...", stream_queue.len()),
                        );
                    }
                }
                WorkerCommand::PauseStream => {
                    paused = true;
                    if let Ok(mut s) = state.lock() {
                        s.paused = true;
                    }
                }
                WorkerCommand::ResumeStream => {
                    paused = false;
                    if let Ok(mut s) = state.lock() {
                        s.paused = false;
                    }
                }
                WorkerCommand::AbortStream => {
                    streaming = false;
                    paused = false;
                    awaiting_ok = false;
                    stream_queue.clear();
                    stream_idx = 0;
                    if let Ok(mut s) = state.lock() {
                        s.streaming = false;
                        s.paused = false;
                        s.push_log(LogDirection::Info, "Job aborted.");
                    }
                }
            }
        }

        // 2. If connected, send next queued G-code line if ready
        if streaming && !paused && !awaiting_ok {
            if stream_idx < stream_queue.len() {
                let line = &stream_queue[stream_idx];
                if let Some(p) = port.as_mut() {
                    if let Err(e) = writeln!(p, "{line}") {
                        streaming = false;
                        if let Ok(mut s) = state.lock() {
                            s.streaming = false;
                            s.push_log(LogDirection::Error, format!("Stream write error: {e}"));
                        }
                    } else {
                        let _ = p.flush();
                        awaiting_ok = true;
                        stream_idx += 1;
                        if let Ok(mut s) = state.lock() {
                            update_commanded_state(&mut s, line);
                            s.stream_sent = stream_idx;
                            if let Some(t0) = stream_start {
                                s.stream_elapsed_sec = t0.elapsed().as_secs_f64();
                            }
                            if stream_idx <= 40 || stream_idx % 25 == 0 || stream_idx == stream_queue.len() {
                                s.push_log(LogDirection::Tx, line.clone());
                            }
                        }
                    }
                }
            } else {
                streaming = false;
                if let Ok(mut s) = state.lock() {
                    s.streaming = false;
                    s.push_log(LogDirection::Info, "G-code job finished!");
                }
            }
        }

        // 3. Poll real-time GRBL status (`?`) every 250ms
        if let Some(p) = port.as_mut() {
            if last_poll.elapsed() >= Duration::from_millis(250) {
                if let Err(e) = p.write_all(b"?").and_then(|_| p.flush()) {
                    if e.kind() != std::io::ErrorKind::TimedOut {
                        drop_connection(
                            &mut port,
                            &mut reader,
                            &mut streaming,
                            &mut paused,
                            &mut awaiting_ok,
                            &mut stream_queue,
                            &mut stream_idx,
                            format!("Connection lost: {e}"),
                        );
                    }
                }
                last_poll = Instant::now();
            }
        }

        // 4. Read serial responses
        if let Some(r) = reader.as_mut() {
            let mut line = String::new();
            match r.read_line(&mut line) {
                Ok(0) => {
                    consecutive_eof = consecutive_eof.saturating_add(1);
                    if consecutive_eof >= 6 {
                        consecutive_eof = 0;
                        drop_connection(
                            &mut port,
                            &mut reader,
                            &mut streaming,
                            &mut paused,
                            &mut awaiting_ok,
                            &mut stream_queue,
                            &mut stream_idx,
                            "Connection lost: serial port closed.".to_string(),
                        );
                    }
                }
                Ok(_) => {
                    consecutive_eof = 0;
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if trimmed.starts_with('<') && trimmed.ends_with('>') {
                        parse_grbl_status(trimmed, &state);
                    } else if trimmed.eq_ignore_ascii_case("ok") {
                        awaiting_ok = false;
                        if !streaming {
                            if let Ok(mut s) = state.lock() {
                                s.push_log(LogDirection::Rx, "ok");
                            }
                        }
                    } else if trimmed.to_lowercase().starts_with("error")
                        || trimmed.to_lowercase().starts_with("alarm")
                    {
                        awaiting_ok = false;
                        if trimmed.to_lowercase().starts_with("alarm") && streaming {
                            streaming = false;
                            paused = false;
                            stream_queue.clear();
                            stream_idx = 0;
                        }
                        if let Ok(mut s) = state.lock() {
                            if trimmed.to_lowercase().starts_with("alarm") {
                                s.streaming = false;
                                s.paused = false;
                                s.status = MachineStatus::Alarm;
                            }
                            s.push_log(LogDirection::Error, trimmed.to_string());
                        }
                    } else if let Ok(mut s) = state.lock() {
                        s.push_log(LogDirection::Rx, trimmed.to_string());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                    consecutive_eof = 0;
                }
                Err(e) => {
                    consecutive_eof = 0;
                    drop_connection(
                        &mut port,
                        &mut reader,
                        &mut streaming,
                        &mut paused,
                        &mut awaiting_ok,
                        &mut stream_queue,
                        &mut stream_idx,
                        format!("Connection lost: {e}"),
                    );
                }
            }
        } else {
            thread::sleep(Duration::from_millis(30));
        }
    }
}

fn parse_grbl_status(raw: &str, state: &Arc<Mutex<GrblSharedState>>) {
    let inner = raw.trim_start_matches('<').trim_end_matches('>');
    let mut parts = inner.split('|');
    let status_str = parts.next().unwrap_or("");
    let status = if status_str.starts_with("Idle") {
        MachineStatus::Idle
    } else if status_str.starts_with("Run") {
        MachineStatus::Run
    } else if status_str.starts_with("Hold") {
        MachineStatus::Hold
    } else if status_str.starts_with("Jog") {
        MachineStatus::Jog
    } else if status_str.starts_with("Alarm") {
        MachineStatus::Alarm
    } else if status_str.starts_with("Home") {
        MachineStatus::Home
    } else {
        MachineStatus::Unknown
    };

    if let Ok(mut s) = state.lock() {
        s.status = status;
        s.limit_pins.clear();
        for part in parts {
            if let Some(coords) = part.strip_prefix("MPos:") {
                if let Some(xyz) = parse_xyz(coords) {
                    s.mpos = xyz;
                }
            } else if let Some(coords) = part.strip_prefix("WPos:") {
                if let Some(xyz) = parse_xyz(coords) {
                    s.wpos = xyz;
                }
            } else if let Some(fs) = part.strip_prefix("FS:") {
                if let Some(f_str) = fs.split(',').next() {
                    if let Ok(f) = f_str.parse::<f64>() {
                        s.feed_rate = f;
                    }
                }
            } else if let Some(pins) = part.strip_prefix("Pn:") {
                s.limit_pins = pins.to_string();
            }
        }
    }
}

fn parse_xyz(coords: &str) -> Option<[f64; 3]> {
    let mut vals = [0.0f64; 3];
    for (i, part) in coords.split(',').take(3).enumerate() {
        vals[i] = part.parse::<f64>().ok()?;
    }
    Some(vals)
}

/// Track commanded pen position, pen-down state, and feed rate from dispatched G-code lines
/// so the Digital Twin receives exact timing & pen movement synchronization.
fn update_commanded_state(s: &mut GrblSharedState, line: &str) {
    let upper = line.to_ascii_uppercase();
    let mut is_g0 = false;
    let mut is_g1 = false;
    let mut is_m3 = false;
    let mut is_m5 = false;
    let mut s_val: Option<f64> = None;
    let mut z_val: Option<f64> = None;

    for tok in upper.split_whitespace() {
        if tok == "G0" || tok == "G00" {
            is_g0 = true;
        } else if tok == "G1" || tok == "G01" {
            is_g1 = true;
        } else if tok == "M3" || tok == "M03" {
            is_m3 = true;
        } else if tok == "M5" || tok == "M05" {
            is_m5 = true;
        } else if let Some(v) = tok.strip_prefix('X').and_then(|n| n.parse::<f64>().ok()) {
            s.cmd_pos[0] = v;
        } else if let Some(v) = tok.strip_prefix('Y').and_then(|n| n.parse::<f64>().ok()) {
            s.cmd_pos[1] = v;
        } else if let Some(v) = tok.strip_prefix('Z').and_then(|n| n.parse::<f64>().ok()) {
            s.cmd_pos[2] = v;
            z_val = Some(v);
        } else if let Some(v) = tok.strip_prefix('S').and_then(|n| n.parse::<f64>().ok()) {
            s_val = Some(v);
        } else if let Some(v) = tok.strip_prefix('F').and_then(|n| n.parse::<f64>().ok()) {
            s.feed_rate = v;
        }
    }

    if is_m5 {
        s.pen_down = false;
    } else if is_m3 {
        if let Some(sv) = s_val {
            s.pen_down = sv > 1.0;
        }
    } else if let Some(zv) = z_val {
        s.pen_down = zv <= 0.1;
    } else if is_g0 {
        s.pen_down = false;
    } else if is_g1 {
        s.pen_down = true;
    }
}
