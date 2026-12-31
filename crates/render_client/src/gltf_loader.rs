//! Static triangle primitives in a GLB 2.0 binary buffer. Offsets and strides
//! are checked against the buffer view before allocating decoded attributes.
use serde_json::Value;

#[derive(Debug)]
pub struct Primitive {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub texcoords: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub png: Option<Vec<u8>>,
    pub morph_positions: Vec<Vec<[f32; 3]>>,
}
type Result<T> = std::result::Result<T, &'static str>;
fn num(v: &Value) -> Result<usize> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or("invalid index or size")
}
fn offset(v: &Value) -> Result<usize> {
    if v.is_null() { Ok(0) } else { num(v) }
}
fn word(bytes: &[u8]) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(..4)
            .and_then(|b| b.try_into().ok())
            .ok_or("truncated word")?,
    ))
}
fn chunk<'a>(cursor: &mut &'a [u8], kind: u32) -> Result<&'a [u8]> {
    let n = word(cursor)? as usize;
    if !n.is_multiple_of(4) || word(cursor.get(4..).ok_or("short chunk")?)? != kind {
        return Err("invalid chunk");
    }
    let (data, tail) = cursor
        .get(8..)
        .and_then(|b| b.split_at_checked(n))
        .ok_or("short chunk data")?;
    *cursor = tail;
    Ok(data)
}
struct Data<'a> {
    json: Value,
    bin: &'a [u8],
}
impl Data<'_> {
    fn view(&self, id: &Value) -> Result<(&Value, &[u8])> {
        let view = &self.json["bufferViews"][num(id)?];
        if num(&view["buffer"])? != 0 {
            return Err("external buffer");
        }
        let bytes = self
            .bin
            .get(offset(&view["byteOffset"])?..)
            .and_then(|b| b.get(..num(&view["byteLength"]).ok()?))
            .ok_or("invalid view range")?;
        Ok((view, bytes))
    }
    fn elements(
        &self,
        id: &Value,
        ty: &str,
        component: usize,
        width: usize,
    ) -> Result<impl Iterator<Item = &[u8]>> {
        let a = &self.json["accessors"][num(id)?];
        if a["type"] != ty || num(&a["componentType"])? != component || !a["sparse"].is_null() {
            return Err("unsupported accessor");
        }
        let (v, bytes) = self.view(&a["bufferView"])?;
        let bytes = bytes
            .get(offset(&a["byteOffset"])?..)
            .ok_or("invalid accessor offset")?;
        let stride = if v["byteStride"].is_null() {
            width
        } else {
            num(&v["byteStride"])?
        };
        let count = num(&a["count"])?;
        if stride < width
            || count == 0
            || (count - 1)
                .checked_mul(stride)
                .and_then(|n| n.checked_add(width))
                .is_none_or(|end| end > bytes.len())
        {
            return Err("invalid accessor bounds");
        }
        Ok(bytes.chunks(stride).take(count).map(move |b| &b[..width]))
    }
    fn vectors<const N: usize>(&self, id: &Value) -> Result<Vec<[f32; N]>> {
        self.elements(id, if N == 3 { "VEC3" } else { "VEC2" }, 5126, N * 4)?
            .map(|b| {
                let mut out = [0.; N];
                for (dst, src) in out.iter_mut().zip(b.as_chunks::<4>().0) {
                    *dst = f32::from_bits(word(src)?);
                    if !dst.is_finite() {
                        return Err("invalid float");
                    }
                }
                Ok(out)
            })
            .collect()
    }
    fn primitive(&self, p: &Value) -> Result<Primitive> {
        if p["mode"].as_u64().unwrap_or(4) != 4 {
            return Err("expected triangles");
        }
        let a = &p["attributes"];
        let positions = self.vectors(&a["POSITION"])?;
        let normals = if a["NORMAL"].is_null() {
            Vec::new()
        } else {
            self.vectors(&a["NORMAL"])?
        };
        let texcoords = if a["TEXCOORD_0"].is_null() {
            Vec::new()
        } else {
            self.vectors(&a["TEXCOORD_0"])?
        };
        if [normals.len(), texcoords.len()]
            .iter()
            .any(|&n| n != 0 && n != positions.len())
        {
            return Err("attribute count mismatch");
        }
        let mut indices = Vec::new();
        if p["indices"].is_null() {
            indices.extend(0..u32::try_from(positions.len()).map_err(|_| "too many vertices")?);
        } else {
            let component = num(&self.json["accessors"][num(&p["indices"])?]["componentType"])?;
            let width = match component {
                5121 => 1,
                5123 => 2,
                5125 => 4,
                _ => return Err("unsupported index type"),
            };
            for b in self.elements(&p["indices"], "SCALAR", component, width)? {
                let mut n = [0; 4];
                n[..width].copy_from_slice(b);
                indices.push(u32::from_le_bytes(n));
            }
        }
        if !indices.len().is_multiple_of(3)
            || indices.iter().any(|&n| n as usize >= positions.len())
        {
            return Err("invalid triangles");
        }
        let m = p["material"]
            .as_u64()
            .map(|n| &self.json["materials"][n as usize]["pbrMetallicRoughness"])
            .unwrap_or(&Value::Null);
        let mut base_color = [1.; 4];
        if let Some(color) = m["baseColorFactor"].as_array() {
            if color.len() != 4 {
                return Err("invalid color");
            }
            for (dst, c) in base_color.iter_mut().zip(color) {
                *dst = c.as_f64().ok_or("invalid color")? as f32;
            }
        }
        let png = if let Some(id) = m["baseColorTexture"]["index"].as_u64() {
            let image = &self.json["images"][num(&self.json["textures"][id as usize]["source"])?];
            if image["mimeType"] != "image/png" {
                return Err("expected embedded PNG");
            }
            Some(self.view(&image["bufferView"])?.1.to_vec())
        } else {
            None
        };
        let mut morph_positions = Vec::new();
        for t in p["targets"].as_array().into_iter().flatten() {
            if !t["POSITION"].is_null() {
                let delta = self.vectors(&t["POSITION"])?;
                if delta.len() != positions.len() {
                    return Err("invalid morph count");
                }
                morph_positions.push(delta);
            }
        }
        Ok(Primitive {
            positions,
            normals,
            texcoords,
            indices,
            base_color,
            metallic: m["metallicFactor"].as_f64().unwrap_or(1.) as f32,
            roughness: m["roughnessFactor"].as_f64().unwrap_or(1.) as f32,
            png,
            morph_positions,
        })
    }
}
fn components<const N: usize>(v: &Value, default: [f32; N]) -> Result<[f32; N]> {
    if v.is_null() {
        return Ok(default);
    }
    let values = v
        .as_array()
        .filter(|a| a.len() == N)
        .ok_or("invalid transform")?;
    let mut result = default;
    for (dst, src) in result.iter_mut().zip(values) {
        *dst = src.as_f64().ok_or("invalid transform")? as f32;
        if !dst.is_finite() {
            return Err("nonfinite transform");
        }
    }
    Ok(result)
}
fn local_transform(node: &Value) -> Result<glam::Mat4> {
    use glam::{Mat4, Quat, Vec3};
    if !node["matrix"].is_null() {
        return Ok(Mat4::from_cols_array(&components(
            &node["matrix"],
            [0.; 16],
        )?));
    }
    let translation = Vec3::from(components(&node["translation"], [0.; 3])?);
    let scale = Vec3::from(components(&node["scale"], [1.; 3])?);
    let rot = Quat::from_array(components(&node["rotation"], [0., 0., 0., 1.])?);
    if rot.length_squared() < 1e-8 {
        return Err("invalid rotation");
    }
    Ok(Mat4::from_scale_rotation_translation(
        scale,
        rot.normalize(),
        translation,
    ))
}
fn append_mesh(
    data: &Data<'_>,
    mesh: &Value,
    transform: glam::Mat4,
    out: &mut Vec<Primitive>,
) -> Result<()> {
    for p in mesh["primitives"].as_array().ok_or("missing primitives")? {
        let mut primitive = data.primitive(p)?;
        for v in &mut primitive.positions {
            *v = transform.transform_point3((*v).into()).into();
        }
        let linear = glam::Mat3::from_mat4(transform);
        if linear.determinant().abs() > 1e-10 {
            let normal = linear.inverse().transpose();
            for v in &mut primitive.normals {
                *v = (normal * glam::Vec3::from(*v)).normalize_or_zero().into();
            }
        }
        for v in primitive.morph_positions.iter_mut().flatten() {
            *v = (linear * glam::Vec3::from(*v)).into();
        }
        out.push(primitive);
    }
    Ok(())
}
pub fn parse_glb_bytes(bytes: &[u8]) -> Result<Vec<Primitive>> {
    if bytes.get(..4) != Some(b"glTF")
        || word(bytes.get(4..).ok_or("short header")?)? != 2
        || word(bytes.get(8..).ok_or("short header")?)? as usize != bytes.len()
    {
        return Err("invalid GLB header");
    }
    let mut cursor = &bytes[12..];
    let json: Value =
        serde_json::from_slice(chunk(&mut cursor, 0x4e4f534a)?).map_err(|_| "invalid JSON")?;
    if json["asset"]["version"] != "2.0" {
        return Err("unsupported glTF version");
    }
    let bin = chunk(&mut cursor, 0x004e4942)?
        .get(..num(&json["buffers"][0]["byteLength"])?)
        .ok_or("short BIN")?;
    let data = Data { json, bin };
    let mut out = Vec::new();
    if let Some(scenes) = data.json["scenes"].as_array() {
        let nodes = data.json["nodes"].as_array().ok_or("missing nodes")?;
        let roots = scenes
            .get(offset(&data.json["scene"])?)
            .and_then(|s| s["nodes"].as_array())
            .ok_or("missing scene")?;
        let mut stack = Vec::new();
        for r in roots.iter().rev() {
            stack.push((num(r)?, glam::Mat4::IDENTITY));
        }
        let mut visited = vec![false; nodes.len()];
        while let Some((id, parent)) = stack.pop() {
            let node = nodes.get(id).ok_or("invalid node")?;
            if std::mem::replace(&mut visited[id], true) {
                return Err("repeated node in scene");
            }
            let transform = parent * local_transform(node)?;
            if !node["mesh"].is_null() {
                append_mesh(
                    &data,
                    &data.json["meshes"][num(&node["mesh"])?],
                    transform,
                    &mut out,
                )?;
            }
            for child in node["children"].as_array().into_iter().flatten().rev() {
                stack.push((num(child)?, transform));
            }
        }
    } else {
        for mesh in data.json["meshes"].as_array().ok_or("missing meshes")? {
            append_mesh(&data, mesh, glam::Mat4::IDENTITY, &mut out)?;
        }
    }
    if out.is_empty() {
        return Err("empty mesh");
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn triangle_and_truncated_containers() {
        let mut json=br#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}]}"#.to_vec();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut bytes = b"glTF".to_vec();
        for n in [2, 64 + json.len() as u32, json.len() as u32, 0x4e4f534a] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(json);
        bytes.extend(36u32.to_le_bytes());
        bytes.extend(0x004e4942u32.to_le_bytes());
        for v in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
            bytes.extend(v.to_le_bytes());
        }
        assert_eq!(parse_glb_bytes(&bytes).unwrap()[0].indices, [0, 1, 2]);
        for n in 0..bytes.len() {
            assert!(parse_glb_bytes(&bytes[..n]).is_err());
        }
        bytes[16] = 0;
        assert!(parse_glb_bytes(&bytes).is_err());
    }
}
