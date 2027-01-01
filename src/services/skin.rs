//! 皮肤：头像（头部 8×8 贴图 + 帽子层）解析、LittleSkin 皮肤拉取、
//! 以及离线皮肤在游戏内的落地（CustomSkinLoader 本地皮肤）。

use std::path::{Path, PathBuf};

/// 合成后的头部贴图（固定 64×64，RGBA8，已就近放大）。
pub struct Head {
    pub size: u32,
    pub rgba: Vec<u8>,
}

/// 支持的皮肤尺寸：64×64（1.8+）、64×32（旧版）以及 64 的整数倍高清皮肤。
fn skin_scale(w: u32, h: u32) -> Option<u32> {
    if w == 0 || h == 0 || w % 64 != 0 {
        return None;
    }
    let k = w / 64;
    if h == 64 * k || h == 32 * k {
        Some(k)
    } else {
        None
    }
}

/// 从皮肤 PNG 里裁出头部（基础层 + 帽子层 alpha 叠加），并放大到 `out` 像素。
pub fn head_from_png(bytes: &[u8], out: u32) -> Result<Head, String> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|e| format!("不是有效的 PNG：{e}"))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    let Some(k) = skin_scale(w, h) else {
        return Err(format!(
            "皮肤尺寸不受支持：{w}×{h}（应为 64×64、64×32 或 64 的整数倍）"
        ));
    };
    let modern = h == 64 * k; // 1.8+ 布局才有帽子层
    let cell = 8 * k; // 头部区域边长（原生像素）

    // 先在原生分辨率下把帽子层叠到基础层上
    let mut head_native = vec![0u8; (cell * cell * 4) as usize];
    for y in 0..cell {
        for x in 0..cell {
            let base = img.get_pixel(8 * k + x, 8 * k + y).0;
            let mut px = base;
            if modern {
                let hat = img.get_pixel(40 * k + x, 8 * k + y).0;
                let a = hat[3] as u32;
                if a > 0 {
                    let inv = 255 - a;
                    for i in 0..3 {
                        px[i] = ((hat[i] as u32 * a + px[i] as u32 * inv + 127) / 255) as u8;
                    }
                    px[3] = (a + (px[3] as u32 * inv + 127) / 255).min(255) as u8;
                }
            }
            let idx = ((y * cell + x) * 4) as usize;
            head_native[idx..idx + 4].copy_from_slice(&px);
        }
    }

    // 就近放大到 out×out
    let mut rgba = vec![0u8; (out * out * 4) as usize];
    for y in 0..out {
        for x in 0..out {
            let sx = (x * cell / out).min(cell - 1);
            let sy = (y * cell / out).min(cell - 1);
            let src = ((sy * cell + sx) * 4) as usize;
            let dst = ((y * out + x) * 4) as usize;
            rgba[dst..dst + 4].copy_from_slice(&head_native[src..src + 4]);
        }
    }
    Ok(Head { size: out, rgba })
}

/// 只做尺寸校验，不生成贴图。
pub fn validate(bytes: &[u8]) -> Result<(u32, u32), String> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|e| format!("不是有效的 PNG：{e}"))?;
    let (w, h) = (img.width(), img.height());
    if skin_scale(w, h).is_none() {
        return Err(format!(
            "皮肤尺寸不受支持：{w}×{h}（应为 64×64、64×32 或 64 的整数倍）"
        ));
    }
    Ok((w, h))
}

// ---------------------------------------------------------------- 缓存目录

/// 启动器缓存皮肤的位置：`<base_dir>/skins/<uuid>.png`
pub fn cache_path(base_dir: &Path, uuid: &str) -> PathBuf {
    base_dir.join("skins").join(format!("{uuid}.png"))
}

pub fn write_cache(base_dir: &Path, uuid: &str, bytes: &[u8]) -> Option<PathBuf> {
    let path = cache_path(base_dir, uuid);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok()?;
    }
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

// ---------------------------------------------------------------- Base64

/// 只用于解析 Yggdrasil 的 textures 属性（标准 base64，含填充）。
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits = 0;
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

// ---------------------------------------------------------------- 游戏内落地

/// CustomSkinLoader 的 Modrinth 项目 ID。
const CSL_PROJECT: &str = "idMHQ4n2";

/// CustomSkinLoader 配置文件（本地皮肤加载器）。
const CSL_CONFIG: &str = r#"{
  "loadlist": [
    {
      "name": "LocalSkin",
      "type": "Legacy",
      "checkPNG": false,
      "skin": "LocalSkin/skins/{USERNAME}.png",
      "model": "auto",
      "cape": "LocalSkin/capes/{USERNAME}.png",
      "elytra": "LocalSkin/elytra/{USERNAME}.png"
    }
  ],
  "enableDynamicSkull": true,
  "enableTransparentSkin": true,
  "forceIgnoreHttpsCertificate": false,
  "enableCape": true,
  "enableElytra": true,
  "cacheExpiry": 30
}
"#;

/// 把离线皮肤装进实例：写 LocalSkin 文件 + CSL 配置，缺模组时从 Modrinth 拉一个。
///
/// `loader` 为 `fabric` / `quilt` / `forge` / `neoforge` 时才会装模组；
/// 原版实例没有注入点，直接返回说明。
pub fn apply_offline_skin(
    game_dir: &Path,
    mods_dir: &Path,
    mc_version: &str,
    loader: &str,
    username: &str,
    skin_png: &[u8],
    cache_dir: &Path,
    log: &mut dyn FnMut(String),
) -> Result<(), String> {
    // 1) 本地皮肤文件
    let base = game_dir.join("CustomSkinLoader");
    let skin_dir = base.join("LocalSkin").join("skins");
    std::fs::create_dir_all(&skin_dir).map_err(|e| format!("创建 LocalSkin 目录失败：{e}"))?;
    let skin_file = skin_dir.join(format!("{username}.png"));
    std::fs::write(&skin_file, skin_png).map_err(|e| format!("写入本地皮肤失败：{e}"))?;
    // 帽子层/披风目录保持存在，CSL 找不到时会自行忽略
    let _ = std::fs::create_dir_all(base.join("LocalSkin").join("capes"));
    let _ = std::fs::create_dir_all(base.join("LocalSkin").join("elytra"));

    // 2) 配置
    let config_file = base.join("CustomSkinLoader.json");
    let need_write = std::fs::read_to_string(&config_file)
        .map(|t| !t.contains("LocalSkin"))
        .unwrap_or(true);
    if need_write {
        std::fs::write(&config_file, CSL_CONFIG).map_err(|e| format!("写入 CSL 配置失败：{e}"))?;
    }

    // 3) 模组本身
    if matches!(loader, "vanilla" | "") {
        return Err(
            "当前实例是原版，游戏内皮肤需要 Fabric / Quilt / Forge / NeoForge（CustomSkinLoader）"
                .to_owned(),
        );
    }
    std::fs::create_dir_all(mods_dir).map_err(|e| format!("创建 mods 目录失败：{e}"))?;
    let has_csl = std::fs::read_dir(mods_dir)
        .map(|rd| {
            rd.flatten().any(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                n.starts_with("customskinloader") && n.ends_with(".jar")
            })
        })
        .unwrap_or(false);
    if has_csl {
        log("CustomSkinLoader 已安装，跳过下载".to_owned());
        return Ok(());
    }

    // 缓存目录：<base_dir>/cache/csl/<mc>-<loader>.jar
    let cached = cache_dir.join(format!("csl-v2-{mc_version}-{loader}.jar"));
    let data = if cached.is_file() {
        std::fs::read(&cached).map_err(|e| format!("读取缓存失败：{e}"))?
    } else {
        log(format!(
            "下载 CustomSkinLoader（Minecraft {mc_version} / {loader}）..."
        ));
        let list = crate::services::modrinth::api_get(&format!(
            "/project/{CSL_PROJECT}/version?game_versions={}&loaders={}",
            urlencode(&format!("[\"{mc_version}\"]")),
            urlencode(&format!("[\"{loader}\"]"))
        ))?;
        // 15.x 的 Universal 在 Forge 47（1.20.1）上会因 JPMS 包冲突起不来，
        // 优先挑加载器专属构建（ForgeV2 / Fabric），Universal 只作兜底。
        let want = match loader {
            "fabric" | "quilt" => "fabric",
            _ => "forgev2",
        };
        let mut pick_specific: Option<(String, String, i64, String)> = None;
        let mut pick_any: Option<(String, String, i64, String)> = None;
        for v in list.as_array().into_iter().flatten() {
            let loaders_ok = v
                .get("loaders")
                .and_then(|l| l.as_array())
                .map(|a| {
                    a.iter()
                        .any(|x| x.as_str() == Some(loader) || x.as_str() == Some("fabric"))
                })
                .unwrap_or(false);
            if !loaders_ok {
                continue;
            }
            let files = v.get("files").and_then(|f| f.as_array());
            let Some(f0) = files.and_then(|f| f.first()) else {
                continue;
            };
            let fname = f0.get("filename").and_then(|x| x.as_str()).unwrap_or("");
            let furl = f0.get("url").and_then(|x| x.as_str()).unwrap_or("");
            let fsize = f0.get("size").and_then(|x| x.as_i64()).unwrap_or(0);
            let fsha1 = f0
                .get("hashes")
                .and_then(|h| h.get("sha1"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_owned();
            if !fname.ends_with(".jar") || furl.is_empty() {
                continue;
            }
            let lower = fname.to_lowercase();
            let specific = if want == "forgev2" {
                lower.contains("forgev2")
            } else {
                lower.contains("fabric")
            };
            if specific && pick_specific.is_none() {
                pick_specific = Some((fname.to_owned(), furl.to_owned(), fsize, fsha1));
                break;
            }
            if pick_any.is_none() {
                pick_any = Some((fname.to_owned(), furl.to_owned(), fsize, fsha1));
            }
        }
        let pick = pick_specific.or(pick_any);
        let Some((fname, url, size, sha1)) = pick else {
            return Err(format!(
                "Modrinth 上没有适用于 {mc_version} / {loader} 的 CustomSkinLoader 构建"
            ));
        };
        let candidates = crate::services::modrinth::cdn_candidates(&url);
        let data = crate::services::http::get_bytes_multi(&candidates, size, &sha1)?;
        if data.len() < 1024 {
            return Err("CustomSkinLoader 下载内容异常".to_owned());
        }
        if let Some(dir) = cached.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&cached, &data);
        let _ = std::fs::write(mods_dir.join(&fname), &data);
        log(format!("已安装 CustomSkinLoader：{fname}"));
        return Ok(());
    };
    // 命中缓存
    let name = format!("CustomSkinLoader-{mc_version}.jar");
    std::fs::write(mods_dir.join(&name), &data).map_err(|e| format!("写入模组失败：{e}"))?;
    log(format!("已从缓存安装 CustomSkinLoader：{name}"));
    Ok(())
}

fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// 从 Yggdrasil 会话档案里取皮肤地址。
pub fn skin_url_from_profile(v: &serde_json::Value) -> Option<String> {
    // 1) 直接字段（部分服务端把 textures 解码后返回）
    if let Some(u) = v
        .pointer("/textures/SKIN/url")
        .and_then(|x| x.as_str())
        .filter(|u| !u.is_empty())
    {
        return Some(u.to_owned());
    }
    // 2) 标准 Yggdrasil：properties[name=textures].value 是 base64 的 JSON
    for p in v.get("properties")?.as_array()? {
        if p.get("name").and_then(|x| x.as_str()) != Some("textures") {
            continue;
        }
        let raw = p.get("value").and_then(|x| x.as_str())?;
        let bytes = base64_decode(raw)?;
        let tv: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        if let Some(u) = tv
            .pointer("/textures/SKIN/url")
            .and_then(|x| x.as_str())
            .filter(|u| !u.is_empty())
        {
            return Some(u.to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        let v = base64_decode("eyJ0ZXh0dXJlcyI6e319");
        assert_eq!(v.unwrap(), br#"{"textures":{}}"#);
    }

    #[test]
    fn parse_profile_textures() {
        let inner = br#"{"textures":{"SKIN":{"url":"https://x/skin.png"}}}"#;
        let enc = base64_encode(inner);
        let v: serde_json::Value = serde_json::from_str(&format!(
            r#"{{"properties":[{{"name":"textures","value":"{enc}"}}]}}"#
        ))
        .unwrap();
        assert_eq!(
            skin_url_from_profile(&v).as_deref(),
            Some("https://x/skin.png")
        );
    }

    fn base64_encode(bytes: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                T[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                T[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    #[test]
    fn head_from_skin_64x64() {
        // 构造一张 64×64：头部基础层纯红，帽子层左上角叠白
        let mut buf = vec![0u8; 64 * 64 * 4];
        for y in 8..16 {
            for x in 8..16 {
                let i = (y * 64 + x) * 4;
                buf[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let i = (8 * 64 + 8) * 4;
        buf[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
        let mut png = Vec::new();
        {
            let img = image::RgbaImage::from_raw(64, 64, buf).unwrap();
            img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
        }
        let head = head_from_png(&png, 64).unwrap();
        // 左上角像素是帽子层的白色，其余是基础层红色
        assert_eq!(&head.rgba[0..4], &[255, 255, 255, 255]);
        let i = (32 * 64 + 32) * 4;
        assert_eq!(&head.rgba[i..i + 4], &[255, 0, 0, 255]);
    }

    #[test]
    fn reject_bad_size() {
        let img = image::RgbaImage::new(100, 100);
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert!(head_from_png(&png, 64).is_err());
    }
}
