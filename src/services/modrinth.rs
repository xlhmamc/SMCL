//! Modrinth 接口：搜索、版本列表、依赖解析、本地已装项目识别。

use std::collections::HashSet;
use std::path::Path;

use serde_json::Value;

use crate::services::http;

const API: &str = "https://api.modrinth.com/v2";
const MIRROR_API: &str = "https://mod.mcimirror.top/modrinth/v2";
const MIRROR_FILE: &str = "https://mod.mcimirror.top";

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
    let facets = match project_type {
        "resourcepack" | "shader" => {
            format!("[[\"project_type:{project_type}\"],[\"versions:{mc_version}\"]]")
        }
        _ => {
            if loader.eq_ignore_ascii_case("vanilla") {
                format!("[[\"project_type:mod\"],[\"versions:{mc_version}\"]]")
            } else {
                format!(
                    "[[\"project_type:mod\"],[\"versions:{mc_version}\"],[\"categories:{}\"]]",
                    loader.to_lowercase()
                )
            }
        }
    };
    let index = if sort == 1 { "updated" } else { "downloads" };
    let query_part = format!(
        "search?query={}&facets={}&limit={limit}&offset={offset}&index={index}",
        urlencode(query),
        urlencode(&facets)
    );
    // 官方 API 在部分网络下会连接超时：重试一次后回退 MCIM 镜像
    let mut v = None;
    let mut last = String::new();
    for root in [API, MIRROR_API] {
        let url = format!("{root}/{query_part}");
        for attempt in 0..2 {
            match http::get_json_quick(&url) {
                Ok(value) => {
                    v = Some(value);
                    break;
                }
                Err(e) => {
                    last = e;
                    if attempt == 0 {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                }
            }
        }
        if v.is_some() {
            break;
        }
    }
    let v = v.ok_or(last)?;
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
    let url = format!("{API}/project/{project_id}/version");
    let v = http::get_json(&url)?;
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
    let url = format!(
        "{API}/project/{project_id}/version?game_versions={}&loaders={}",
        urlencode(&format!("[\"{mc_version}\"]")),
        urlencode(&format!("[\"{loader}\"]"))
    );
    let mut versions = match http::get_json(&url) {
        Ok(v) => {
            let mut out = Vec::new();
            if let Some(list) = v.as_array() {
                for item in list {
                    if let Some(p) = parse_version(item, project_id) {
                        out.push(p);
                    }
                }
            }
            out
        }
        Err(e) => {
            // 官方 API 失败时回退镜像
            let mirror = format!(
                "{MIRROR_API}/project/{project_id}/version?game_versions={}&loaders={}",
                urlencode(&format!("[\"{mc_version}\"]")),
                urlencode(&format!("[\"{loader}\"]"))
            );
            let v = http::get_json(&mirror).map_err(|e2| format!("{e} / 镜像: {e2}"))?;
            let mut out = Vec::new();
            if let Some(list) = v.as_array() {
                for item in list {
                    if let Some(p) = parse_version(item, project_id) {
                        out.push(p);
                    }
                }
            }
            out
        }
    };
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
    let url = format!("{API}/version/{version_id}");
    match http::get_json(&url) {
        Ok(v) => Ok(parse_version(&v, "")),
        Err(_) => Ok(None),
    }
}

pub fn project_icon_url(project_id: &str) -> Option<String> {
    let v = http::get_json(&format!("{API}/project/{project_id}")).ok()?;
    let url = str_of(&v, "icon_url");
    if url.is_empty() { None } else { Some(url) }
}

/// 通过 SHA1 列表解析已安装模组的 project_id（用于避免重复下载前置模组）。
pub fn local_project_ids(mods_dir: &Path, hashes: &[String]) -> HashSet<String> {
    let mut out = HashSet::new();
    if hashes.is_empty() {
        return out;
    }
    let body = serde_json::json!({ "hashes": hashes, "algorithm": "sha1" });
    let Ok(text) = serde_json::to_string(&body) else {
        return out;
    };
    let Ok(resp) = http::post_json_quick(&format!("{API}/version_files"), &text) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<Value>(&resp) else {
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
    if hashes.is_empty() {
        return out;
    }
    let body = serde_json::json!({ "hashes": hashes, "algorithm": "sha1" });
    let Ok(text) = serde_json::to_string(&body) else {
        return out;
    };
    let Ok(resp) = http::post_json(&format!("{API}/version_files"), &text) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<Value>(&resp) else {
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
