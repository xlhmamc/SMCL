//! Modrinth 接口：搜索、版本列表、依赖解析、本地已装项目识别。

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::services::http;

const API: &str = "https://api.modrinth.com/v2";
const MIRROR_API: &str = "https://mod.mcimirror.top/modrinth/v2";
const MIRROR_FILE: &str = "https://mod.mcimirror.top";
const CDN: &str = "https://cdn.modrinth.com";

/// Modrinth 接口源：自动（官方优先，失败回退 MCIM）
pub const SOURCE_AUTO: i32 = 0;
/// 仅使用官方接口
pub const SOURCE_OFFICIAL: i32 = 1;
/// 镜像优先（MCIM，失败再回退官方）
pub const SOURCE_MIRROR: i32 = 2;

/// 官方接口失败后，在冷却期内自动优先镜像，避免每次请求都先等官方超时。
const FAIL_COOLDOWN_SECS: u64 = 180;
/// 自动模式探测官方接口时的短超时：超过就立即走镜像。
const AUTO_PROBE_TIMEOUT: Duration = Duration::from_millis(4000);

static SOURCE_INDEX: AtomicI32 = AtomicI32::new(SOURCE_AUTO);
static CUSTOM_CDN: OnceLock<Mutex<String>> = OnceLock::new();
static OFFICIAL_FAILED_AT: AtomicU64 = AtomicU64::new(0);
static MIRROR_FAILED_AT: AtomicU64 = AtomicU64::new(0);
static LAST_FALLBACK_LOG: AtomicU64 = AtomicU64::new(0);

/// 应用 Modrinth 源设置（启动时与设置页变更时调用）。
pub fn configure(source_index: i32, custom_cdn_prefix: &str) {
    SOURCE_INDEX.store(source_index, Ordering::Relaxed);
    let slot = CUSTOM_CDN.get_or_init(|| Mutex::new(String::new()));
    if let Ok(mut s) = slot.lock() {
        *s = custom_cdn_prefix.trim().trim_end_matches('/').to_owned();
    }
    // 配置变化时清空失败记忆，立即按新策略重试
    OFFICIAL_FAILED_AT.store(0, Ordering::Relaxed);
    MIRROR_FAILED_AT.store(0, Ordering::Relaxed);
}

pub fn source_index() -> i32 {
    SOURCE_INDEX.load(Ordering::Relaxed)
}

pub fn custom_cdn_prefix() -> String {
    CUSTOM_CDN
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .max(1)
}

fn in_cooldown(stamp: &AtomicU64) -> bool {
    let at = stamp.load(Ordering::Relaxed);
    at != 0 && now_secs().saturating_sub(at) < FAIL_COOLDOWN_SECS
}

fn root_name(root: &str) -> &'static str {
    if root == API { "Modrinth 官方" } else { "MCIM 镜像" }
}

/// 当前策略下的接口根地址顺序。
fn api_roots() -> Vec<&'static str> {
    match SOURCE_INDEX.load(Ordering::Relaxed) {
        SOURCE_OFFICIAL => vec![API],
        SOURCE_MIRROR => vec![MIRROR_API, API],
        _ => {
            if in_cooldown(&OFFICIAL_FAILED_AT) && !in_cooldown(&MIRROR_FAILED_AT) {
                vec![MIRROR_API, API]
            } else {
                vec![API, MIRROR_API]
            }
        }
    }
}

fn mark_result(root: &str, ok: bool) {
    let slot = if root == API {
        &OFFICIAL_FAILED_AT
    } else {
        &MIRROR_FAILED_AT
    };
    if ok {
        slot.store(0, Ordering::Relaxed);
    } else {
        slot.store(now_secs(), Ordering::Relaxed);
    }
}

fn log_fallback(from: &str, to: &str, err: &str) {
    let now = now_secs();
    if now.saturating_sub(LAST_FALLBACK_LOG.load(Ordering::Relaxed)) < 60 {
        return;
    }
    LAST_FALLBACK_LOG.store(now, Ordering::Relaxed);
    crate::services::config::append_service_log(
        "modrinth",
        "WARN",
        &format!(
            "{} 不可用，已切换 {}：{}",
            root_name(from),
            root_name(to),
            err
        ),
    );
}

pub fn api_get(path: &str) -> Result<Value, String> {
    let roots = api_roots();
    let mut errors: Vec<String> = Vec::new();
    for (i, root) in roots.iter().enumerate() {
        let url = format!("{root}{path}");
        let result = if i == 0
            && *root == API
            && SOURCE_INDEX.load(Ordering::Relaxed) == SOURCE_AUTO
        {
            http::get_json_with_timeout(&url, AUTO_PROBE_TIMEOUT)
        } else {
            http::get_json_quick(&url)
        };
        match result {
            Ok(v) => {
                mark_result(root, true);
                if i > 0 {
                    log_fallback(roots[0], root, errors.last().map(String::as_str).unwrap_or(""));
                }
                return Ok(v);
            }
            Err(e) => {
                mark_result(root, false);
                errors.push(e);
            }
        }
    }
    Err(errors.join(" / "))
}

fn api_post(path: &str, body: &str) -> Result<String, String> {
    let roots = api_roots();
    let mut errors: Vec<String> = Vec::new();
    for (i, root) in roots.iter().enumerate() {
        let url = format!("{root}{path}");
        let result = if i == 0
            && *root == API
            && SOURCE_INDEX.load(Ordering::Relaxed) == SOURCE_AUTO
        {
            http::post_json_with_timeout(&url, body, AUTO_PROBE_TIMEOUT)
        } else {
            http::post_json_quick(&url, body)
        };
        match result {
            Ok(text) => {
                mark_result(root, true);
                if i > 0 {
                    log_fallback(roots[0], root, errors.last().map(String::as_str).unwrap_or(""));
                }
                return Ok(text);
            }
            Err(e) => {
                mark_result(root, false);
                errors.push(e);
            }
        }
    }
    Err(errors.join(" / "))
}

/// 把任意 `cdn.modrinth.com` 链接转成候选地址：
/// 自定义加速前缀 → 官方 CDN / MCIM 镜像（按源设置排序）。
pub fn cdn_candidates(url: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if url.is_empty() {
        return out;
    }
    let rest = url.strip_prefix(CDN);
    let custom = custom_cdn_prefix();
    if let Some(rest) = rest {
        if !custom.is_empty() {
            let rewritten = format!("{custom}{rest}");
            if rewritten != url {
                out.push(rewritten);
            }
        }
    }
    let mirror = rest.map(|rest| format!("{MIRROR_FILE}{rest}"));
    // 官方 CDN 优先：MCIM 的文件路径只是 302 回官方 CDN，并无缓存
    if !out.iter().any(|u| u == url) {
        out.push(url.to_owned());
    }
    if let Some(mirror) = mirror {
        if !out.contains(&mirror) {
            out.push(mirror);
        }
    }
    out
}

/// 某个版本的候选下载地址（自定义前缀 → 官方 CDN → MCIM 镜像）。
pub fn version_candidates(version: &ModVersion) -> Vec<String> {
    let mut out = cdn_candidates(&version.download_url);
    if !version.mirror_url.is_empty() && !out.iter().any(|u| u == &version.mirror_url) {
        out.push(version.mirror_url.clone());
    }
    out
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub icon_url: String,
    pub author: String,
    pub downloads: i64,
}

#[derive(Clone, Debug)]
pub struct Dependency {
    pub project_id: String,
    pub version_id: String,
    pub dependency_type: String,
}

#[derive(Clone, Debug)]
pub struct ModVersion {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub version_number: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub download_url: String,
    pub mirror_url: String,
    pub file_name: String,
    pub version_type: String,
    pub date_published: String,
    pub sha1: String,
    pub size: i64,
    pub dependencies: Vec<Dependency>,
}

impl ModVersion {
    pub fn type_rank(&self) -> i32 {
        match self.version_type.as_str() {
            "release" => 0,
            "beta" => 1,
            "alpha" => 2,
            _ => 3,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct VersionGroup {
    pub game_version: String,
    pub versions: Vec<ModVersion>,
}

pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub total: i64,
}

pub fn search(query: &str, mc_version: &str, loader: &str, offset: i32, limit: i32) -> Result<SearchPage, String> {
    search_typed(query, mc_version, loader, offset, limit, 0, "mod")
}

/// `sort`: 0=下载量 1=最近更新（Modrinth index 参数）。
pub fn search_sorted(
    query: &str,
    mc_version: &str,
    loader: &str,
    offset: i32,
    limit: i32,
    sort: usize,
) -> Result<SearchPage, String> {
    search_typed(query, mc_version, loader, offset, limit, sort, "mod")
}

/// 带资源类型（mod / resourcepack / shader）的搜索。
#[allow(clippy::too_many_arguments)]
pub fn search_typed(
    query: &str,
    mc_version: &str,
    loader: &str,
    offset: i32,
    limit: i32,
    sort: usize,
    project_type: &str,
) -> Result<SearchPage, String> {
    // Modrinth facets 是「多个 AND 组」的数组：每组是字符串数组（组内为 OR）
    let mut groups: Vec<String> = vec![format!("[\"project_type:{project_type}\"]")];
    if !mc_version.is_empty() {
        groups.push(format!("[\"versions:{mc_version}\"]"));
    }
    if matches!(project_type, "mod") && !loader.is_empty() && !loader.eq_ignore_ascii_case("vanilla")
    {
        groups.push(format!("[\"categories:{}\"]", loader.to_lowercase()));
    }
    let facets = format!("[{}]", groups.join(","));
    let index = if sort == 1 { "updated" } else { "downloads" };
    let query_part = format!(
        "search?query={}&facets={}&limit={limit}&offset={offset}&index={index}",
        urlencode(query),
        urlencode(&facets)
    );
    // 官方 / MCIM 双源回退（含失败冷却记忆）
    let v = api_get(&format!("/{query_part}"))?;
    let total = v.get("total_hits").and_then(|x| x.as_i64()).unwrap_or(0);
    let mut hits = Vec::new();
    if let Some(list) = v.get("hits").and_then(|x| x.as_array()) {
        for h in list {
            hits.push(SearchHit {
                project_id: str_of(h, "project_id"),
                title: str_of(h, "title"),
                description: str_of(h, "description"),
                icon_url: str_of(h, "icon_url"),
                author: str_of(h, "author"),
                downloads: h.get("downloads").and_then(|x| x.as_i64()).unwrap_or(0),
            });
        }
    }
    Ok(SearchPage { hits, total })
}

fn str_of(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_owned()
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn parse_version(item: &Value, project_id: &str) -> Option<ModVersion> {
    let id = str_of(item, "id");
    let pid = {
        let p = str_of(item, "project_id");
        if p.is_empty() { project_id.to_owned() } else { p }
    };
    if id.is_empty() {
        return None;
    }
    let mut game_versions = Vec::new();
    if let Some(list) = item.get("game_versions").and_then(|x| x.as_array()) {
        for v in list {
            if let Some(s) = v.as_str() {
                game_versions.push(s.to_owned());
            }
        }
    }
    let mut loaders = Vec::new();
    if let Some(list) = item.get("loaders").and_then(|x| x.as_array()) {
        for v in list {
            if let Some(s) = v.as_str() {
                loaders.push(s.to_owned());
            }
        }
    }

    let mut download_url = String::new();
    let mut file_name = String::new();
    let mut sha1 = String::new();
    let mut size = 0i64;
    if let Some(files) = item.get("files").and_then(|x| x.as_array()) {
        let mut chosen: Option<&Value> = None;
        for f in files {
            if f.get("primary").and_then(|p| p.as_bool()).unwrap_or(false) {
                chosen = Some(f);
                break;
            }
            if chosen.is_none() {
                chosen = Some(f);
            }
        }
        if let Some(f) = chosen {
            download_url = str_of(f, "url");
            file_name = str_of(f, "filename");
            size = f.get("size").and_then(|x| x.as_i64()).unwrap_or(0);
            if let Some(h) = f.get("hashes") {
                sha1 = str_of(h, "sha1");
            }
        }
    }
    if download_url.is_empty() || file_name.is_empty() {
        return None;
    }
    let mirror_url = if pid.is_empty() {
        String::new()
    } else {
        format!(
            "{MIRROR_FILE}/data/{}/versions/{}/{}",
            urlencode(&pid),
            urlencode(&id),
            urlencode(&file_name)
        )
    };

    let mut dependencies = Vec::new();
    if let Some(deps) = item.get("dependencies").and_then(|x| x.as_array()) {
        for d in deps {
            dependencies.push(Dependency {
                project_id: str_of(d, "project_id"),
                version_id: str_of(d, "version_id"),
                dependency_type: str_of(d, "dependency_type"),
            });
        }
    }

    Some(ModVersion {
        id,
        project_id: pid,
        name: str_of(item, "name"),
        version_number: str_of(item, "version_number"),
        game_versions,
        loaders,
        download_url,
        mirror_url,
        file_name,
        version_type: {
            let t = str_of(item, "version_type");
            if t.is_empty() { "release".to_owned() } else { t }
        },
        date_published: str_of(item, "date_published"),
        sha1,
        size,
        dependencies,
    })
}

/// 项目全部版本（用于详情页分组）。
pub fn project_versions(project_id: &str) -> Result<Vec<ModVersion>, String> {
    let v = api_get(&format!("/project/{}/version", urlencode(project_id)))?;
    let mut out = Vec::new();
    if let Some(list) = v.as_array() {
        for item in list {
            if let Some(p) = parse_version(item, project_id) {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// 按游戏版本分组；当前实例所在分组默认展开。
pub fn grouped_versions(project_id: &str, current_mc: &str) -> Vec<VersionGroup> {
    let Ok(versions) = project_versions(project_id) else {
        return Vec::new();
    };
    let mut groups: Vec<VersionGroup> = Vec::new();
    for v in &versions {
        for gv in &v.game_versions {
            match groups.iter_mut().find(|g| &g.game_version == gv) {
                Some(g) => g.versions.push(v.clone()),
                None => groups.push(VersionGroup {
                    game_version: gv.clone(),
                    versions: vec![v.clone()],
                }),
            }
        }
    }
    for g in &mut groups {
        g.versions.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    }
    groups.sort_by(|a, b| compare_mc(&b.game_version, &a.game_version));
    let _ = current_mc;
    groups
}

fn mc_key(v: &str) -> Vec<i64> {
    v.split('.')
        .map(|p| p.parse::<i64>().unwrap_or(0))
        .collect()
}

fn compare_mc(a: &str, b: &str) -> std::cmp::Ordering {
    let (ka, kb) = (mc_key(a), mc_key(b));
    let n = ka.len().max(kb.len());
    for i in 0..n {
        let x = *ka.get(i).unwrap_or(&0);
        let y = *kb.get(i).unwrap_or(&0);
        if x != y {
            return x.cmp(&y);
        }
    }
    a.cmp(b)
}

/// 指定项目在指定游戏版本/加载器下的候选版本（按类型 + 发布时间排序）。
pub fn compatible_versions(
    project_id: &str,
    mc_version: &str,
    loader: &str,
) -> Result<Vec<ModVersion>, String> {
    let path = format!(
        "/project/{}/version?game_versions={}&loaders={}",
        urlencode(project_id),
        urlencode(&format!("[\"{mc_version}\"]")),
        urlencode(&format!("[\"{loader}\"]"))
    );
    let v = api_get(&path)?;
    let mut versions = Vec::new();
    if let Some(list) = v.as_array() {
        for item in list {
            if let Some(p) = parse_version(item, project_id) {
                versions.push(p);
            }
        }
    }
    versions.retain(|v| {
        v.game_versions.iter().any(|g| g == mc_version)
            && v.loaders.iter().any(|l| l.eq_ignore_ascii_case(loader))
    });
    versions.sort_by(|a, b| {
        a.type_rank()
            .cmp(&b.type_rank())
            .then_with(|| b.date_published.cmp(&a.date_published))
    });
    Ok(versions)
}

pub fn version_by_id(version_id: &str) -> Result<Option<ModVersion>, String> {
    let v = api_get(&format!("/version/{}", urlencode(version_id)))?;
    Ok(parse_version(&v, ""))
}

pub fn project_icon_url(project_id: &str) -> Option<String> {
    let v = api_get(&format!("/project/{}", urlencode(project_id))).ok()?;
    let url = str_of(&v, "icon_url");
    if url.is_empty() { None } else { Some(url) }
}

/// 批量按 SHA1 反查版本信息（`version_files` 接口，官方 / MCIM 双源）。
pub fn version_files(hashes: &[String]) -> Result<Value, String> {
    if hashes.is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    let body = serde_json::json!({ "hashes": hashes, "algorithm": "sha1" });
    let text = serde_json::to_string(&body).map_err(|e| e.to_string())?;
    let resp = api_post("/version_files", &text)?;
    serde_json::from_str::<Value>(&resp).map_err(|e| format!("version_files 响应解析失败: {e}"))
}

/// 通过 SHA1 列表解析已安装模组的 project_id（用于避免重复下载前置模组）。
pub fn local_project_ids(mods_dir: &Path, hashes: &[String]) -> HashSet<String> {
    let mut out = HashSet::new();
    let Ok(v) = version_files(hashes) else {
        return out;
    };
    if let Some(map) = v.as_object() {
        for (_hash, info) in map {
            let pid = str_of(info, "project_id");
            if !pid.is_empty() {
                out.insert(pid);
            }
        }
    }
    let _ = mods_dir;
    out
}

/// 通过 SHA1 列表拿到 project_id（用于本地模组图标）。
pub fn projects_for_hashes(hashes: &[String]) -> Vec<(String, String)> {
    // (sha1, project_id)
    let mut out = Vec::new();
    let Ok(v) = version_files(hashes) else {
        return out;
    };
    if let Some(map) = v.as_object() {
        for (hash, info) in map {
            let pid = str_of(info, "project_id");
            if !pid.is_empty() {
                out.push((hash.clone(), pid));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cdn_candidates_rewrite_and_fallback_order() {
        configure(SOURCE_AUTO, "https://proxy.example/");
        let c = cdn_candidates("https://cdn.modrinth.com/data/AANobbMI/versions/x/a.jar");
        assert_eq!(
            c,
            vec![
                "https://proxy.example/data/AANobbMI/versions/x/a.jar".to_owned(),
                "https://cdn.modrinth.com/data/AANobbMI/versions/x/a.jar".to_owned(),
                "https://mod.mcimirror.top/data/AANobbMI/versions/x/a.jar".to_owned(),
            ]
        );
        // 非 Modrinth 地址不重写
        let other = cdn_candidates("https://example.com/a.jar");
        assert_eq!(other.len(), 1);
        // 清空前缀后回到 官方 → MCIM
        configure(SOURCE_MIRROR, "");
        let c = cdn_candidates("https://cdn.modrinth.com/data/A/b.jar");
        assert_eq!(
            c,
            vec![
                "https://cdn.modrinth.com/data/A/b.jar".to_owned(),
                "https://mod.mcimirror.top/data/A/b.jar".to_owned(),
            ]
        );
        configure(SOURCE_AUTO, "");
    }
}
