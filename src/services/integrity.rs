//! 实例完整性检查与修复：核对客户端 Jar、依赖库、资源索引与资源对象。
//!
//! 检查只做存在性/哈希校验，不联网；修复时复用并发下载器补齐缺失文件。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::Value;

use crate::services::download::{Downloader, LogFn, ProgressFn};
use crate::services::http;
use crate::services::progress;
use crate::services::version;

#[derive(Clone, Debug)]
pub struct CheckItem {
    pub kind: &'static str,
    pub label: String,
    pub url: String,
    pub path: PathBuf,
    pub sha1: String,
}

#[derive(Clone, Debug, Default)]
pub struct CheckReport {
    pub instance: String,
    pub checked: usize,
    pub missing: Vec<CheckItem>,
    pub notes: Vec<String>,
}

impl CheckReport {
    pub fn is_ok(&self) -> bool {
        self.missing.is_empty() && self.notes.is_empty()
    }

    /// 按类别汇总（用于界面展示）。
    pub fn summary(&self) -> Vec<(&'static str, usize)> {
        let mut out: Vec<(&'static str, usize)> = Vec::new();
        for item in &self.missing {
            match out.iter_mut().find(|(k, _)| *k == item.kind) {
                Some((_, c)) => *c += 1,
                None => out.push((item.kind, 1)),
            }
        }
        out
    }
}

fn maven_rel(name: &str) -> Option<String> {
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    Some(format!(
        "{group}/{artifact}/{version}/{artifact}-{version}{classifier}.jar"
    ))
}

/// 沿 inheritsFrom 收集版本 JSON（最多 4 层）。
fn json_chain(root: &Path, instance: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut current = instance.to_owned();
    for _ in 0..4 {
        let path = root
            .join("versions")
            .join(&current)
            .join(format!("{current}.json"));
        let Ok(text) = std::fs::read_to_string(&path) else {
            break;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            break;
        };
        let parent = value
            .get("inheritsFrom")
            .and_then(|v| v.as_str())
            .map(|s| s.to_owned());
        out.push((current.clone(), value));
        match parent {
            Some(p) if p != current => current = p,
            _ => break,
        }
    }
    out
}

fn push_or_note(
    report: &mut CheckReport,
    kind: &'static str,
    label: String,
    url: String,
    path: PathBuf,
    sha1: String,
) {
    if url.is_empty() {
        report.notes.push(format!(
            "{kind} {label} 缺少下载地址（版本 JSON 不完整），需要重新安装该版本"
        ));
        return;
    }
    report.missing.push(CheckItem {
        kind,
        label,
        url,
        path,
        sha1,
    });
}

pub fn check(minecraft_root: &Path, instance: &str, source: i32) -> CheckReport {
    let mut report = CheckReport {
        instance: instance.to_owned(),
        ..Default::default()
    };
    let chain = json_chain(minecraft_root, instance);
    if chain.is_empty() {
        report
            .notes
            .push(format!("未找到实例版本 JSON：versions/{instance}/{instance}.json"));
        return report;
    }

    let os = http::os_key();
    let arch = http::arch_bits();
    let libraries_root = minecraft_root.join("libraries");
    let mut seen: Vec<PathBuf> = Vec::new();

    for (id, json) in &chain {
        // 客户端 Jar
        if let Some(client) = json.get("downloads").and_then(|d| d.get("client")) {
            let url = client.get("url").and_then(|u| u.as_str()).unwrap_or("");
            let sha1 = client.get("sha1").and_then(|u| u.as_str()).unwrap_or("");
            if !url.is_empty() {
                let path = minecraft_root
                    .join("versions")
                    .join(id)
                    .join(format!("{id}.jar"));
                report.checked += 1;
                if !path.is_file() || !http::sha1_matches(&path, sha1) {
                    push_or_note(
                        &mut report,
                        "客户端 Jar",
                        format!("versions/{id}/{id}.jar"),
                        url.to_owned(),
                        path,
                        sha1.to_owned(),
                    );
                }
            }
        }

        // 依赖库与原生库
        if let Some(libs) = json.get("libraries").and_then(|l| l.as_array()) {
            for lib in libs {
                if let Some(rules) = lib.get("rules") {
                    if !version::rules_allow(rules) {
                        continue;
                    }
                }
                let name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");

                if let Some(art) = lib.get("downloads").and_then(|d| d.get("artifact")) {
                    let rel = art.get("path").and_then(|p| p.as_str()).unwrap_or("");
                    let url = art.get("url").and_then(|u| u.as_str()).unwrap_or("");
                    let sha1 = art.get("sha1").and_then(|u| u.as_str()).unwrap_or("");
                    if rel.is_empty() || url.is_empty() {
                        continue;
                    }
                    let path = libraries_root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                    if seen.contains(&path) {
                        continue;
                    }
                    seen.push(path.clone());
                    report.checked += 1;
                    if !path.is_file() || !http::sha1_matches(&path, sha1) {
                        push_or_note(
                            &mut report,
                            if rel.contains("natives") || name.contains("natives-") {
                                "原生库"
                            } else {
                                "依赖库"
                            },
                            rel.to_owned(),
                            url.to_owned(),
                            path,
                            sha1.to_owned(),
                        );
                    }
                }

                // 旧版 natives（classifiers）
                if let Some(natives_obj) = lib.get("natives") {
                    if let Some(tpl) = natives_obj.get(os).and_then(|v| v.as_str()) {
                        let classifier = tpl.replace("${arch}", arch);
                        if let Some(obj) = lib
                            .get("downloads")
                            .and_then(|d| d.get("classifiers"))
                            .and_then(|c| c.get(&classifier))
                        {
                            let rel = obj.get("path").and_then(|p| p.as_str()).unwrap_or("");
                            let url = obj.get("url").and_then(|u| u.as_str()).unwrap_or("");
                            let sha1 = obj.get("sha1").and_then(|u| u.as_str()).unwrap_or("");
                            if rel.is_empty() || url.is_empty() {
                                continue;
                            }
                            let path = libraries_root
                                .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                            if seen.contains(&path) {
                                continue;
                            }
                            seen.push(path.clone());
                            report.checked += 1;
                            if !path.is_file() || !http::sha1_matches(&path, sha1) {
                                push_or_note(
                                    &mut report,
                                    "原生库",
                                    rel.to_owned(),
                                    url.to_owned(),
                                    path,
                                    sha1.to_owned(),
                                );
                            }
                        }
                    }
                }
            }
        }

        // 资源索引与资源对象（只查存在性，避免对上千个对象做哈希）
        if let Some(index) = json.get("assetIndex") {
            let index_id = index.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let index_url = index.get("url").and_then(|v| v.as_str()).unwrap_or("");
            if index_id.is_empty() {
                continue;
            }
            let index_path = minecraft_root
                .join("assets")
                .join("indexes")
                .join(format!("{index_id}.json"));
            report.checked += 1;
            if !index_path.is_file() {
                push_or_note(
                    &mut report,
                    "资源索引",
                    format!("assets/indexes/{index_id}.json"),
                    index_url.to_owned(),
                    index_path.clone(),
                    index
                        .get("sha1")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_owned(),
                );
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&index_path) {
                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                    let base = http::asset_base(source);
                    let mut missing_assets = 0usize;
                    if let Some(objects) = v.get("objects").and_then(|o| o.as_object()) {
                        report.checked += objects.len();
                        for (_key, obj) in objects {
                            let hash = obj.get("hash").and_then(|h| h.as_str()).unwrap_or("");
                            if hash.len() < 2 {
                                continue;
                            }
                            let sub = &hash[0..2];
                            let path = minecraft_root
                                .join("assets")
                                .join("objects")
                                .join(sub)
                                .join(hash);
                            if !path.is_file() {
                                missing_assets += 1;
                                if report.missing.len() < 2000 {
                                    report.missing.push(CheckItem {
                                        kind: "资源对象",
                                        label: format!("assets/objects/{sub}/{hash}"),
                                        url: format!("{base}/{sub}/{hash}"),
                                        path,
                                        sha1: hash.to_owned(),
                                    });
                                }
                            }
                        }
                    }
                    if missing_assets > 0 {
                        report
                            .notes
                            .push(format!("资源对象缺失 {missing_assets} 个（游戏内会出现缺失贴图/音效）"));
                    }
                }
            }
        }
    }

    // 模组/资源包 zip 结构校验：损坏的 jar 会让加载器直接崩溃
    let game_dir = minecraft_root.join("versions").join(instance);
    let mut mod_dirs = vec![game_dir.join("mods")];
    if !minecraft_root.join("mods").to_string_lossy().is_empty() {
        mod_dirs.push(minecraft_root.join("mods"));
    }
    let mut checked_jars = 0usize;
    for dir in &mod_dirs {
        let entries = crate::services::mods::list_resources(dir, &[".jar"]);
        for entry in entries {
            if !entry.enabled {
                continue;
            }
            checked_jars += 1;
            let ok = std::fs::File::open(&entry.path)
                .ok()
                .and_then(|f| zip::ZipArchive::new(f).ok())
                .is_some();
            if !ok {
                report.notes.push(format!(
                    "模组文件损坏：{}（无法作为 zip 读取，请删除或重新下载）",
                    entry.file_name
                ));
            }
        }
    }
    if checked_jars > 0 {
        report
            .notes
            .push(format!("已校验 {checked_jars} 个模组 jar 的压缩结构"));
    }

    // natives 目录：缺失时提示（启动会自动重建）
    let natives_dir = minecraft_root
        .join("versions")
        .join(instance)
        .join("natives");
    if !natives_dir.is_dir() {
        report
            .notes
            .push("natives 目录尚未生成，首次启动会自动解压".to_owned());
    }

    report
}

/// 修复：下载报告中缺失的文件。
pub fn repair(
    report: &CheckReport,
    source: i32,
    threads: usize,
    cancel: Arc<AtomicBool>,
    progress: ProgressFn,
    log: LogFn,
) -> Vec<String> {
    if report.missing.is_empty() {
        return Vec::new();
    }
    let dl = Downloader::new(source, threads, cancel, progress, log);
    let items: Vec<crate::services::download::DownloadItem> = report
        .missing
        .iter()
        .filter(|m| !m.url.is_empty())
        .map(|m| crate::services::download::DownloadItem {
            url: m.url.clone(),
            path: m.path.clone(),
            sha1: m.sha1.clone(),
            size: 0,
        })
        .collect();
    let (stage_start, stage_end) = progress::current_range();
    progress::stage_counts(stage_start, stage_end, "下载缺失文件", items.len());
    let mut failures = dl.fetch_all(items);
    for m in report.missing.iter().filter(|m| m.url.is_empty()) {
        failures.push(format!("{} 缺少下载地址，需重新安装该版本", m.label));
    }
    failures
}
