use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::studio::artboard::StudioArtboard;
use crate::types::{Point2, Polyline, VectorDocument};
use crate::vectorizer::{
    vectorize_luma_tile, LoadedRasterImage, PlotColorMode, TileGlobalContext, VectorizeSettings,
};

/// Exact 16×16 = 256 squares grid for progressive bit-by-bit background rendering!
pub const TOTAL_GRID_SQUARES: usize = 256;
const TILE_PAD: u32 = 2;

pub fn grid_dims(_w: u32, _h: u32) -> (u32, u32) {
    (16, 16)
}

pub fn tile_span(i: u32, count: u32, total_px: u32) -> (u32, u32) {
    let a = (i * total_px) / count.max(1);
    let b = ((i + 1) * total_px) / count.max(1);
    (a, b.max(a))
}

struct ChunkJob {
    target_id: u64,
    generation: u64,
    cx: u32,
    cy: u32,
    /// Origin of the *unpadded* square in source coordinates
    origin_x: u32,
    origin_y: u32,
    /// Padding actually present on left/top edges
    pad_l: u32,
    pad_t: u32,
    /// Dimensions of the padded luma slice
    buf_w: usize,
    buf_h: usize,
    /// Full source dimensions (for seamless Spiral alignment across all 64 squares)
    full_w: f64,
    full_h: f64,
    /// Exact unpadded square bounds for clipping
    clip_w: f64,
    clip_h: f64,
    luma: Vec<u8>,
    settings: VectorizeSettings,
}

struct ChunkDone {
    target_id: u64,
    generation: u64,
    cx: u32,
    cy: u32,
    polylines: Vec<Polyline>,
}

#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
pub struct ChunkPollStatus {
    pub updated_any: bool,
    pub finished_all_now: bool,
    pub pending_count: usize,
    pub total_chunks: usize,
}

fn spawn_tile_worker_pool(
    job_rx: Receiver<ChunkJob>,
    done_tx: Sender<ChunkDone>,
    worker_gen: Arc<AtomicU64>,
) {
    let shared_rx = Arc::new(Mutex::new(job_rx));
    let num_threads = thread::available_parallelism()
        .map(|n| n.get().clamp(2, 6))
        .unwrap_or(4);

    for _ in 0..num_threads {
        let rx = Arc::clone(&shared_rx);
        let tx = done_tx.clone();
        let gen_ref = Arc::clone(&worker_gen);

        thread::spawn(move || {
            loop {
                let job = {
                    let Ok(guard) = rx.lock() else {
                        break;
                    };
                    match guard.recv() {
                        Ok(j) => j,
                        Err(_) => break,
                    }
                };

                // Skip stale jobs immediately if a newer edit/slider tick superseded them
                if job.generation < gen_ref.load(Ordering::Relaxed) {
                    continue;
                }
                let tile_ctx = TileGlobalContext {
                    full_w: job.full_w,
                    full_h: job.full_h,
                    buf_origin_x: (job.origin_x.saturating_sub(job.pad_l)) as f64,
                    buf_origin_y: (job.origin_y.saturating_sub(job.pad_t)) as f64,
                };
                let raw = vectorize_luma_tile(
                    &job.luma,
                    job.buf_w,
                    job.buf_h,
                    &job.settings,
                    Some(tile_ctx),
                );

                // Skip sending if superseded while computing
                if job.generation < gen_ref.load(Ordering::Relaxed) {
                    continue;
                }

                // Translate from padded-local coordinates into full coordinates & clip to square rect
                let ox = job.origin_x as f64;
                let oy = job.origin_y as f64;
                let pl = job.pad_l as f64;
                let pt_off = job.pad_t as f64;
                let max_x = ox + job.clip_w;
                let max_y = oy + job.clip_h;

                let mut mapped: Vec<Polyline> = Vec::with_capacity(raw.len());
                for poly in raw {
                    let pts: Polyline = poly
                        .into_iter()
                        .map(|p| {
                            Point2::new(
                                (ox + p.x - pl).clamp(ox, max_x),
                                (oy + p.y - pt_off).clamp(oy, max_y),
                            )
                        })
                        .collect();
                    if pts.len() >= 2 {
                        mapped.push(pts);
                    }
                }

                if tx
                    .send(ChunkDone {
                        target_id: job.target_id,
                        generation: job.generation,
                        cx: job.cx,
                        cy: job.cy,
                        polylines: mapped,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
    }
}

/// Progressive 64-square (`8×8`) background chunk renderer for the Studio Paint artboard.
/// Only re-vectorizes dirty squares (or all 64 squares bit-by-bit when a global setting changes),
/// radiating outward from cursor/center so the UI never freezes.
pub struct ChunkRenderer {
    tx: Sender<ChunkJob>,
    rx: Receiver<ChunkDone>,
    generation: Arc<AtomicU64>,
    cur_gen: u64,
    art_w: u32,
    art_h: u32,
    chunk_hashes: HashMap<(u32, u32), u64>,
    chunk_polylines: HashMap<(u32, u32), Vec<Polyline>>,
    pending_chunks: HashSet<(u32, u32)>,
    fast_path_dirty: bool,
    last_settings_hash: u64,
    last_artboard_rev: u64,
}

impl ChunkRenderer {
    pub fn new() -> Self {
        let (tx, job_rx) = mpsc::channel::<ChunkJob>();
        let (done_tx, rx) = mpsc::channel::<ChunkDone>();
        let generation = Arc::new(AtomicU64::new(0));
        spawn_tile_worker_pool(job_rx, done_tx, Arc::clone(&generation));

        Self {
            tx,
            rx,
            generation,
            cur_gen: 0,
            art_w: 0,
            art_h: 0,
            chunk_hashes: HashMap::new(),
            chunk_polylines: HashMap::new(),
            pending_chunks: HashSet::new(),
            fast_path_dirty: false,
            last_settings_hash: 0,
            last_artboard_rev: 0,
        }
    }

    pub fn is_busy(&self) -> bool {
        !self.pending_chunks.is_empty()
    }

    #[allow(dead_code)]
    pub fn pending_count(&self) -> usize {
        self.pending_chunks.len()
    }

    #[allow(dead_code)]
    pub fn total_chunks(&self) -> usize {
        TOTAL_GRID_SQUARES
    }

    /// Returns `(x, y, w, h)` in artboard pixels for every square out of 128 still rendering.
    pub fn pending_chunk_rects(&self) -> Vec<(f32, f32, f32, f32)> {
        if self.art_w == 0 || self.art_h == 0 {
            return Vec::new();
        }
        let (cols, rows) = grid_dims(self.art_w, self.art_h);
        self.pending_chunks
            .iter()
            .map(|&(cx, cy)| {
                let (x0, x1) = tile_span(cx, cols, self.art_w);
                let (y0, y1) = tile_span(cy, rows, self.art_h);
                (x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32)
            })
            .collect()
    }

    /// Force full 128-square re-render.
    pub fn invalidate_all(&mut self) {
        self.chunk_hashes.clear();
        self.last_artboard_rev = 0;
    }

    /// Diff the Studio artboard against cached 128-square hashes and enqueue ONLY dirty squares
    /// (or all 128 squares progressively when a whole-drawing setting changes).
    pub fn sync_artboard(
        &mut self,
        ab: &StudioArtboard,
        settings: &VectorizeSettings,
        focus_px: Option<(i32, i32)>,
    ) {
        let s_hash = hash_settings(settings);
        let dims_changed = ab.width_px != self.art_w || ab.height_px != self.art_h;
        let settings_changed = s_hash != self.last_settings_hash;

        if !dims_changed && !settings_changed && ab.revision == self.last_artboard_rev {
            return;
        }

        self.art_w = ab.width_px;
        self.art_h = ab.height_px;
        self.last_settings_hash = s_hash;
        self.last_artboard_rev = ab.revision;

        if dims_changed || settings_changed {
            self.chunk_hashes.clear();
            self.chunk_polylines.clear();
        }

        let (cols, rows) = grid_dims(ab.width_px, ab.height_px);
        let focus = focus_px.unwrap_or(((ab.width_px / 2) as i32, (ab.height_px / 2) as i32));
        let mut dirty_coords: Vec<(u32, u32, i64, u64)> = Vec::with_capacity(TOTAL_GRID_SQUARES);

        for cy in 0..rows {
            for cx in 0..cols {
                let (x0, x1) = tile_span(cx, cols, ab.width_px);
                let (y0, y1) = tile_span(cy, rows, ab.height_px);
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                let h = compute_chunk_hash(ab, x0, y0, x1, y1, s_hash);
                if self.chunk_hashes.get(&(cx, cy)).copied() != Some(h) {
                    let mid_x = ((x0 + x1) / 2) as i64;
                    let mid_y = ((y0 + y1) / 2) as i64;
                    let d2 = (mid_x - focus.0 as i64).pow(2) + (mid_y - focus.1 as i64).pow(2);
                    dirty_coords.push((cx, cy, d2, h));
                }
            }
        }

        if dirty_coords.is_empty() {
            return;
        }

        // Bump generation so any superseded older pending jobs are skipped immediately
        self.cur_gen += 1;
        self.generation.store(self.cur_gen, Ordering::Relaxed);
        self.pending_chunks.clear();

        // Sort nearest-to-focus first (radiates outward square-by-square!)
        dirty_coords.sort_by_key(|c| c.2);

        let cur_gen = self.cur_gen;
        for (cx, cy, _, h) in dirty_coords {
            self.chunk_hashes.insert((cx, cy), h);

            let (origin_x, x_end) = tile_span(cx, cols, ab.width_px);
            let (origin_y, y_end) = tile_span(cy, rows, ab.height_px);
            let clip_w = x_end - origin_x;
            let clip_h = y_end - origin_y;

            // Fast-path: completely white/blank squares produce zero strokes instantly!
            if !settings.spiral_continuous
                && chunk_is_all_white(ab, origin_x, origin_y, clip_w, clip_h, settings.invert)
            {
                self.chunk_polylines.insert((cx, cy), Vec::new());
                self.fast_path_dirty = true;
                continue;
            }

            let pad_l = origin_x.min(TILE_PAD);
            let pad_t = origin_y.min(TILE_PAD);
            let x0 = origin_x - pad_l;
            let y0 = origin_y - pad_t;
            let x1 = (x_end + TILE_PAD).min(ab.width_px);
            let y1 = (y_end + TILE_PAD).min(ab.height_px);
            let buf_w = (x1 - x0) as usize;
            let buf_h = (y1 - y0) as usize;

            let mut luma = Vec::with_capacity(buf_w * buf_h);
            let stride = ab.width_px as usize;
            let is_pure_bw = settings.color_mode == PlotColorMode::PureBW;
            for py in y0..y1 {
                let row = (py as usize) * stride;
                for px in x0..x1 {
                    let i = (row + px as usize) * 4;
                    let a = ab.pixels[i + 3] as f32 / 255.0;
                    let r = ab.pixels[i] as f32 * a + 255.0 * (1.0 - a);
                    let g = ab.pixels[i + 1] as f32 * a + 255.0 * (1.0 - a);
                    let b = ab.pixels[i + 2] as f32 * a + 255.0 * (1.0 - a);
                    let y = if is_pure_bw {
                        // Pure B&W: convert every color to black first via min(R, G, B)
                        r.min(g).min(b).clamp(0.0, 255.0) as u8
                    } else {
                        (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 255.0) as u8
                    };
                    luma.push(y);
                }
            }

            self.pending_chunks.insert((cx, cy));
            let _ = self.tx.send(ChunkJob {
                target_id: 0,
                generation: cur_gen,
                cx,
                cy,
                origin_x,
                origin_y,
                pad_l,
                pad_t,
                buf_w,
                buf_h,
                full_w: ab.width_px as f64,
                full_h: ab.height_px as f64,
                clip_w: clip_w as f64,
                clip_h: clip_h as f64,
                luma,
                settings: settings.clone(),
            });
        }
    }

    /// Poll up to 10 finished squares per UI frame so 256 squares stream smoothly bit-by-bit at 60 FPS!
    pub fn poll_results(&mut self) -> ChunkPollStatus {
        let was_busy = !self.pending_chunks.is_empty();
        let mut updated_any = false;
        for _ in 0..10 {
            match self.rx.try_recv() {
                Ok(done) => {
                    if done.generation != self.cur_gen {
                        continue;
                    }
                    self.chunk_polylines
                        .insert((done.cx, done.cy), done.polylines);
                    self.pending_chunks.remove(&(done.cx, done.cy));
                    updated_any = true;
                }
                Err(_) => break,
            }
        }

        let now_busy = !self.pending_chunks.is_empty();
        let fast = self.fast_path_dirty;
        if !now_busy {
            self.fast_path_dirty = false;
        }
        ChunkPollStatus {
            updated_any: updated_any || fast,
            finished_all_now: (was_busy && !now_busy) || (fast && !now_busy),
            pending_count: self.pending_chunks.len(),
            total_chunks: TOTAL_GRID_SQUARES,
        }
    }

    /// Zero-allocation iterator over all rendered square polylines (for fast GPU texture rasterization!).
    pub fn for_each_polyline(&self, mut f: impl FnMut(&Polyline)) {
        for polys in self.chunk_polylines.values() {
            for poly in polys {
                f(poly);
            }
        }
    }

    /// Assemble all currently rendered square polylines into a single `VectorDocument`.
    pub fn assemble_vector_doc(&self, name: &str) -> VectorDocument {
        let mut polylines = Vec::new();
        let (cols, rows) = grid_dims(self.art_w.max(1), self.art_h.max(1));
        for cy in 0..rows {
            for cx in 0..cols {
                if let Some(polys) = self.chunk_polylines.get(&(cx, cy)) {
                    polylines.extend(polys.iter().cloned());
                }
            }
        }
        VectorDocument {
            polylines,
            source_width: self.art_w as f64,
            source_height: self.art_h as f64,
            source_name: name.to_string(),
            y_down: true,
        }
    }
}

/// Progressive 128-square (`16×8` / `8×16`) background streamer for imported Raster Images (`StudioObject::RasterImage`).
/// Changing ANY whole-image setting immediately streams all 128 squares progressively in the background!
pub struct RasterTileStreamer64 {
    tx: Sender<ChunkJob>,
    rx: Receiver<ChunkDone>,
    generation: Arc<AtomicU64>,
    active_gen: HashMap<u64, u64>,
    dims: HashMap<u64, (u32, u32)>,
    tiles: HashMap<u64, HashMap<(u32, u32), Vec<Polyline>>>,
    pending: HashMap<u64, HashSet<(u32, u32)>>,
}

impl RasterTileStreamer64 {
    pub fn new() -> Self {
        let (tx, job_rx) = mpsc::channel::<ChunkJob>();
        let (done_tx, rx) = mpsc::channel::<ChunkDone>();
        let generation = Arc::new(AtomicU64::new(0));
        spawn_tile_worker_pool(job_rx, done_tx, Arc::clone(&generation));

        Self {
            tx,
            rx,
            generation,
            active_gen: HashMap::new(),
            dims: HashMap::new(),
            tiles: HashMap::new(),
            pending: HashMap::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.pending.values().any(|s| !s.is_empty())
    }

    pub fn remove_object(&mut self, obj_id: u64) {
        self.active_gen.remove(&obj_id);
        self.dims.remove(&obj_id);
        self.tiles.remove(&obj_id);
        self.pending.remove(&obj_id);
    }

    /// Queue all 128 squares (`16×8` or `8×16`) of `loaded` for bit-by-bit background vectorization,
    /// radiating outward from the image center.
    pub fn enqueue_object(
        &mut self,
        obj_id: u64,
        loaded: &LoadedRasterImage,
        settings: &VectorizeSettings,
    ) {
        let w = loaded.work_width;
        let h = loaded.work_height;
        if w < 2 || h < 2 {
            return;
        }

        let (cols, rows) = grid_dims(w, h);
        let new_gen = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.active_gen.insert(obj_id, new_gen);
        self.dims.insert(obj_id, (cols, rows));
        self.tiles.insert(obj_id, HashMap::with_capacity(TOTAL_GRID_SQUARES));
        let pend_set = self.pending.entry(obj_id).or_default();
        pend_set.clear();

        let center_x = (w / 2) as i64;
        let center_y = (h / 2) as i64;
        let mut order: Vec<(u32, u32, i64)> = Vec::with_capacity(TOTAL_GRID_SQUARES);
        for cy in 0..rows {
            for cx in 0..cols {
                let (x0, x1) = tile_span(cx, cols, w);
                let (y0, y1) = tile_span(cy, rows, h);
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                let mx = ((x0 + x1) / 2) as i64;
                let my = ((y0 + y1) / 2) as i64;
                let d2 = (mx - center_x).pow(2) + (my - center_y).pow(2);
                order.push((cx, cy, d2));
            }
        }
        order.sort_by_key(|t| t.2);

        let stride = w as usize;
        let src_luma = if settings.color_mode == PlotColorMode::PureBW {
            &loaded.bw_luma
        } else {
            &loaded.base_luma
        };
        let check_white = !settings.spiral_continuous && !settings.invert;

        for (cx, cy, _) in order {
            let (origin_x, x_end) = tile_span(cx, cols, w);
            let (origin_y, y_end) = tile_span(cy, rows, h);
            let clip_w = x_end - origin_x;
            let clip_h = y_end - origin_y;

            if check_white {
                let mut all_white = true;
                for py in origin_y..y_end {
                    let row = (py as usize) * stride;
                    if src_luma[row + origin_x as usize..row + x_end as usize]
                        .iter()
                        .any(|&v| v < 250)
                    {
                        all_white = false;
                        break;
                    }
                }
                if all_white {
                    if let Some(map) = self.tiles.get_mut(&obj_id) {
                        map.insert((cx, cy), Vec::new());
                    }
                    continue;
                }
            }

            let pad_l = origin_x.min(TILE_PAD);
            let pad_t = origin_y.min(TILE_PAD);
            let x0 = origin_x - pad_l;
            let y0 = origin_y - pad_t;
            let x1 = (x_end + TILE_PAD).min(w);
            let y1 = (y_end + TILE_PAD).min(h);
            let buf_w = (x1 - x0) as usize;
            let buf_h = (y1 - y0) as usize;

            let mut luma = Vec::with_capacity(buf_w * buf_h);
            for py in y0..y1 {
                let row = (py as usize) * stride;
                luma.extend_from_slice(&src_luma[row + x0 as usize..row + x1 as usize]);
            }

            pend_set.insert((cx, cy));
            let _ = self.tx.send(ChunkJob {
                target_id: obj_id,
                generation: new_gen,
                cx,
                cy,
                origin_x,
                origin_y,
                pad_l,
                pad_t,
                buf_w,
                buf_h,
                full_w: w as f64,
                full_h: h as f64,
                clip_w: clip_w as f64,
                clip_h: clip_h as f64,
                luma,
                settings: settings.clone(),
            });
        }
    }

    /// Poll up to 10 completed squares per UI frame for smooth 60 FPS bit-by-bit 256-square updates.
    /// Returns `(updated_object_ids, finished_object_ids)`.
    pub fn poll_results(&mut self) -> (HashSet<u64>, Vec<u64>) {
        let mut touched = HashSet::new();

        for _ in 0..10 {
            match self.rx.try_recv() {
                Ok(done) => {
                    if self.active_gen.get(&done.target_id).copied() != Some(done.generation) {
                        continue;
                    }
                    self.tiles
                        .entry(done.target_id)
                        .or_default()
                        .insert((done.cx, done.cy), done.polylines);
                    if let Some(pset) = self.pending.get_mut(&done.target_id) {
                        pset.remove(&(done.cx, done.cy));
                    }
                    touched.insert(done.target_id);
                }
                Err(_) => break,
            }
        }

        let finished_ids: Vec<u64> = touched
            .iter()
            .copied()
            .filter(|id| self.pending.get(id).map_or(true, |s| s.is_empty()))
            .collect();
        (touched, finished_ids)
    }

    /// Assemble currently finished squares for `obj_id` into a live `VectorDocument`.
    pub fn assemble_doc(&self, obj_id: u64, name: &str, w: u32, h: u32) -> VectorDocument {
        let mut polylines = Vec::new();
        let (cols, rows) = self.dims.get(&obj_id).copied().unwrap_or_else(|| grid_dims(w, h));
        if let Some(map) = self.tiles.get(&obj_id) {
            for cy in 0..rows {
                for cx in 0..cols {
                    if let Some(polys) = map.get(&(cx, cy)) {
                        polylines.extend(polys.iter().cloned());
                    }
                }
            }
        }
        VectorDocument {
            polylines,
            source_width: w as f64,
            source_height: h as f64,
            source_name: name.to_string(),
            y_down: true,
        }
    }

    /// Returns normalized `(u0, v0, u_w, v_h)` in `[0..1]` for every pending square of `obj_id`.
    pub fn pending_normalized_rects(&self, obj_id: u64) -> Vec<(f32, f32, f32, f32)> {
        let Some(pset) = self.pending.get(&obj_id) else {
            return Vec::new();
        };
        let (cols, rows) = self.dims.get(&obj_id).copied().unwrap_or((16, 16));
        let sw = 1.0_f32 / cols as f32;
        let sh = 1.0_f32 / rows as f32;
        pset.iter()
            .map(|&(cx, cy)| (cx as f32 * sw, cy as f32 * sh, sw, sh))
            .collect()
    }
}

fn chunk_is_all_white(
    ab: &StudioArtboard,
    ox: u32,
    oy: u32,
    cw: u32,
    ch: u32,
    invert: bool,
) -> bool {
    if invert {
        return false;
    }
    let stride = ab.width_px as usize;
    for y in oy..(oy + ch) {
        let row = (y as usize) * stride;
        for x in ox..(ox + cw) {
            let i = (row + x as usize) * 4;
            if ab.pixels[i] < 248 || ab.pixels[i + 1] < 248 || ab.pixels[i + 2] < 248 {
                return false;
            }
        }
    }
    true
}

fn compute_chunk_hash(
    ab: &StudioArtboard,
    ox: u32,
    oy: u32,
    x_end: u32,
    y_end: u32,
    settings_hash: u64,
) -> u64 {
    let x0 = ox.saturating_sub(TILE_PAD);
    let y0 = oy.saturating_sub(TILE_PAD);
    let x1 = (x_end + TILE_PAD).min(ab.width_px);
    let y1 = (y_end + TILE_PAD).min(ab.height_px);

    let mut hash: u64 = 0xcbf2_9ce4_8422_2325 ^ settings_hash;
    let stride = ab.width_px as usize;
    for y in y0..y1 {
        let row = (y as usize) * stride;
        for x in x0..x1 {
            let i = (row + x as usize) * 4;
            let packed = (ab.pixels[i] as u64)
                | ((ab.pixels[i + 1] as u64) << 8)
                | ((ab.pixels[i + 2] as u64) << 16);
            hash ^= packed;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

fn hash_settings(s: &VectorizeSettings) -> u64 {
    let mut h: u64 = 0x8422_2325_cbf2_9ce4;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(&mut h, s.color_mode as u64);
    mix(&mut h, s.quality as u64);
    mix(&mut h, s.mode as u64);
    mix(&mut h, s.shade_style as u64);
    mix(&mut h, s.shade_levels as u64);
    mix(&mut h, s.threshold as u64);
    mix(&mut h, (s.brightness + 200) as u64);
    mix(&mut h, (s.contrast * 100.0) as u64);
    mix(&mut h, (s.gamma * 100.0) as u64);
    mix(&mut h, s.invert as u64);
    mix(&mut h, s.blur_radius as u64);
    mix(&mut h, (s.simplify_epsilon * 100.0) as u64);
    mix(&mut h, s.smooth_passes as u64);
    mix(&mut h, (s.min_path_length_px * 10.0) as u64);
    mix(&mut h, (s.hatch_spacing_px * 10.0) as u64);
    mix(&mut h, ((s.hatch_angle_deg + 180.0) * 10.0) as u64);
    mix(&mut h, (s.spiral_spacing_px * 10.0) as u64);
    mix(&mut h, (s.spiral_amplitude * 100.0) as u64);
    mix(&mut h, (s.spiral_frequency * 100.0) as u64);
    mix(&mut h, s.spiral_continuous as u64);
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vectorizer::PlotColorMode;
    use egui::Color32;

    #[test]
    fn chunk_renderer_streams_256_squares_progressively() {
        let mut ab = StudioArtboard::new(256, 256);
        ab.paint_stroke(20.0, 20.0, 220.0, 220.0, 8, Color32::BLACK, false);
        let settings = VectorizeSettings {
            color_mode: PlotColorMode::Spiral,
            ..Default::default()
        };
        let mut renderer = ChunkRenderer::new();
        renderer.sync_artboard(&ab, &settings, Some((128, 128)));
        assert_eq!(renderer.total_chunks(), 256);

        for _ in 0..260 {
            let st = renderer.poll_results();
            if !renderer.is_busy() && (st.finished_all_now || st.pending_count == 0) {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(8));
        }
        assert!(!renderer.is_busy());
        let doc = renderer.assemble_vector_doc("test");
        assert!(!doc.is_empty(), "Expected seamless 256-square spiral strokes");
    }
}
