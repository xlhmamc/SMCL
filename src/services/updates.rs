//! 模组更新检查：本地 jar 的 SHA1 → Modrinth 版本 → 与项目最新兼容版本比较。

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::services::{http, mods, modrinth, progress};

#[derive(Clone, Debug)]
pub struct ModUpdate {
    pub path: PathBuf,
    pub file_name: String,
    pub current_version: String,
    pub latest_version: String,
    pub latest_name: String,
    pub project_id: String,
    pub url: String,
    pub mirror_url: String,
    pub new_file_name: String,
    pub sha1: String,
    pub size: i64,
    pub disabled: bool,
}

/// 更新检查结果：可更新列表与跳过统计。
#[derive(Clone, Debug, Default)]
pub struct CheckReport {
    /// 可更新的模组（按文件名排序）
    pub updates: Vec<ModUpdate>,
    /// mods 目录中的模组总数
    pub total: usize,
    /// 在 Modrinth 中匹配到的模组数
    pub matched: usize,
    /// 不在 Modrinth 收录范围内（按 SHA1 查不到）而跳过的模组数
    pub skipped_not_on_modrinth: usize,
}

/// `/version_files` 每次请求的哈希数量上限，避免模组很多时请求体过大。
const HASH_BATCH: usize = 100;

struct LocalMod {
    hash: String,
    path: PathBuf,
    file_name: String,
    disabled: bool,
}

/// 检查 mods 目录内可更新的模组（只比较 release/beta 候选中的最新一条）。
///
/// 不在 Modrinth 数据库中的模组（本地自制、其他平台安装等）会直接跳过并计入
/// [`CheckReport::skipped_not_on_modrinth`]，不会中断其余模组的检查。
pub fn check(mods_dir: &Path, mc_version: &str, loader: &str) -> Result<CheckReport, String> {
    let entries = mods::list(mods_dir);
    let mut report = CheckReport {
        total: entries.len(),
        ..Default::default()
    };
    if entries.is_empty() {
        progress::stage(0.95, 1.0, "没有可检查的模组");
        return Ok(report);
    }

    // 1. 计算本地 jar 的 SHA1（跳过无法读取的文件）
    progress::stage_counts(0.0, 0.10, "计算模组文件哈希", entries.len());
    let mut local: Vec<LocalMod> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let detail = format!("计算哈希 {}/{} · {}", i + 1, entries.len(), e.file_name);
        if let Some(hash) = http::sha1_file(&e.path) {
            local.push(LocalMod {
                hash,
                path: e.path.clone(),
                file_name: e.file_name.clone(),
                disabled: !e.enabled,
            });
        }
        progress::count_set(i + 1, entries.len(), &detail);
    }
    if local.is_empty() {
        progress::stage(0.95, 1.0, "汇总更新结果");
        return Ok(report);
    }

    // 2. 批量反查已安装版本（官方 / MCIM 双源），按批分段并推进进度
    let mut unique_hashes: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for m in &local {
        if seen.insert(m.hash.clone()) {
            unique_hashes.push(m.hash.clone());
        }
    }
    let batches: Vec<&[String]> = unique_hashes.chunks(HASH_BATCH).collect();
    let mut matched_map: std::collections::HashMap<String, Value> = std::collections::HashMap::new();
    if batches.len() <= 1 {
        progress::stage(0.10, 0.35, "查询 Modrinth 文件索引");
    } else {
        progress::stage_counts(0.10, 0.35, "查询 Modrinth 文件索引", batches.len());
    }
    for (i, batch) in batches.iter().enumerate() {
        let map = modrinth::version_files(batch)?;
        if let Some(obj) = map.as_object() {
            for (hash, info) in obj {
                matched_map.insert(hash.clone(), info.clone());
            }
        }
        if batches.len() > 1 {
            progress::count_set(
                i + 1,
                batches.len(),
                &format!("查询 Modrinth 文件索引 {}/{}", i + 1, batches.len()),
            );
        }
    }

    // 3. 逐条匹配本地模组：不在 Modrinth 中（哈希未命中）的直接跳过
    let mut candidates: Vec<(LocalMod, String, String)> = Vec::new();
    for m in local {
        let Some(info) = matched_map.get(&m.hash) else {
            report.skipped_not_on_modrinth += 1;
            continue;
        };
        let project_id = info
            .get("project_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let installed_version = info
            .get("version_number")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        if project_id.is_empty() {
            report.skipped_not_on_modrinth += 1;
            continue;
        }
        report.matched += 1;
        candidates.push((m, project_id, installed_version));
    }

    if candidates.is_empty() {
        progress::stage(0.95, 1.0, "汇总更新结果");
        return Ok(report);
    }

    // 4. 逐条查询项目的最新兼容版本；同一个项目只查询一次
    let total = candidates.len();
    progress::stage_counts(0.35, 0.95, "比对模组版本", total);
    let mut latest_cache: std::collections::HashMap<String, Option<modrinth::ModVersion>> =
        std::collections::HashMap::new();
    let mut updates = Vec::new();
    for (i, (m, project_id, installed_version)) in candidates.into_iter().enumerate() {
        let detail = format!("比对 {}/{} · {}", i + 1, total, m.file_name);
        let latest = latest_cache
            .entry(project_id.clone())
            .or_insert_with(|| {
                modrinth::compatible_versions(&project_id, mc_version, loader)
                    .ok()
                    .and_then(|list| list.into_iter().next())
            })
            .clone();
        progress::count_set(i + 1, total, &detail);

        let Some(latest) = latest else {
            continue;
        };
        if latest.version_number == installed_version || latest.id.is_empty() {
            continue;
        }
        // 只提示「更新」而不是降级：比较发布日期不可靠，这里按版本号不同即认为可更新
        updates.push(ModUpdate {
            path: m.path,
            file_name: m.file_name,
            current_version: installed_version,
            latest_version: latest.version_number,
            latest_name: latest.name,
            project_id,
            url: latest.download_url,
            mirror_url: latest.mirror_url,
            new_file_name: latest.file_name,
            sha1: latest.sha1,
            size: latest.size,
            disabled: m.disabled,
        });
    }

    updates.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    report.updates = updates;
    progress::stage(0.95, 1.0, "汇总更新结果");
    Ok(report)
}

/// 应用单个更新：下载新文件 → 删除旧文件（保留禁用状态）。
pub fn apply(update: &ModUpdate, mods_dir: &Path) -> Result<PathBuf, String> {
    let safe_name = Path::new(&update.new_file_name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !safe_name.to_lowercase().ends_with(".jar") {
        return Err(format!("非法文件名: {}", update.new_file_name));
    }

    let mut urls = modrinth::cdn_candidates(&update.url);
    if !update.mirror_url.is_empty() && !urls.iter().any(|u| u == &update.mirror_url) {
        urls.push(update.mirror_url.clone());
    }
    let (stage_start, stage_end) = progress::current_range();
    let span = (stage_end - stage_start).max(0.0);
    let dl_end = stage_start + span * 0.9;
    progress::stage_bytes(
        stage_start,
        dl_end,
        &format!("下载 {}", update.new_file_name),
        update.size.max(0) as u64,
    );
    let data = http::get_bytes_multi(&urls, update.size, &update.sha1)?;
    progress::stage(dl_end, stage_end, "写入新版本");

    let target_name = if update.disabled {
        format!("{safe_name}.disabled")
    } else {
        safe_name
    };
    let target = mods_dir.join(&target_name);
    let tmp = target.with_extension("jar.tmp");
    std::fs::write(&tmp, &data).map_err(|e| format!("写入新版本失败: {e}"))?;
    std::fs::rename(&tmp, &target).map_err(|e| format!("落盘失败: {e}"))?;

    if update.path != target && update.path.is_file() {
        let _ = std::fs::remove_file(&update.path);
    }
    Ok(target)
}
