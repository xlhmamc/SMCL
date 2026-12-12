//! 模组更新检查：本地 jar 的 SHA1 → Modrinth 版本 → 与项目最新兼容版本比较。

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::services::{http, mods, modrinth};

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

/// 检查 mods 目录内可更新的模组（只比较 release/beta 候选中的最新一条）。
pub fn check(mods_dir: &Path, mc_version: &str, loader: &str) -> Result<Vec<ModUpdate>, String> {
    let entries = mods::list(mods_dir);
    if entries.is_empty() {
        return Ok(Vec::new());
    }

    // sha1 → 本地文件
    let mut hashes: Vec<String> = Vec::new();
    let mut by_hash: std::collections::HashMap<String, (PathBuf, String, bool)> =
        std::collections::HashMap::new();
    for e in &entries {
        let Some(hash) = http::sha1_file(&e.path) else {
            continue;
        };
        hashes.push(hash.clone());
        by_hash.insert(hash, (e.path.clone(), e.file_name.clone(), !e.enabled));
    }
    if hashes.is_empty() {
        return Ok(Vec::new());
    }

    // 批量反查已安装版本
    let body = serde_json::json!({ "hashes": hashes, "algorithm": "sha1" });
    let body = serde_json::to_string(&body).map_err(|e| e.to_string())?;
    let resp = http::post_json_quick(&format!("https://api.modrinth.com/v2/version_files"), &body)?;
    let map: Value = serde_json::from_str(&resp).map_err(|e| format!("响应解析失败: {e}"))?;
    let Some(map) = map.as_object() else {
        return Ok(Vec::new());
    };

    let mut updates = Vec::new();
    for (hash, info) in map {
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
            continue;
        }
        let Some((path, file_name, disabled)) = by_hash.get(hash) else {
            continue;
        };

        let candidates = match modrinth::compatible_versions(&project_id, mc_version, loader) {
            Ok(list) => list,
            Err(_) => continue,
        };
        let Some(latest) = candidates.first() else {
            continue;
        };
        if latest.version_number == installed_version {
            continue;
        }
        // 只提示「更新」而不是降级：比较发布日期不可靠，这里按版本号不同即认为可更新
        if latest.id.is_empty() {
            continue;
        }
        updates.push(ModUpdate {
            path: path.clone(),
            file_name: file_name.clone(),
            current_version: installed_version,
            latest_version: latest.version_number.clone(),
            latest_name: latest.name.clone(),
            project_id,
            url: latest.download_url.clone(),
            mirror_url: latest.mirror_url.clone(),
            new_file_name: latest.file_name.clone(),
            sha1: latest.sha1.clone(),
            size: latest.size,
            disabled: *disabled,
        });
    }

    updates.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    Ok(updates)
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

    let mut urls = vec![update.url.clone()];
    if !update.mirror_url.is_empty() && update.mirror_url != update.url {
        urls.push(update.mirror_url.clone());
    }
    let mut last = String::from("无可用下载源");
    let mut data: Option<Vec<u8>> = None;
    for url in urls {
        match http::get_bytes(&url) {
            Ok(bytes) if !bytes.is_empty() => {
                if update.size > 0 && bytes.len() as i64 != update.size {
                    last = format!("{url}: 大小校验失败");
                    continue;
                }
                if !update.sha1.is_empty() && !http::sha1_hex(&bytes).eq_ignore_ascii_case(&update.sha1)
                {
                    last = format!("{url}: SHA1 校验失败");
                    continue;
                }
                data = Some(bytes);
                break;
            }
            Ok(_) => last = format!("{url}: 内容为空"),
            Err(e) => last = e,
        }
    }
    let Some(data) = data else {
        return Err(last);
    };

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
