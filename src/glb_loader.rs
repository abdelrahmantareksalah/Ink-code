use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartGroup {
    StaticFrame = 0,
    Gantry = 1,
    Carriage = 2,
    Pen = 3,
}

#[derive(Debug, Clone, Default)]
pub struct GroupMesh {
    /// Interleaved vertices: [px, py, pz, nx, ny, nz, r, g, b] (9 floats per vertex)
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct GlbScene {
    pub groups: [GroupMesh; 4],
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    pub pen_home: [f32; 3],
    #[allow(dead_code)]
    pub total_triangles: usize,
}

// ---------------------------------------------------------------------------
// Minimal zero-dependency JSON parser
// ---------------------------------------------------------------------------

#[allow(dead_code)]
#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(HashMap<String, JsonVal>),
}

impl JsonVal {
    fn as_obj(&self) -> Option<&HashMap<String, JsonVal>> {
        match self {
            JsonVal::Obj(m) => Some(m),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(v) => Some(v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn as_usize(&self) -> Option<usize> {
        self.as_f64().map(|n| n as usize)
    }
    fn get(&self, key: &str) -> Option<&JsonVal> {
        self.as_obj()?.get(key)
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self) -> Result<JsonVal, String> {
        match self.peek() {
            Some(b'{') => self.parse_obj(),
            Some(b'[') => self.parse_arr(),
            Some(b'"') => self.parse_str().map(JsonVal::Str),
            Some(b't') => {
                if self.bytes[self.pos..].starts_with(b"true") {
                    self.pos += 4;
                    Ok(JsonVal::Bool(true))
                } else {
                    Err("Invalid literal near 't'".into())
                }
            }
            Some(b'f') => {
                if self.bytes[self.pos..].starts_with(b"false") {
                    self.pos += 5;
                    Ok(JsonVal::Bool(false))
                } else {
                    Err("Invalid literal near 'f'".into())
                }
            }
            Some(b'n') => {
                if self.bytes[self.pos..].starts_with(b"null") {
                    self.pos += 4;
                    Ok(JsonVal::Null)
                } else {
                    Err("Invalid literal near 'n'".into())
                }
            }
            Some(b'-' | b'0'..=b'9') => self.parse_num(),
            other => Err(format!("Unexpected byte {:?} at {}", other, self.pos)),
        }
    }

    fn parse_obj(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut map = HashMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_val()?;
            map.insert(key, val);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("Expected ',' or '}}' at {}", self.pos)),
            }
        }
        Ok(JsonVal::Obj(map))
    }

    fn parse_arr(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut arr = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(arr));
        }
        loop {
            let val = self.parse_val()?;
            arr.push(val);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("Expected ',' or ']' at {}", self.pos)),
            }
        }
        Ok(JsonVal::Arr(arr))
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(format!("Expected '\"' at {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err("Unterminated escape".into());
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err("Bad \\u escape".into());
                        }
                        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                            .map_err(|e| e.to_string())?;
                        let code = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                        self.pos += 4;
                    }
                    other => out.push(other as char),
                }
            } else if b < 0x80 {
                out.push(b as char);
            } else {
                // UTF-8 multi-byte
                let start = self.pos - 1;
                while self.pos < self.bytes.len() && (self.bytes[self.pos] & 0xC0) == 0x80 {
                    self.pos += 1;
                }
                let s = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|e| e.to_string())?;
                out.push_str(s);
            }
        }
        Err("Unterminated string".into())
    }

    fn parse_num(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if matches!(b, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
        let n: f64 = s.parse().map_err(|e: std::num::ParseFloatError| e.to_string())?;
        Ok(JsonVal::Num(n))
    }
}

// ---------------------------------------------------------------------------
// 4x4 column-major matrix math
// ---------------------------------------------------------------------------

fn mat4_identity() -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0, // col 0
        0.0, 1.0, 0.0, 0.0, // col 1
        0.0, 0.0, 1.0, 0.0, // col 2
        0.0, 0.0, 0.0, 1.0, // col 3
    ]
}

fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = a[0 * 4 + row] * b[col * 4 + 0]
                + a[1 * 4 + row] * b[col * 4 + 1]
                + a[2 * 4 + row] * b[col * 4 + 2]
                + a[3 * 4 + row] * b[col * 4 + 3];
        }
    }
    out
}

fn mat4_from_trs(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> [f32; 16] {
    let [x, y, z, w] = q;
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;

    [
        (1.0 - 2.0 * (yy + zz)) * s[0],
        (2.0 * (xy + wz)) * s[0],
        (2.0 * (xz - wy)) * s[0],
        0.0,
        (2.0 * (xy - wz)) * s[1],
        (1.0 - 2.0 * (xx + zz)) * s[1],
        (2.0 * (yz + wx)) * s[1],
        0.0,
        (2.0 * (xz + wy)) * s[2],
        (2.0 * (yz - wx)) * s[2],
        (1.0 - 2.0 * (xx + yy)) * s[2],
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ]
}

fn transform_point(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

fn normal_matrix_3x3(m: &[f32; 16]) -> [f32; 9] {
    // Cofactor matrix of upper-left 3x3 (handles non-uniform scale & mirrors)
    let a = m[0];
    let b = m[4];
    let c = m[8];
    let d = m[1];
    let e = m[5];
    let f = m[9];
    let g = m[2];
    let h = m[6];
    let i = m[10];
    [
        e * i - f * h,
        f * g - d * i,
        d * h - e * g,
        c * h - b * i,
        a * i - c * g,
        b * g - a * h,
        b * f - c * e,
        c * d - a * f,
        a * e - b * d,
    ]
}

fn transform_normal(nm: &[f32; 9], n: [f32; 3]) -> [f32; 3] {
    let x = nm[0] * n[0] + nm[3] * n[1] + nm[6] * n[2];
    let y = nm[1] * n[0] + nm[4] * n[1] + nm[7] * n[2];
    let z = nm[2] * n[0] + nm[5] * n[1] + nm[8] * n[2];
    let len = (x * x + y * y + z * z).sqrt();
    if len > 1e-8 {
        [x / len, y / len, z / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

// ---------------------------------------------------------------------------
// GLB 2.0 Loader
// ---------------------------------------------------------------------------

fn classify_part(name: &str, inherited: PartGroup) -> PartGroup {
    let low = name.to_ascii_lowercase();
    if low.contains("pen asse") {
        PartGroup::Pen
    } else if low.contains("pen_head")
        || low.contains("longer_pen_clamp")
        || low.contains("sg90")
        || low.contains("3mm rod")
    {
        PartGroup::Carriage
    } else if low.contains("y-axis") {
        PartGroup::Gantry
    } else {
        inherited
    }
}

fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_f32_le(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

struct AccessorInfo {
    byte_offset: usize,
    byte_stride: usize,
    count: usize,
    component_type: u32,
}

fn parse_accessor(acc: &JsonVal, buffer_views: &[JsonVal]) -> Result<AccessorInfo, String> {
    let bv_idx = acc
        .get("bufferView")
        .and_then(|v| v.as_usize())
        .ok_or_else(|| "Accessor missing bufferView (Draco compressed?)".to_string())?;
    let bv = buffer_views
        .get(bv_idx)
        .ok_or_else(|| format!("Invalid bufferView index {bv_idx}"))?;
    let bv_off = bv.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
    let acc_off = acc.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
    let stride = bv.get("byteStride").and_then(|v| v.as_usize()).unwrap_or(0);
    let count = acc.get("count").and_then(|v| v.as_usize()).unwrap_or(0);
    let component_type = acc
        .get("componentType")
        .and_then(|v| v.as_usize())
        .unwrap_or(5126) as u32;
    Ok(AccessorInfo {
        byte_offset: bv_off + acc_off,
        byte_stride: stride,
        count,
        component_type,
    })
}

fn read_vec3_f32(bin: &[u8], info: &AccessorInfo) -> Result<Vec<[f32; 3]>, String> {
    let stride = if info.byte_stride == 0 {
        12
    } else {
        info.byte_stride
    };
    let mut out = Vec::with_capacity(info.count);
    for i in 0..info.count {
        let off = info.byte_offset + i * stride;
        if off + 12 > bin.len() {
            return Err("Accessor VEC3 out of BIN bounds".into());
        }
        out.push([
            read_f32_le(bin, off),
            read_f32_le(bin, off + 4),
            read_f32_le(bin, off + 8),
        ]);
    }
    Ok(out)
}

fn read_indices(bin: &[u8], info: &AccessorInfo) -> Result<Vec<u32>, String> {
    let elem_size = match info.component_type {
        5121 => 1,
        5123 => 2,
        5125 => 4,
        other => return Err(format!("Unsupported index componentType {other}")),
    };
    let stride = if info.byte_stride == 0 {
        elem_size
    } else {
        info.byte_stride
    };
    let mut out = Vec::with_capacity(info.count);
    for i in 0..info.count {
        let off = info.byte_offset + i * stride;
        if off + elem_size > bin.len() {
            return Err("Index accessor out of BIN bounds".into());
        }
        let idx = match info.component_type {
            5121 => bin[off] as u32,
            5123 => read_u16_le(bin, off) as u32,
            5125 => read_u32_le(bin, off),
            _ => unreachable!(),
        };
        out.push(idx);
    }
    Ok(out)
}

pub fn load_glb_scene(path: &Path) -> Result<GlbScene, String> {
    let data = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    if data.len() < 20 {
        return Err("GLB file too small".into());
    }
    if &data[0..4] != b"glTF" {
        return Err("Not a valid glTF binary (.glb)".into());
    }
    let version = read_u32_le(&data, 4);
    if version != 2 {
        return Err(format!("Unsupported glTF version {version}"));
    }

    let mut offset = 12usize;
    let mut json_bytes: Option<&[u8]> = None;
    let mut bin_bytes: Option<&[u8]> = None;

    while offset + 8 <= data.len() {
        let chunk_len = read_u32_le(&data, offset) as usize;
        let chunk_type = read_u32_le(&data, offset + 4);
        offset += 8;
        if offset + chunk_len > data.len() {
            return Err("Truncated GLB chunk".into());
        }
        let slice = &data[offset..offset + chunk_len];
        match chunk_type {
            0x4E4F534A => json_bytes = Some(slice), // JSON
            0x004E4942 => bin_bytes = Some(slice),  // BIN
            _ => {}
        }
        offset += chunk_len;
    }

    let json_raw = json_bytes.ok_or_else(|| "GLB missing JSON chunk".to_string())?;
    let bin = bin_bytes.ok_or_else(|| "GLB missing BIN chunk".to_string())?;

    let mut parser = JsonParser::new(json_raw);
    let root = parser.parse_val()?;

    if let Some(req) = root.get("extensionsRequired").and_then(|v| v.as_arr()) {
        for ext in req {
            if ext.as_str() == Some("KHR_draco_mesh_compression") {
                return Err(
                    "GLB uses Draco compression; run gltf-pipeline to decompress it first.".into(),
                );
            }
        }
    }

    let buffer_views = root
        .get("bufferViews")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| "GLB missing bufferViews".to_string())?;
    let accessors = root
        .get("accessors")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| "GLB missing accessors".to_string())?;
    let meshes = root
        .get("meshes")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| "GLB missing meshes".to_string())?;
    let nodes = root
        .get("nodes")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| "GLB missing nodes".to_string())?;
    let materials = root
        .get("materials")
        .and_then(|v| v.as_arr())
        .unwrap_or(&[]);

    // Extract baseColorFactor per material
    let mat_colors: Vec<[f32; 3]> = materials
        .iter()
        .map(|m| {
            if let Some(arr) = m
                .get("pbrMetallicRoughness")
                .and_then(|p| p.get("baseColorFactor"))
                .and_then(|c| c.as_arr())
            {
                if arr.len() >= 3 {
                    return [
                        arr[0].as_f64().unwrap_or(0.72) as f32,
                        arr[1].as_f64().unwrap_or(0.75) as f32,
                        arr[2].as_f64().unwrap_or(0.80) as f32,
                    ];
                }
            }
            [0.72, 0.75, 0.80]
        })
        .collect();

    let mut groups: [GroupMesh; 4] = Default::default();
    let mut bbox_min = [f32::INFINITY; 3];
    let mut bbox_max = [f32::NEG_INFINITY; 3];
    let mut pen_min = [f32::INFINITY; 3];
    let mut pen_max = [f32::NEG_INFINITY; 3];
    let mut total_triangles = 0usize;

    let scene_idx = root.get("scene").and_then(|v| v.as_usize()).unwrap_or(0);
    let root_nodes: Vec<usize> = root
        .get("scenes")
        .and_then(|v| v.as_arr())
        .and_then(|s| s.get(scene_idx))
        .and_then(|s| s.get("nodes"))
        .and_then(|n| n.as_arr())
        .map(|arr| arr.iter().filter_map(|v| v.as_usize()).collect())
        .unwrap_or_else(|| (0..nodes.len().min(1)).collect());

    // Iterative DFS over scene graph
    let mut stack: Vec<(usize, [f32; 16], PartGroup)> = root_nodes
        .into_iter()
        .map(|idx| (idx, mat4_identity(), PartGroup::StaticFrame))
        .collect();

    while let Some((node_idx, parent_mat, parent_group)) = stack.pop() {
        let Some(node) = nodes.get(node_idx) else {
            continue;
        };
        let name = node.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let group = classify_part(name, parent_group);

        let local_mat = if let Some(m_arr) = node.get("matrix").and_then(|v| v.as_arr()) {
            if m_arr.len() == 16 {
                let mut m = [0.0f32; 16];
                for i in 0..16 {
                    m[i] = m_arr[i].as_f64().unwrap_or(0.0) as f32;
                }
                m
            } else {
                mat4_identity()
            }
        } else {
            let t = node
                .get("translation")
                .and_then(|v| v.as_arr())
                .filter(|a| a.len() >= 3)
                .map(|a| {
                    [
                        a[0].as_f64().unwrap_or(0.0) as f32,
                        a[1].as_f64().unwrap_or(0.0) as f32,
                        a[2].as_f64().unwrap_or(0.0) as f32,
                    ]
                })
                .unwrap_or([0.0, 0.0, 0.0]);
            let r = node
                .get("rotation")
                .and_then(|v| v.as_arr())
                .filter(|a| a.len() >= 4)
                .map(|a| {
                    [
                        a[0].as_f64().unwrap_or(0.0) as f32,
                        a[1].as_f64().unwrap_or(0.0) as f32,
                        a[2].as_f64().unwrap_or(0.0) as f32,
                        a[3].as_f64().unwrap_or(1.0) as f32,
                    ]
                })
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let s = node
                .get("scale")
                .and_then(|v| v.as_arr())
                .filter(|a| a.len() >= 3)
                .map(|a| {
                    [
                        a[0].as_f64().unwrap_or(1.0) as f32,
                        a[1].as_f64().unwrap_or(1.0) as f32,
                        a[2].as_f64().unwrap_or(1.0) as f32,
                    ]
                })
                .unwrap_or([1.0, 1.0, 1.0]);
            mat4_from_trs(t, r, s)
        };

        let world_mat = mat4_mul(&parent_mat, &local_mat);
        let norm_mat = normal_matrix_3x3(&world_mat);

        if let Some(mesh_idx) = node.get("mesh").and_then(|v| v.as_usize()) {
            if let Some(mesh) = meshes.get(mesh_idx) {
                if let Some(prims) = mesh.get("primitives").and_then(|v| v.as_arr()) {
                    for prim in prims {
                        let mode = prim.get("mode").and_then(|v| v.as_usize()).unwrap_or(4);
                        if mode != 4 {
                            continue; // only triangles
                        }
                        let Some(attrs) = prim.get("attributes") else {
                            continue;
                        };
                        let Some(pos_acc_idx) = attrs.get("POSITION").and_then(|v| v.as_usize())
                        else {
                            continue;
                        };
                        let pos_info = parse_accessor(&accessors[pos_acc_idx], buffer_views)?;
                        let positions = read_vec3_f32(bin, &pos_info)?;

                        let normals = if let Some(n_idx) =
                            attrs.get("NORMAL").and_then(|v| v.as_usize())
                        {
                            let n_info = parse_accessor(&accessors[n_idx], buffer_views)?;
                            Some(read_vec3_f32(bin, &n_info)?)
                        } else {
                            None
                        };

                        let indices: Vec<u32> = if let Some(idx_acc_idx) =
                            prim.get("indices").and_then(|v| v.as_usize())
                        {
                            let idx_info = parse_accessor(&accessors[idx_acc_idx], buffer_views)?;
                            read_indices(bin, &idx_info)?
                        } else {
                            (0..positions.len() as u32).collect()
                        };

                        let col = prim
                            .get("material")
                            .and_then(|v| v.as_usize())
                            .and_then(|mi| mat_colors.get(mi).copied())
                            .unwrap_or([0.72, 0.75, 0.80]);

                        let g = &mut groups[group as usize];
                        let base_vert = (g.vertices.len() / 9) as u32;

                        if let Some(ref norms) = normals {
                            for (i, &p) in positions.iter().enumerate() {
                                let wp = transform_point(&world_mat, p);
                                let wn = transform_normal(
                                    &norm_mat,
                                    norms.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                                );
                                for k in 0..3 {
                                    bbox_min[k] = bbox_min[k].min(wp[k]);
                                    bbox_max[k] = bbox_max[k].max(wp[k]);
                                    if matches!(group, PartGroup::Pen | PartGroup::Carriage) {
                                        pen_min[k] = pen_min[k].min(wp[k]);
                                        pen_max[k] = pen_max[k].max(wp[k]);
                                    }
                                }
                                g.vertices.extend_from_slice(&[
                                    wp[0], wp[1], wp[2], wn[0], wn[1], wn[2], col[0], col[1],
                                    col[2],
                                ]);
                            }
                            for idx in &indices {
                                g.indices.push(base_vert + *idx);
                            }
                            total_triangles += indices.len() / 3;
                        } else {
                            // Compute flat normals per triangle
                            for tri in indices.chunks_exact(3) {
                                let p0 = transform_point(&world_mat, positions[tri[0] as usize]);
                                let p1 = transform_point(&world_mat, positions[tri[1] as usize]);
                                let p2 = transform_point(&world_mat, positions[tri[2] as usize]);
                                let u = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
                                let v = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
                                let nx = u[1] * v[2] - u[2] * v[1];
                                let ny = u[2] * v[0] - u[0] * v[2];
                                let nz = u[0] * v[1] - u[1] * v[0];
                                let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-8);
                                let wn = [nx / len, ny / len, nz / len];
                                let v_start = (g.vertices.len() / 9) as u32;
                                for wp in [p0, p1, p2] {
                                    for k in 0..3 {
                                        bbox_min[k] = bbox_min[k].min(wp[k]);
                                        bbox_max[k] = bbox_max[k].max(wp[k]);
                                        if matches!(group, PartGroup::Pen | PartGroup::Carriage) {
                                            pen_min[k] = pen_min[k].min(wp[k]);
                                            pen_max[k] = pen_max[k].max(wp[k]);
                                        }
                                    }
                                    g.vertices.extend_from_slice(&[
                                        wp[0], wp[1], wp[2], wn[0], wn[1], wn[2], col[0], col[1],
                                        col[2],
                                    ]);
                                }
                                g.indices.extend_from_slice(&[v_start, v_start + 1, v_start + 2]);
                                total_triangles += 1;
                            }
                        }
                    }
                }
            }
        }

        if let Some(children) = node.get("children").and_then(|v| v.as_arr()) {
            for c in children {
                if let Some(c_idx) = c.as_usize() {
                    stack.push((c_idx, world_mat, group));
                }
            }
        }
    }

    if !bbox_min[0].is_finite() {
        return Err("No triangle geometry found in GLB".into());
    }

    let pen_verts = &groups[PartGroup::Pen as usize].vertices;
    let pen_home = if !pen_verts.is_empty() {
        let mut tip_y = f32::INFINITY;
        for v in pen_verts.chunks_exact(9) {
            tip_y = tip_y.min(v[1]);
        }
        let mut sum_x = 0.0f64;
        let mut sum_z = 0.0f64;
        let mut count = 0usize;
        for v in pen_verts.chunks_exact(9) {
            if v[1] <= tip_y + 0.003 {
                sum_x += v[0] as f64;
                sum_z += v[2] as f64;
                count += 1;
            }
        }
        if count > 0 {
            [(sum_x / count as f64) as f32, tip_y, (sum_z / count as f64) as f32]
        } else {
            [
                0.5 * (pen_min[0] + pen_max[0]),
                tip_y,
                0.5 * (pen_min[2] + pen_max[2]),
            ]
        }
    } else if pen_min[0].is_finite() {
        [
            0.5 * (pen_min[0] + pen_max[0]),
            pen_min[1],
            0.5 * (pen_min[2] + pen_max[2]),
        ]
    } else {
        [
            0.5 * (bbox_min[0] + bbox_max[0]),
            bbox_min[1],
            0.5 * (bbox_min[2] + bbox_max[2]),
        ]
    };

    Ok(GlbScene {
        groups,
        bbox_min,
        bbox_max,
        pen_home,
        total_triangles,
    })
}
