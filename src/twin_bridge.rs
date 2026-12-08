use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::types::{BedSettings, PlotStats, ToolpathSegment};

pub const TWIN_BRIDGE_ADDR: &str = "127.0.0.1:47891";

struct BridgeShared {
    clients: Vec<TcpStream>,
    latest_job_payload: String,
    latest_live_line: String,
}

/// Zero-dependency localhost TCP telemetry server (`127.0.0.1:47891`) that streams:
/// 1. The exact planned reference toolpath (`BED`, `JOB_BEGIN`, `SEG`, `JOB_END`)
/// 2. Live 25 Hz commanded pen movement, pen up/down state, and job timing (`LIVE`)
/// directly to the CNC CoreXY A3 Digital Twin Monitor app.
pub struct TwinBridge {
    shared: Arc<Mutex<BridgeShared>>,
}

impl TwinBridge {
    pub fn new() -> Self {
        let shared = Arc::new(Mutex::new(BridgeShared {
            clients: Vec::new(),
            latest_job_payload: String::new(),
            latest_live_line: String::new(),
        }));

        let shared_bg = Arc::clone(&shared);
        thread::spawn(move || {
            let Ok(listener) = TcpListener::bind(TWIN_BRIDGE_ADDR) else {
                return;
            };
            let _ = listener.set_nonblocking(true);
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nodelay(true);
                        let _ = stream.set_write_timeout(Some(Duration::from_millis(80)));
                        if let Ok(mut s) = shared_bg.lock() {
                            // Immediately sync current perfect toolpath & live state to newly connected Digital Twin!
                            if !s.latest_job_payload.is_empty() {
                                let _ = stream.write_all(s.latest_job_payload.as_bytes());
                            }
                            if !s.latest_live_line.is_empty() {
                                let _ = stream.write_all(s.latest_live_line.as_bytes());
                            }
                            let _ = stream.flush();
                            s.clients.push(stream);
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(60));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(120));
                    }
                }
            }
        });

        Self { shared }
    }

    pub fn client_count(&self) -> usize {
        self.shared.lock().map(|s| s.clients.len()).unwrap_or(0)
    }

    /// Broadcast the full ideal reference toolpath whenever a job is built or loaded.
    pub fn update_job(
        &self,
        bed: &BedSettings,
        job_name: &str,
        segments: &[ToolpathSegment],
        stats: &PlotStats,
    ) {
        let safe_name = job_name.replace([',', '\n', '\r'], " ");
        let mut buf = String::with_capacity(segments.len() * 44 + 128);
        buf.push_str(&format!("BED,{:.2},{:.2}\n", bed.width_mm, bed.height_mm));
        buf.push_str(&format!(
            "JOB_BEGIN,{},{:.2},{:.2},{:.2},{}\n",
            safe_name,
            stats.estimated_seconds,
            stats.draw_distance_mm,
            stats.travel_distance_mm,
            segments.len()
        ));
        for seg in segments {
            buf.push_str(&format!(
                "SEG,{:.3},{:.3},{:.3},{:.3},{},{}\n",
                seg.from.x,
                seg.from.y,
                seg.to.x,
                seg.to.y,
                u8::from(seg.is_draw),
                seg.gcode_line
            ));
        }
        buf.push_str("JOB_END\n");

        if let Ok(mut s) = self.shared.lock() {
            s.latest_job_payload = buf;
            let bytes = s.latest_job_payload.as_bytes().to_vec();
            s.clients
                .retain_mut(|c| c.write_all(&bytes).is_ok() && c.flush().is_ok());
        }
    }

    /// Broadcast live pen movement, pen-down state, and timing to all connected Digital Twin monitors.
    #[allow(clippy::too_many_arguments)]
    pub fn publish_live(
        &self,
        pos: [f64; 3],
        pen_down: bool,
        feed_mm_min: f64,
        streaming: bool,
        paused: bool,
        sent_lines: usize,
        total_lines: usize,
        elapsed_sec: f64,
        est_total_sec: f64,
        status: &str,
    ) {
        let ts_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let safe_status = status.replace([',', '\n', '\r'], " ");
        let line = format!(
            "LIVE,{ts_ms},{:.3},{:.3},{:.3},{},{:.1},{},{},{},{},{:.2},{:.2},{}\n",
            pos[0],
            pos[1],
            pos[2],
            u8::from(pen_down),
            feed_mm_min,
            u8::from(streaming),
            u8::from(paused),
            sent_lines,
            total_lines,
            elapsed_sec,
            est_total_sec,
            safe_status
        );

        if let Ok(mut s) = self.shared.lock() {
            s.latest_live_line = line;
            if !s.clients.is_empty() {
                let bytes = s.latest_live_line.as_bytes().to_vec();
                s.clients
                    .retain_mut(|c| c.write_all(&bytes).is_ok() && c.flush().is_ok());
            }
        }
    }
}
