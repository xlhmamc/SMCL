//! HTTP 访问层：单一 ureq Agent（rustls + ring）、镜像源改写、超时与错误归一化。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub static USER_AGENT: &str = "SMCL/0.2 (Minecraft Launcher; +https://github.com/xlhmamc/SMCL)";

/// 代理地址（空 = 不使用）。设置变更时重建连接池。
static PROXY: OnceLock<Mutex<String>> = OnceLock::new();
/// 下载限速（字节/秒，0 = 不限）。
static SPEED_LIMIT: AtomicU64 = AtomicU64::new(0);

struct Agents {
    proxy: String,
    general: ureq::Agent,
    api: ureq::Agent,
}

fn proxy_slot() -> &'static Mutex<String> {
    PROXY.get_or_init(|| Mutex::new(String::new()))
}

fn build_agents(proxy: &str) -> Agents {
    // rustls 需要显式安装 CryptoProvider（不引入 aws-lc-rs）
    let _ = rustls::crypto::ring::default_provider().install_default();
    let proxy_obj = if proxy.trim().is_empty() {
        None
    } else {
        ureq::Proxy::new(proxy.trim()).ok()
    };

    let general = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(600)))
        .timeout_connect(Some(Duration::from_secs(20)))
        // 单次读取超时：镜像偶发挂起时尽快失败并重试，而不是拖住整批下载
        .timeout_per_read(Some(Duration::from_secs(45)))
        .proxy(proxy_obj.clone())
        .user_agent(USER_AGENT)
        .build()
        .into();

    let api = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(25)))
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .proxy(proxy_obj)
        .user_agent(USER_AGENT)
        .build()
        .into();

    Agents {
        proxy: proxy.to_owned(),
        general,
        api,
    }
}

static AGENTS: OnceLock<Mutex<Arc<Agents>>> = OnceLock::new();

fn agents_slot() -> &'static Mutex<Arc<Agents>> {
    AGENTS.get_or_init(|| Mutex::new(Arc::new(build_agents(""))))
}

fn agents() -> Arc<Agents> {
    let proxy = proxy_slot().lock().map(|p| p.clone()).unwrap_or_default();
    let mut slot = match agents_slot().lock() {
        Ok(s) => s,
        Err(e) => e.into_inner(),
    };
    if slot.proxy != proxy {
        *slot = Arc::new(build_agents(&proxy));
    }
    slot.clone()
}

/// 返回 agent 的共享句柄（连同 Arc 一起保留连接池）
fn agent_pair() -> (Arc<ureq::Agent>, Arc<ureq::Agent>) {
    let a = agents();
    (Arc::new(a.general.clone()), Arc::new(a.api.clone()))
}

/// 应用网络设置（代理与限速）。可在运行期多次调用。
pub fn configure(proxy: &str, speed_limit_kbps: i32) {
    if let Ok(mut p) = proxy_slot().lock() {
        *p = proxy.trim().to_owned();
    }
    let bps = if speed_limit_kbps > 0 {
        speed_limit_kbps as u64 * 1024
    } else {
        0
    };
    SPEED_LIMIT.store(bps, Ordering::Relaxed);
    // 触发一次重建
    let _ = agents();
}

/// 下载限速器：按累计字节数补齐应消耗的时间。
struct Throttle {
    limit: u64,
    started: Instant,
    total: u64,
}

impl Throttle {
    fn new() -> Self {
        Self {
            limit: SPEED_LIMIT.load(Ordering::Relaxed),
            started: Instant::now(),
            total: 0,
        }
    }

    fn account(&mut self, bytes: usize) {
        if self.limit == 0 {
            return;
        }
        self.total += bytes as u64;
        let expected = Duration::from_secs_f64(self.total as f64 / self.limit as f64);
        let elapsed = self.started.elapsed();
        if expected > elapsed {
            std::thread::sleep(expected - elapsed);
        }
    }
}

pub fn get_json_quick(url: &str) -> Result<serde_json::Value, String> {
    let (_, api_agent) = agent_pair();
    let resp = api_agent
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
    let (_, api_agent) = agent_pair();
    let resp = api_agent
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
    let (agent, _) = agent_pair();
    let resp = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    resp.into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))
}

pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let (agent, _) = agent_pair();
    let resp = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    resp.into_body()
        .with_config()
        .limit(512_u64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

pub fn post_json(url: &str, body: &str) -> Result<String, String> {
    let (agent, _) = agent_pair();
    let resp = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .send(body)
        .map_err(|e| format!("{url}: {e}"))?;
    resp.into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))
}

/// 表单 POST（`application/x-www-form-urlencoded`）。OAuth 令牌端点用。
/// 不把 4xx/5xx 当传输错误，返回 `(状态码, 响应体)`，便于读取 `error_description`。
pub fn post_form_status(url: &str, form: &str) -> Result<(u16, String), String> {
    let (_, api_agent) = agent_pair();
    let resp = api_agent
        .post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .config()
        .http_status_as_error(false)
        .build()
        .send(form)
        .map_err(|e| format!("{url}: {e}"))?;
    let status = resp.status().as_u16();
    let body = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))?;
    Ok((status, body))
}

/// JSON POST，可带 Bearer，返回 `(状态码, 响应体)`（Xbox / Minecraft API 用）。
pub fn post_json_status(
    url: &str,
    body: &str,
    bearer: Option<&str>,
) -> Result<(u16, String), String> {
    let (_, api_agent) = agent_pair();
    let mut req = api_agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json");
    if let Some(token) = bearer {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let resp = req
        .config()
        .http_status_as_error(false)
        .build()
        .send(body)
        .map_err(|e| format!("{url}: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))?;
    Ok((status, text))
}

/// GET，可带 Bearer，返回 `(状态码, 响应体)`（404 用来判断"没有 Minecraft 档案"）。
pub fn get_status(url: &str, bearer: Option<&str>) -> Result<(u16, String), String> {
    let (_, api_agent) = agent_pair();
    let mut req = api_agent.get(url).header("Accept", "application/json");
    if let Some(token) = bearer {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let resp = req
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))?;
    Ok((status, text))
}

/// 表单字段转义（`application/x-www-form-urlencoded`）。
pub fn form_encode(pairs: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        out.push_str(&pct(k));
        out.push('=');
        out.push_str(&pct(v));
    }
    out
}

fn pct(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let text = get_string(url)?;
    serde_json::from_str(&text).map_err(|e| format!("{url}: JSON 解析失败: {e}"))
}

/// 下载到文件（流式，边读边写，避免几十 MB 的客户端 Jar 全量驻留内存）。
pub fn download_to_file(url: &str, path: &std::path::Path) -> Result<u64, String> {
    use std::io::{Read, Write};
    let (agent, _) = agent_pair();
    let resp = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut body = resp.into_body().into_reader();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("创建目录失败 {dir:?}: {e}"))?;
    }
    let tmp = path.with_extension("part");
    let mut file = std::fs::File::create(&tmp).map_err(|e| format!("创建文件失败 {tmp:?}: {e}"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    let mut throttle = Throttle::new();
    loop {
        let n = body.read(&mut buf).map_err(|e| format!("读取响应失败: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("写入失败 {tmp:?}: {e}"))?;
        total += n as u64;
        throttle.account(n);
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
