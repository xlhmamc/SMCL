//! 原版安装与并发下载：版本清单、依赖库、资源索引、native 分类包。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::services::http;
use crate::services::log::LogLevel;
use crate::services::progress;
use crate::services::version;

pub type ProgressFn = Arc<dyn Fn(usize, usize, &str) + Send + Sync>;
pub type LogFn = Arc<dyn Fn(&str, LogLevel) + Send + Sync>;

#[derive(Clone, Debug)]
pub struct ManifestItem {
    pub id: String,
    pub kind: String,
    pub url: String,
    pub release_time: String,
}

pub fn fetch_manifest(source: i32) -> Result<Vec<ManifestItem>, String> {
    // 镜像偶发断连：先按配置源重试，再回退官方源
    let primary = http::manifest_url(source);
    let mut candidates = vec![primary];
    if source != http::SOURCE_OFFICIAL {
        candidates.push(http::manifest_url(http::SOURCE_OFFICIAL));
    }
    let mut last = String::from("未知错误");
    let mut v = None;
    for (attempt, url) in candidates.iter().enumerate() {
        for retry in 0..2 {
            match http::get_json(url) {
                Ok(value) => {
                    v = Some(value);
                    break;
                }
                Err(e) => {
                    last = format!("{url}: {e}");
                    if retry == 0 {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                    }
                }
            }
        }
        if v.is_some() {
            break;
        }
        if attempt == 0 {
            (dl_log_fallback)("版本清单镜像不可用，回退官方源");
        }
    }
    let v = v.ok_or(last)?;
    let mut out = Vec::new();
    if let Some(list) = v.get("versions").and_then(|x| x.as_array()) {
        for item in list {
            let id = item.get("id").and_then(|x| x.as_str()).unwrap_or("");
            let kind = item.get("type").and_then(|x| x.as_str()).unwrap_or("");
            let url = item.get("url").and_then(|x| x.as_str()).unwrap_or("");
            let time = item
                .get("releaseTime")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            if id.is_empty() || url.is_empty() {
                continue;
            }
            out.push(ManifestItem {
                id: id.to_owned(),
                kind: kind.to_owned(),
                url: url.to_owned(),
                release_time: time.to_owned(),
            });
        }
    }
    Ok(out)
}

#[derive(Clone)]
pub struct DownloadItem {
    pub url: String,
    pub path: PathBuf,
    pub sha1: String,
    /// 文件大小（字节，0 = 未知）；已知时可让进度条按字节平滑推进
    pub size: i64,
}

pub struct Downloader {
    pub source: i32,
    pub threads: usize,
    pub cancel: Arc<AtomicBool>,
    pub progress: ProgressFn,
    pub log: LogFn,
}

impl Downloader {
    pub fn new(
        source: i32,
        threads: usize,
        cancel: Arc<AtomicBool>,
        progress: ProgressFn,
        log: LogFn,
    ) -> Self {
        Self {
            source,
            threads,
            cancel,
            progress,
            log,
        }
    }

    /// 下载单个文件：已存在且 SHA1 匹配则跳过。返回是否真的写入。
    pub fn fetch(&self, item: &DownloadItem) -> Result<bool, String> {
        fetch_one(self.source, item)
    }

    /// 多线程下载，返回失败项描述。
    pub fn fetch_all(&self, items: Vec<DownloadItem>) -> Vec<String> {
        let total = items.len();
        if total == 0 {
            return Vec::new();
        }
        // 所有条目都有大小信息时，把当前阶段升级为字节进度
        let all_sized = items.iter().all(|i| i.size > 0);
        let total_size: u64 = items.iter().map(|i| i.size.max(0) as u64).sum();
        if all_sized {
            progress::use_bytes(total_size);
        }
        let queue = Arc::new(Mutex::new(items));
        let cursor = Arc::new(AtomicUsize::new(0));
        let done = Arc::new(AtomicUsize::new(0));
        let failures: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let workers = self.threads.clamp(1, 64).min(total);

        (self.progress)(0, total, "准备下载...");

        let mut handles = Vec::new();
        for _ in 0..workers {
            let queue = queue.clone();
            let cursor = cursor.clone();
            let done = done.clone();
            let failures = failures.clone();
            let cancel = self.cancel.clone();
            let progress = self.progress.clone();
            let log = self.log.clone();
            let source = self.source;

            handles.push(std::thread::spawn(move || {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let idx = {
                        let q = queue.lock().unwrap();
                        if cursor.load(Ordering::Relaxed) >= q.len() {
                            break;
                        }
                        let i = cursor.fetch_add(1, Ordering::Relaxed);
                        if i >= q.len() {
                            break;
                        }
                        (q[i].clone(), i)
                    };
                    let (item, _) = idx;
                    let name = item
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    crate::services::progress::set_detail(&name);

                    let result = fetch_one(source, &item);

                    match result {
                        Ok(fresh) => {
                            let c = done.fetch_add(1, Ordering::Relaxed) + 1;
                            if all_sized {
                                if !fresh {
                                    // 已存在的文件不经过下载函数，手动计入已完成字节
                                    crate::services::progress::bytes_add(item.size.max(0) as u64);
                                }
                            } else {
                                crate::services::progress::count_set(c, total, &name);
                            }
                            if fresh {
                                progress(c, total, &name);
                            } else {
                                progress(c, total, &format!("{name}（已存在）"));
                            }
                        }
                        Err(e) => {
                            log(&format!("下载失败 {name}: {e}"), LogLevel::Warn);
                            failures.lock().unwrap().push(e);
                            let c = done.fetch_add(1, Ordering::Relaxed) + 1;
                            if all_sized {
                                // 失败项也计入总量，避免进度永远停在 99%
                                crate::services::progress::bytes_add(item.size.max(0) as u64);
                            } else {
                                crate::services::progress::count_set(c, total, &name);
                            }
                            progress(c, total, &name);
                        }
                    }
                }
            }));
        }
        for h in handles {
            let _ = h.join();
        }
        let out = failures.lock().unwrap().clone();
        out
    }
}

fn fetch_one(source: i32, item: &DownloadItem) -> Result<bool, String> {
    if item.path.is_file() && http::sha1_matches(&item.path, &item.sha1) {
        return Ok(false);
    }
    let url = if item.url.starts_with("https://bmclapi2.bangbang93.com")
        || item.url.starts_with("https://download.mcbbs.net")
    {
        item.url.clone()
    } else {
        http::mirror(&item.url, source)
    };
    // 镜像偶发断连：每个文件最多重试 3 次（含一次回退到官方源）
    let mut candidates: Vec<String> = Vec::new();
    if item.url.contains("cdn.modrinth.com") {
        // Modrinth 内容文件：自定义加速前缀 → 官方 CDN → MCIM 镜像
        candidates.extend(crate::services::modrinth::cdn_candidates(&item.url));
    }
    if !candidates.iter().any(|u| u == &url) {
        candidates.push(url.clone());
    }
    if url != item.url && !candidates.iter().any(|u| u == &item.url) {
        candidates.push(item.url.clone());
    }
    let mut last = String::from("未知错误");
    for attempt in 0..3 {
        let target = &candidates[attempt.min(candidates.len() - 1)];
        match http::download_to_file(target, &item.path) {
            Ok(_) => {
                if !item.sha1.is_empty() && !http::sha1_matches(&item.path, &item.sha1) {
                    let _ = std::fs::remove_file(&item.path);
                    progress::bytes_sub(item.size.max(0) as u64);
                    last = format!("SHA1 校验失败：{}", item.path.display());
                    continue;
                }
                return Ok(true);
            }
            Err(e) => {
                last = e;
                std::thread::sleep(std::time::Duration::from_millis(220 * (attempt as u64 + 1)));
            }
        }
    }
    Err(last)
}

fn dl_log_fallback(message: &str) {
    crate::services::config::append_service_log("download.manifest", "WARN", message);
}

fn download_item_for(url: &str, path: PathBuf, sha1: &str, size: i64) -> DownloadItem {
    DownloadItem {
        url: url.to_owned(),
        path,
        sha1: sha1.to_owned(),
        size,
    }
}

/// 安装原版：版本 JSON → 客户端 Jar → 依赖库 → native 分类包 → 资源索引。
pub fn install_version(
    minecraft_root: &Path,
    version_id: &str,
    json_url: &str,
    dl: &Downloader,
) -> Result<(), String> {
    let versions_dir = minecraft_root.join("versions").join(version_id);
    let natives_dir = versions_dir.join("natives");
    let libraries_root = minecraft_root.join("libraries");
    std::fs::create_dir_all(&versions_dir).map_err(|e| format!("创建版本目录失败: {e}"))?;
    std::fs::create_dir_all(&natives_dir).map_err(|e| format!("创建 natives 失败: {e}"))?;

    (dl.log)(
        &format!("开始安装原版 {version_id}: {json_url}"),
        LogLevel::Info,
    );

    let (stage_start, stage_end) = progress::current_range();
    let stage_span = (stage_end - stage_start).max(0.0);
    let info_end = stage_start + stage_span * 0.03;
    let lib_end = stage_start + stage_span * 0.72;
    let asset_end = stage_start + stage_span * 0.98;
    progress::stage(stage_start, info_end, "获取版本信息");

    let json_url_r = http::mirror(json_url, dl.source);
    let body = http::get_string(&json_url_r)?;
    let json_path = versions_dir.join(format!("{version_id}.json"));
    std::fs::write(&json_path, &body).map_err(|e| format!("写入版本 JSON 失败: {e}"))?;
    let root: Value = serde_json::from_str(&body).map_err(|e| format!("版本 JSON 解析失败: {e}"))?;

    let mut items: Vec<DownloadItem> = Vec::new();
    let mut native_jars: Vec<PathBuf> = Vec::new();

    if let Some(client) = root.get("downloads").and_then(|d| d.get("client")) {
        let url = client.get("url").and_then(|u| u.as_str()).unwrap_or("");
        let sha1 = client.get("sha1").and_then(|u| u.as_str()).unwrap_or("");
        let size = client.get("size").and_then(|s| s.as_i64()).unwrap_or(0);
        if !url.is_empty() {
            items.push(download_item_for(
                url,
                versions_dir.join(format!("{version_id}.jar")),
                sha1,
                size,
            ));
        }
    }

    let os = http::os_key();
    let arch = http::arch_bits();

    if let Some(libs) = root.get("libraries").and_then(|l| l.as_array()) {
        for lib in libs {
            if let Some(rules) = lib.get("rules") {
                if !version::rules_allow(rules) {
                    continue;
                }
            }
            let name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");

            if let Some(art) = lib.get("downloads").and_then(|d| d.get("artifact")) {
                let path = art.get("path").and_then(|p| p.as_str()).unwrap_or("");
                let url = art.get("url").and_then(|u| u.as_str()).unwrap_or("");
                let sha1 = art.get("sha1").and_then(|u| u.as_str()).unwrap_or("");
                let size = art.get("size").and_then(|s| s.as_i64()).unwrap_or(0);
                if !path.is_empty() && !url.is_empty() {
                    let dest = libraries_root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
                    let is_native = path.contains("natives") || name.contains("natives-");
                    if is_native {
                        // 只取当前平台的 native
                        if name.contains("natives-") && !path.contains(&format!("natives-{os}")) {
                            continue;
                        }
                        if !native_jars.contains(&dest) {
                            native_jars.push(dest.clone());
                        }
                    }
                    items.push(download_item_for(url, dest, sha1, size));
                }
            }

            if let Some(natives_obj) = lib.get("natives") {
                if let Some(tpl) = natives_obj.get(os).and_then(|v| v.as_str()) {
                    let classifier = tpl.replace("${arch}", arch);
                    if let Some(obj) = lib
                        .get("downloads")
                        .and_then(|d| d.get("classifiers"))
                        .and_then(|c| c.get(&classifier))
                    {
                        let path = obj.get("path").and_then(|p| p.as_str()).unwrap_or("");
                        let url = obj.get("url").and_then(|u| u.as_str()).unwrap_or("");
                        let sha1 = obj.get("sha1").and_then(|u| u.as_str()).unwrap_or("");
                        let size = obj.get("size").and_then(|s| s.as_i64()).unwrap_or(0);
                        if !path.is_empty() && !url.is_empty() {
                            let dest =
                                libraries_root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
                            if !native_jars.contains(&dest) {
                                native_jars.push(dest.clone());
                            }
                            items.push(download_item_for(url, dest, sha1, size));
                        }
                    }
                }
            }
        }
    }

    (dl.log)(
        &format!(
            "下载队列：{} 个依赖文件，{} 个原生库",
            items.len(),
            native_jars.len()
        ),
        LogLevel::Info,
    );
    progress::stage_counts(info_end, lib_end, "下载游戏依赖库", items.len());
    let failures = dl.fetch_all(items);
    if !failures.is_empty() {
        (dl.log)(
            &format!("{} 个文件下载失败，示例：{}", failures.len(), failures[0]),
            LogLevel::Error,
        );
    }

    let client_jar = versions_dir.join(format!("{version_id}.jar"));
    if !client_jar.is_file() {
        return Err(format!(
            "客户端 Jar 缺失：{}（请检查网络或更换下载源）",
            client_jar.display()
        ));
    }

    // 资源索引 + objects
    if let Some(index) = root.get("assetIndex") {
        let index_id = index.get("id").and_then(|x| x.as_str()).unwrap_or("legacy");
        let index_url = index.get("url").and_then(|x| x.as_str()).unwrap_or("");
        if !index_url.is_empty() {
            let index_dir = minecraft_root.join("assets").join("indexes");
            std::fs::create_dir_all(&index_dir)
                .map_err(|e| format!("创建资源索引目录失败: {e}"))?;
            progress::stage(lib_end, lib_end + (asset_end - lib_end) * 0.05, "获取资源索引");
            let text = http::get_string(&http::mirror(index_url, dl.source))?;
            std::fs::write(index_dir.join(format!("{index_id}.json")), &text)
                .map_err(|e| format!("写入资源索引失败: {e}"))?;

            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                let mut assets: Vec<DownloadItem> = Vec::new();
                if let Some(objects) = v.get("objects").and_then(|o| o.as_object()) {
                    let base = http::asset_base(dl.source);
                    for (_key, obj) in objects {
                        let hash = obj.get("hash").and_then(|h| h.as_str()).unwrap_or("");
                        if hash.len() < 2 {
                            continue;
                        }
                        let sub = &hash[0..2];
                        assets.push(DownloadItem {
                            url: format!("{base}/{sub}/{hash}"),
                            path: minecraft_root
                                .join("assets")
                                .join("objects")
                                .join(sub)
                                .join(hash),
                            sha1: hash.to_owned(),
                            size: obj.get("size").and_then(|s| s.as_i64()).unwrap_or(0),
                        });
                    }
                }
                (dl.log)(
                    &format!("资源对象 {} 个，开始批量下载", assets.len()),
                    LogLevel::Info,
                );
                progress::stage_counts(
                    lib_end + (asset_end - lib_end) * 0.05,
                    asset_end,
                    "下载资源文件",
                    assets.len(),
                );
                let failures = dl.fetch_all(assets);
                if !failures.is_empty() {
                    (dl.log)(
                        &format!(
                            "{} 个资源文件下载失败（游戏内可能出现缺失贴图）",
                            failures.len()
                        ),
                        LogLevel::Warn,
                    );
                }
            }
        }
    }

    // 解压 natives
    progress::stage_counts(asset_end, stage_end, "解压原生库", native_jars.len());
    let mut count = 0;
    for (i, jar) in native_jars.iter().enumerate() {
        if jar.is_file() {
            count += version::extract_natives(jar, &natives_dir);
        }
        let name = jar
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        progress::count_set(i + 1, native_jars.len(), &name);
    }
    (dl.log)(
        &format!("原生库解压完成：{count} 个文件"),
        LogLevel::Info,
    );
    Ok(())
}

#[derive(Clone, Debug)]
pub struct LoaderVersion {
    pub version: String,
    pub build: i64,
    /// 镜像给出的安装器直链（NeoForge 列表接口会返回）
    pub installer: Option<String>,
}

pub fn fetch_fabric_loader_versions(mc_version: &str) -> Result<Vec<String>, String> {
    let url = format!("https://meta.fabricmc.net/v2/versions/loader/{mc_version}");
    let v = http::get_json(&url)?;
    let mut out = Vec::new();
    if let Some(list) = v.as_array() {
        for item in list {
            if let Some(ver) = item
                .get("loader")
                .and_then(|l| l.get("version"))
                .and_then(|v| v.as_str())
            {
                out.push(ver.to_owned());
            }
        }
    }
    Ok(out)
}

/// Quilt Loader 版本号比较：核心版本按数字比较，同核心时正式版 > 预发布版。
fn quilt_version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| -> (Vec<i64>, Option<Vec<i64>>) {
        match s.split_once('-') {
            Some((core, pre)) => (parse_versions(core), Some(parse_versions(pre))),
            None => (parse_versions(s), None),
        }
    };
    let cmp_nums = |x: &[i64], y: &[i64]| -> std::cmp::Ordering {
        for i in 0..x.len().max(y.len()) {
            let a = *x.get(i).unwrap_or(&0);
            let b = *y.get(i).unwrap_or(&0);
            if a != b {
                return a.cmp(&b);
            }
        }
        std::cmp::Ordering::Equal
    };
    let (ac, ap) = split(a);
    let (bc, bp) = split(b);
    match cmp_nums(&ac, &bc) {
        std::cmp::Ordering::Equal => match (ap, bp) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(x), Some(y)) => cmp_nums(&x, &y),
        },
        other => other,
    }
}

/// Quilt Loader 版本列表（来自 meta.quiltmc.org v3，按版本号从新到旧）。
pub fn fetch_quilt_loader_versions(mc_version: &str) -> Result<Vec<String>, String> {
    let url = format!("https://meta.quiltmc.org/v3/versions/loader/{mc_version}");
    let v = http::get_json(&url)?;
    let mut out: Vec<String> = Vec::new();
    if let Some(list) = v.as_array() {
        for item in list {
            if let Some(ver) = item
                .get("loader")
                .and_then(|l| l.get("version"))
                .and_then(|v| v.as_str())
            {
                if !out.iter().any(|x| x == ver) {
                    out.push(ver.to_owned());
                }
            }
        }
    }
    out.sort_by(|a, b| quilt_version_cmp(b, a));
    Ok(out)
}

pub fn fetch_forge_loader_versions(mc_version: &str) -> Result<Vec<LoaderVersion>, String> {
    let url = format!("https://bmclapi2.bangbang93.com/forge/minecraft/{mc_version}");
    let v = http::get_json(&url)?;
    let mut out = Vec::new();
    if let Some(list) = v.as_array() {
        for item in list {
            let Some(ver) = item.get("version").and_then(|x| x.as_str()) else {
                continue;
            };
            let build = item.get("build").and_then(|x| x.as_i64()).unwrap_or(0);
            out.push(LoaderVersion {
                version: ver.to_owned(),
                build,
                installer: None,
            });
        }
    }
    out.sort_by(|a, b| b.build.cmp(&a.build));
    Ok(out)
}

fn neoforge_prefix(mc_version: &str) -> Option<String> {
    // Modern NeoForge 版本号与 MC 版本对应：1.21.1 → 21.1.，1.20.6 → 20.6.，1.21 → 21.0.
    let mut it = mc_version.split('.');
    let major = it.next().unwrap_or("");
    if major != "1" {
        return None;
    }
    let minor = it.next()?.parse::<u32>().ok()?;
    let patch = it.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    Some(format!("{minor}.{patch}."))
}

fn parse_versions(s: &str) -> Vec<i64> {
    s.trim_start_matches(|c: char| !c.is_ascii_digit())
        .split(['.', '-', '+'])
        .filter_map(|p| p.parse::<i64>().ok())
        .collect()
}

fn version_greater(a: &str, b: &str) -> bool {
    let (va, vb) = (parse_versions(a), parse_versions(b));
    for i in 0..va.len().max(vb.len()) {
        let x = *va.get(i).unwrap_or(&0);
        let y = *vb.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// NeoForge 版本列表：优先 BMCLAPI 接口（带安装器直链），失败时回退官方 maven metadata。
pub fn fetch_neoforge_loader_versions(mc_version: &str) -> Result<Vec<LoaderVersion>, String> {
    let mut out: Vec<LoaderVersion> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    // 1) BMCLAPI 列表：https://bmclapi2.bangbang93.com/neoforge/list/{mc}
    let list_url = format!("https://bmclapi2.bangbang93.com/neoforge/list/{mc_version}");
    match http::get_json_quick(&list_url) {
        Ok(v) => {
            if let Some(list) = v.as_array() {
                for item in list {
                    let Some(ver) = item.get("version").and_then(|x| x.as_str()) else {
                        continue;
                    };
                    let installer = item
                        .get("installerPath")
                        .and_then(|x| x.as_str())
                        .map(|p| format!("https://bmclapi2.bangbang93.com{p}"));
                    out.push(LoaderVersion {
                        version: ver.to_owned(),
                        build: 0,
                        installer,
                    });
                }
            }
        }
        Err(e) => errors.push(format!("BMCLAPI: {e}")),
    }

    // 2) 官方 maven metadata 回退
    if out.is_empty() {
        let (meta_url, legacy) = if mc_version == "1.20.1" {
            (
                "https://maven.neoforged.net/releases/net/neoforged/forge/maven-metadata.xml"
                    .to_owned(),
                true,
            )
        } else {
            (
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml"
                    .to_owned(),
                false,
            )
        };
        match http::get_string(&meta_url) {
            Ok(xml) => {
                let prefix = neoforge_prefix(mc_version);
                let legacy_prefix = format!("{mc_version}-");
                let mut pos = 0usize;
                while let Some(start) = xml[pos..].find("<version>") {
                    let start = pos + start + "<version>".len();
                    let Some(end) = xml[start..].find("</version>") else {
                        break;
                    };
                    let full = xml[start..start + end].trim().to_owned();
                    pos = start + end;
                    let ver = if legacy {
                        let Some(rest) = full.strip_prefix(&legacy_prefix) else {
                            continue;
                        };
                        rest.to_owned()
                    } else {
                        match &prefix {
                            Some(p) if full.starts_with(p) => full.clone(),
                            _ => continue,
                        }
                    };
                    out.push(LoaderVersion {
                        version: ver.clone(),
                        build: 0,
                        installer: Some(format!(
                            "https://maven.neoforged.net/releases/net/neoforged/{}/{}/{}-installer.jar",
                            if legacy { "forge" } else { "neoforge" },
                            if legacy { format!("{mc_version}-{ver}") } else { ver.clone() },
                            if legacy { format!("forge-{mc_version}-{ver}") } else { format!("neoforge-{ver}") },
                        )),
                    });
                }
            }
            Err(e) => errors.push(format!("官方 maven: {e}")),
        }
    }

    if out.is_empty() {
        return Err(if errors.is_empty() {
            format!("未找到适用于 Minecraft {mc_version} 的 NeoForge 版本")
        } else {
            format!(
                "获取 NeoForge 版本失败：{}",
                errors.join(" / ")
            )
        });
    }

    out.sort_by(|a, b| {
        if version_greater(&a.version, &b.version) {
            std::cmp::Ordering::Less
        } else if a.version == b.version {
            std::cmp::Ordering::Equal
        } else {
            std::cmp::Ordering::Greater
        }
    });
    out.dedup_by(|a, b| a.version == b.version);
    Ok(out)
}

/// 判断终端里是否已经存在该实例（用于安装完成后刷新列表）。
pub fn instance_exists(minecraft_root: &Path, name: &str) -> bool {
    minecraft_root
        .join("versions")
        .join(name)
        .join(format!("{name}.json"))
        .is_file()
}
