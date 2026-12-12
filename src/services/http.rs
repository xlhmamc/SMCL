//! HTTP 访问层：单一 ureq Agent（rustls + ring）、镜像源改写、超时与错误归一化。

use std::sync::OnceLock;
use std::time::Duration;

pub static USER_AGENT: &str = "SMCL/0.2 (Minecraft Launcher; +https://github.com/xlhmamc/SMCL)";

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        // rustls 需要显式安装 CryptoProvider（不引入 aws-lc-rs）
        let _ = rustls::crypto::ring::default_provider().install_default();
        let cfg = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(600)))
            .timeout_connect(Some(Duration::from_secs(20)))
            // 单次读取超时：镜像偶发挂起时尽快失败并重试，而不是拖住整批下载
            .timeout_per_read(Some(Duration::from_secs(45)))
            .user_agent(USER_AGENT)
            .build();
        cfg.into()
    })
}

/// API 专用 agent：短超时，避免偶发连接挂起把界面拖住。
fn api_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let cfg = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(25)))
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_per_read(Some(Duration::from_secs(20)))
            .user_agent(USER_AGENT)
            .build();
        cfg.into()
    })
}

pub fn get_json_quick(url: &str) -> Result<serde_json::Value, String> {
    let resp = api_agent()
        .get(url)
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let text = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{url}: JSON 解析失败: {e}"))
}

pub fn post_json_quick(url: &str, body: &str) -> Result<String, String> {
    let resp = api_agent()
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .send(body)
        .map_err(|e| format!("{url}: {e}"))?;
    resp.into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))
}

pub fn get_string(url: &str) -> Result<String, String> {
    let resp = agent().get(url).call().map_err(|e| format!("{url}: {e}"))?;
    resp.into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))
}

pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let resp = agent().get(url).call().map_err(|e| format!("{url}: {e}"))?;
    resp.into_body()
        .with_config()
        .limit(512_u64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

pub fn post_json(url: &str, body: &str) -> Result<String, String> {
    let resp = agent()
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .send(body)
        .map_err(|e| format!("{url}: {e}"))?;
    resp.into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))
}

pub fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let text = get_string(url)?;
    serde_json::from_str(&text).map_err(|e| format!("{url}: JSON 解析失败: {e}"))
}

/// 下载到文件（流式，边读边写，避免几十 MB 的客户端 Jar 全量驻留内存）。
pub fn download_to_file(url: &str, path: &std::path::Path) -> Result<u64, String> {
    use std::io::{Read, Write};
    let resp = agent().get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut body = resp.into_body().into_reader();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("创建目录失败 {dir:?}: {e}"))?;
    }
    let tmp = path.with_extension("part");
    let mut file = std::fs::File::create(&tmp).map_err(|e| format!("创建文件失败 {tmp:?}: {e}"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = body.read(&mut buf).map_err(|e| format!("读取响应失败: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("写入失败 {tmp:?}: {e}"))?;
        total += n as u64;
    }
    drop(file);
    std::fs::rename(&tmp, path).map_err(|e| format!("重命名失败 {tmp:?}: {e}"))?;
    Ok(total)
}

// ---------------- 镜像源 ----------------

pub const SOURCE_BMCLAPI: i32 = 0;
pub const SOURCE_MCBBS: i32 = 1;
pub const SOURCE_OFFICIAL: i32 = 2;

pub fn manifest_url(source: i32) -> &'static str {
    match source {
        SOURCE_BMCLAPI => "https://bmclapi2.bangbang93.com/mc/game/version_manifest_v2.json",
        SOURCE_MCBBS => "https://download.mcbbs.net/mc/game/version_manifest_v2.json",
        _ => "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
    }
}

pub fn asset_base(source: i32) -> &'static str {
    match source {
        SOURCE_BMCLAPI => "https://bmclapi2.bangbang93.com/assets",
        SOURCE_MCBBS => "https://download.mcbbs.net/assets",
        _ => "https://resources.download.minecraft.net",
    }
}

/// 官方 URL → 镜像 URL（官方源原样返回）。
pub fn mirror(url: &str, source: i32) -> String {
    match source {
        SOURCE_BMCLAPI => url
            .replace("https://piston-meta.mojang.com", "https://bmclapi2.bangbang93.com")
            .replace("https://launchermeta.mojang.com", "https://bmclapi2.bangbang93.com")
            .replace("https://piston-data.mojang.com", "https://bmclapi2.bangbang93.com")
            .replace(
                "https://libraries.minecraft.net",
                "https://bmclapi2.bangbang93.com/libraries",
            )
            .replace(
                "https://resources.download.minecraft.net",
                "https://bmclapi2.bangbang93.com/assets",
            ),
        SOURCE_MCBBS => url
            .replace("https://piston-meta.mojang.com", "https://download.mcbbs.net")
            .replace("https://launchermeta.mojang.com", "https://download.mcbbs.net")
            .replace("https://piston-data.mojang.com", "https://download.mcbbs.net")
            .replace("https://libraries.minecraft.net", "https://download.mcbbs.net/maven")
            .replace(
                "https://resources.download.minecraft.net",
                "https://download.mcbbs.net/assets",
            ),
        _ => url.to_owned(),
    }
}

// ---------------- 工具 ----------------

pub fn sha1_hex(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(bytes);
    h.finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn sha1_file(path: &std::path::Path) -> Option<String> {
    use sha1::{Digest, Sha1};
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn sha1_matches(path: &std::path::Path, expected: &str) -> bool {
    if expected.is_empty() {
        return path.exists();
    }
    match sha1_file(path) {
        Some(actual) => actual.eq_ignore_ascii_case(expected),
        None => false,
    }
}

/// 目标 OS 键（Minecraft 版本 JSON 使用 linux/osx/windows）。
pub fn os_key() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

pub fn os_arch_name() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86"
    }
}

pub fn arch_bits() -> &'static str {
    if cfg!(target_arch = "x86_64") || cfg!(target_arch = "aarch64") {
        "64"
    } else {
        "32"
    }
}

pub fn classpath_separator() -> &'static str {
    if cfg!(target_os = "windows") { ";" } else { ":" }
}
