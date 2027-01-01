//! HTTP 访问层：单一 ureq Agent（rustls + ring）、镜像源改写、超时与错误归一化。

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::services::progress;

pub static USER_AGENT: &str = "SMCL/0.2 (Minecraft Launcher; +https://github.com/xlhmamc/SMCL)";

/// 代理地址（空 = 不使用）。设置变更时重建连接池。
static PROXY: OnceLock<Mutex<String>> = OnceLock::new();
/// 下载限速（字节/秒，0 = 不限）。
static SPEED_LIMIT: AtomicU64 = AtomicU64::new(0);
/// 单文件分片并行下载的最大连接数（1 = 关闭分片）。
static RANGE_CHUNKS: AtomicUsize = AtomicUsize::new(6);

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

/// 设置单文件分片并行下载的连接数（由「最大并发下载数」同步，上限 16）。
pub fn set_range_chunks(n: usize) {
    RANGE_CHUNKS.store(n.clamp(1, 16), Ordering::Relaxed);
}

pub fn range_chunks() -> usize {
    RANGE_CHUNKS.load(Ordering::Relaxed)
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

/// 带单次总超时的 JSON GET（用于自动探测时快速放弃慢源）。
pub fn get_json_with_timeout(
    url: &str,
    timeout: Duration,
) -> Result<serde_json::Value, String> {
    let (_, api_agent) = agent_pair();
    let resp = api_agent
        .get(url)
        .config()
        .timeout_global(Some(timeout))
        .build()
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let text = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{url}: JSON 解析失败: {e}"))
}

/// 带单次总超时的 JSON POST。
pub fn post_json_with_timeout(
    url: &str,
    body: &str,
    timeout: Duration,
) -> Result<String, String> {
    let (_, api_agent) = agent_pair();
    let resp = api_agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .config()
        .timeout_global(Some(timeout))
        .build()
        .send(body)
        .map_err(|e| format!("{url}: {e}"))?;
    resp.into_body()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))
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

/// 依次尝试候选地址，返回第一个非空响应（图标等小文件用）。
pub fn get_bytes_first(urls: &[String]) -> Result<Vec<u8>, String> {
    let mut last = String::from("无可用下载源");
    for url in urls {
        match get_bytes(url) {
            Ok(data) if !data.is_empty() => return Ok(data),
            Ok(_) => last = format!("{url}: 内容为空"),
            Err(e) => last = e,
        }
    }
    Err(last)
}

// ---------------- 多连接分片下载 ----------------

const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
/// 小于该阈值不做分片（连接建立开销不划算）。
const PARALLEL_MIN_SIZE: u64 = 256 * 1024;
/// 每个分片的最小字节数。
const MIN_CHUNK_SIZE: u64 = 128 * 1024;

/// 解析 `Content-Range: bytes 0-0/12345` 中的总长度。
fn range_total(value: &str) -> Option<u64> {
    let (_, total) = value.rsplit_once('/')?;
    total.trim().parse::<u64>().ok()
}

/// 流式读取响应体并上报字节进度；出错时回退本次已上报的字节。
/// 返回 `(数据, 本次上报字节数)`。
fn read_body_progress(
    reader: impl std::io::Read,
    limit: u64,
) -> Result<(Vec<u8>, u64), String> {
    use std::io::Read;
    let mut reader = reader.take(limit);
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut reported = 0u64;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                out.extend_from_slice(&buf[..n]);
                progress::bytes_add(n as u64);
                reported += n as u64;
            }
            Err(e) => {
                progress::bytes_sub(reported);
                return Err(e.to_string());
            }
        }
    }
    Ok((out, reported))
}

fn header_content_length(resp: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    resp.headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

/// 单连接下载（最多 3 次重试，带空内容与长度检查）。
fn get_bytes_retry(url: &str) -> Result<Vec<u8>, String> {
    let (agent, _) = agent_pair();
    let mut last = format!("{url}: 未知错误");
    for attempt in 0..3 {
        match agent.get(url).call() {
            Ok(resp) => {
                let status = resp.status().as_u16();
                if !(200..300).contains(&status) {
                    last = format!("{url}: HTTP {status}");
                } else {
                    if let Some(len) = header_content_length(&resp) {
                        progress::bytes_set_total(len);
                    }
                    match read_body_progress(
                        resp.into_body().into_reader(),
                        MAX_DOWNLOAD_BYTES + 1,
                    ) {
                        Ok((data, reported)) if !data.is_empty() => {
                            if data.len() as u64 > MAX_DOWNLOAD_BYTES {
                                progress::bytes_sub(reported);
                                last = format!("{url}: 文件过大");
                            } else {
                                return Ok(data);
                            }
                        }
                        Ok((_, reported)) => {
                            progress::bytes_sub(reported);
                            last = format!("{url}: 内容为空");
                        }
                        Err(e) => last = format!("{url}: {e}"),
                    }
                }
            }
            Err(e) => last = format!("{url}: {e}"),
        }
        if attempt < 2 {
            std::thread::sleep(Duration::from_millis(300 * (attempt as u64 + 1)));
        }
    }
    Err(last)
}

/// 探测服务器是否支持 Range 并返回文件总长度；不支持返回 None。
fn probe_range_total(url: &str) -> Option<u64> {
    let (agent, _) = agent_pair();
    let resp = agent
        .get(url)
        .header("Range", "bytes=0-0")
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .ok()?;
    if resp.status().as_u16() != 206 {
        return None;
    }
    let total = resp
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(range_total);
    // 读掉 1 字节响应体以便连接回收
    let _ = resp.into_body().with_config().limit(64).read_to_vec();
    total
}

/// 下载单个分片：必须返回 206 且字节数完全吻合，失败最多重试 3 次。
fn range_chunk(url: &str, start: u64, end: u64) -> Result<Vec<u8>, String> {
    let (agent, _) = agent_pair();
    let want = (end - start + 1) as usize;
    let mut last = format!("{url}: 未知错误");
    for attempt in 0..4 {
        let resp = agent
            .get(url)
            .header("Range", &format!("bytes={start}-{end}"))
            .config()
            .http_status_as_error(false)
            .build()
            .call();
        match resp {
            Ok(resp) => {
                let status = resp.status().as_u16();
                if status == 206 {
                    match read_body_progress(resp.into_body().into_reader(), want as u64 + 1) {
                        Ok((data, _)) if data.len() == want => return Ok(data),
                        Ok((data, reported)) => {
                            progress::bytes_sub(reported);
                            last = format!(
                                "{url}: 分片 {start}-{end} 长度不符（期望 {want}，实际 {}）",
                                data.len()
                            );
                        }
                        Err(e) => last = format!("{url}: {e}"),
                    }
                } else {
                    last = format!("{url}: 分片请求返回 HTTP {status}");
                }
            }
            Err(e) => last = format!("{url}: {e}"),
        }
        if attempt < 3 {
            std::thread::sleep(Duration::from_millis(250 * (attempt as u64 + 1)));
        }
    }
    Err(last)
}

/// 用 Range 把文件拆成多片并行拉取，再按顺序拼接。
fn download_parallel(url: &str, size: u64) -> Result<Vec<u8>, String> {
    let total = match probe_range_total(url) {
        Some(total) if total == size => total,
        Some(total) => {
            return Err(format!(
                "{url}: 服务器报告大小 {total} 与期望 {size} 不符"
            ))
        }
        None => return Err(format!("{url}: 服务器不支持 Range 分片")),
    };
    progress::bytes_set_total(total);
    let chunks = range_chunks().min(((total / MIN_CHUNK_SIZE).max(1)) as usize);
    if chunks <= 1 {
        progress::bytes_reset();
        return get_bytes_retry(url);
    }
    let chunk_size = total.div_ceil(chunks as u64);
    let mut parts: Vec<Result<Vec<u8>, String>> = Vec::new();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for i in 0..chunks {
            let start = i as u64 * chunk_size;
            if start >= total {
                break;
            }
            let end = (start + chunk_size - 1).min(total - 1);
            handles.push(scope.spawn(move || range_chunk(url, start, end)));
        }
        for h in handles {
            parts.push(h.join().unwrap_or_else(|_| Err(format!("{url}: 分片线程异常"))));
        }
    });
    let mut out = Vec::with_capacity(total as usize);
    for part in parts {
        out.extend_from_slice(&part?);
    }
    if out.len() as u64 != total {
        return Err(format!(
            "{url}: 分片总长度不符（期望 {total}，实际 {}）",
            out.len()
        ));
    }
    Ok(out)
}

/// 多候选地址下载到内存：按顺序回退；大文件自动 Range 分片并行，失败退回单连接。
/// `expected_size` 为 0 表示未知大小；`sha1` 非空时校验整文件 SHA1。
pub fn get_bytes_multi(urls: &[String], expected_size: i64, sha1: &str) -> Result<Vec<u8>, String> {
    let mut last = String::from("无可用下载源");
    // 若当前有活动任务，则把当前阶段切到字节模式（保留阶段区间）
    progress::use_bytes(expected_size.max(0) as u64);
    for url in urls {
        progress::bytes_reset();
        let result = (|| -> Result<Vec<u8>, String> {
            let data = if expected_size > 0 && (expected_size as u64) >= PARALLEL_MIN_SIZE {
                match download_parallel(url, expected_size as u64) {
                    Ok(data) => data,
                    Err(e) => {
                        // 分片链路失败时退回单连接再试一次（重置本阶段已上报字节）
                        progress::bytes_reset();
                        get_bytes_retry(url).map_err(|e2| format!("{e} / 单连接: {e2}"))?
                    }
                }
            } else {
                get_bytes_retry(url)?
            };
            if expected_size > 0 && data.len() as i64 != expected_size {
                return Err(format!(
                    "{url}: 大小校验失败（期望 {expected_size}，实际 {}）",
                    data.len()
                ));
            }
            if !sha1.is_empty() && !sha1_hex(&data).eq_ignore_ascii_case(sha1) {
                return Err(format!("{url}: SHA1 校验失败"));
            }
            Ok(data)
        })();
        match result {
            Ok(data) => return Ok(data),
            Err(e) => last = e,
        }
    }
    Err(last)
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
    if let Some(len) = header_content_length(&resp) {
        progress::bytes_set_total(len);
    }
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
        let n = match body.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                progress::bytes_sub(total);
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("读取响应失败: {e}"));
            }
        };
        if n == 0 {
            break;
        }
        if let Err(e) = file.write_all(&buf[..n]) {
            progress::bytes_sub(total);
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("写入失败 {tmp:?}: {e}"));
        }
        total += n as u64;
        progress::bytes_add(n as u64);
        throttle.account(n);
    }
    drop(file);
    if let Err(e) = std::fs::rename(&tmp, path) {
        progress::bytes_sub(total);
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("重命名失败 {tmp:?}: {e}"));
    }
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
