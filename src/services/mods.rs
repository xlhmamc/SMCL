//! 实例模组管理：列表、启停、删除、Fabric 依赖约束检查与 Fabric API 自动安装。

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::services::download::{Downloader, LogFn};
use crate::services::fabric_ver;
use crate::services::log::LogLevel;
use crate::services::{http, modrinth};

#[derive(Clone, Debug)]
pub struct ModEntry {
    pub file_name: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub size: u64,
}

pub fn list(mods_dir: &Path) -> Vec<ModEntry> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(mods_dir) else {
        return out;
    };
    for e in entries.flatten() {
        let path = e.path();
        if !path.is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        let (enabled, is_jar) = if lower.ends_with(".jar.disabled") {
            (false, true)
        } else if lower.ends_with(".jar") {
            (true, true)
        } else {
            (false, false)
        };
        if !is_jar {
            continue;
        }
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        out.push(ModEntry {
            file_name: name,
            path,
            enabled,
            size,
        });
    }
    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    out
}

/// 启用/禁用：通过改后缀 `.jar` ↔ `.jar.disabled` 实现，与原启动器一致。
pub fn toggle(path: &Path, enable: bool) -> Result<PathBuf, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let lower = name.to_lowercase();
    let target = if enable {
        if lower.ends_with(".disabled") {
            path.with_file_name(&name[..name.len() - 9])
        } else {
            path.to_path_buf()
        }
    } else if lower.ends_with(".disabled") {
        path.to_path_buf()
    } else {
        path.with_file_name(format!("{name}.disabled"))
    };
    if target != path {
        std::fs::rename(path, &target).map_err(|e| format!("修改模组状态失败（可能被游戏占用）: {e}"))?;
    }
    Ok(target)
}

/// 资源包/光影等单文件资源（zip/jar，支持 .disabled 禁用）。
pub fn list_resources(dir: &Path, extensions: &[&str]) -> Vec<ModEntry> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        let path = e.path();
        if !path.is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        let (enabled, matched) = if lower.ends_with(".disabled") {
            (false, &lower[..lower.len() - 9])
        } else {
            (true, lower.as_str())
        };
        if !extensions.iter().any(|ext| matched.ends_with(ext)) {
            continue;
        }
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        out.push(ModEntry {
            file_name: name,
            path,
            enabled,
            size,
        });
    }
    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    out
}

pub fn delete(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|e| format!("删除模组失败: {e}"))
}

// ---------------- fabric.mod.json ----------------

#[derive(Clone, Debug)]
pub struct FabricModInfo {
    pub mod_id: String,
    pub mod_name: String,
    pub mod_version: String,
    pub minecraft: Option<String>,
    pub loader: Option<String>,
}

fn read_depends(root: &Value, key: &str) -> Option<String> {
    let depends = root.get("depends")?;
    let value = depends.get(key)?;
    match value {
        Value::String(s) => {
            let s = s.trim();
            if s.is_empty() { None } else { Some(s.to_owned()) }
        }
        Value::Array(list) => {
            let joined = list
                .iter()
                .filter_map(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" || ");
            if joined.is_empty() { None } else { Some(joined) }
        }
        _ => None,
    }
}

fn parse_fabric_json(text: &str) -> Option<FabricModInfo> {
    let v: Value = serde_json::from_str(text).ok()?;
    let mod_id = v.get("id").and_then(|x| x.as_str())?.to_owned();
    let mod_name = v
        .get("name")
        .and_then(|x| x.as_str())
        .map(|s| s.to_owned())
        .unwrap_or_else(|| mod_id.clone());
    Some(FabricModInfo {
        mod_id,
        mod_name,
        mod_version: v
            .get("version")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_owned(),
        minecraft: read_depends(&v, "minecraft"),
        loader: read_depends(&v, "fabricloader"),
    })
}

fn read_infos_from_archive<R: Read + std::io::Seek>(reader: R) -> Vec<FabricModInfo> {
    let mut out = Vec::new();
    let Ok(mut zip) = zip::ZipArchive::new(reader) else {
        return out;
    };
    if let Ok(mut entry) = zip.by_name("fabric.mod.json") {
        let mut text = String::new();
        if entry.read_to_string(&mut text).is_ok() {
            if let Some(info) = parse_fabric_json(&text) {
                out.push(info);
            }
        }
    }
    // 嵌套模块（Fabric API 的子模块位于 META-INF/jars/*.jar）
    let mut names: Vec<String> = Vec::new();
    for i in 0..zip.len() {
        if names.len() >= 128 {
            break;
        }
        let Ok(entry) = zip.by_index(i) else { continue };
        let Ok(name) = entry.name().map(|n| n.into_owned()) else {
            continue;
        };
        if name.starts_with("META-INF/jars/") && name.ends_with(".jar") {
            names.push(name);
        }
    }
    for name in names {
        let Ok(mut entry) = zip.by_name(&name) else {
            continue;
        };
        let mut buf = Vec::new();
        if entry.read_to_end(&mut buf).is_err() || buf.len() > 32 * 1024 * 1024 {
            continue;
        }
        let cursor = std::io::Cursor::new(buf);
        if let Ok(mut nested) = zip::ZipArchive::new(cursor) {
            if let Ok(mut fj) = nested.by_name("fabric.mod.json") {
                let mut text = String::new();
                if fj.read_to_string(&mut text).is_ok() {
                    if let Some(info) = parse_fabric_json(&text) {
                        out.push(info);
                    }
                }
            }
        }
    }
    out
}

pub fn read_fabric_infos(jar: &Path) -> Vec<FabricModInfo> {
    let Ok(file) = std::fs::File::open(jar) else {
        return Vec::new();
    };
    read_infos_from_archive(file)
}

pub fn fabric_loader_version(version_json: &Path) -> Option<String> {
    let text = std::fs::read_to_string(version_json).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    for lib in v.get("libraries")?.as_array()? {
        let name = lib.get("name").and_then(|x| x.as_str()).unwrap_or("");
        if let Some(rest) = name.strip_prefix("net.fabricmc:fabric-loader:") {
            return Some(rest.split(':').next().unwrap_or(rest).to_owned());
        }
    }
    None
}

#[derive(Clone, Debug)]
pub struct CompatIssue {
    pub container_mod_id: String,
    pub mod_name: String,
    pub mod_version: String,
    pub constraint: String,
}

#[derive(Clone, Debug, Default)]
pub struct CompatReport {
    pub is_fabric: bool,
    pub mc_version: Option<String>,
    pub loader_version: Option<String>,
    pub issues: Vec<CompatIssue>,
}

impl CompatReport {
    pub fn compatible(&self) -> bool {
        self.issues.is_empty()
    }
}

pub fn check_compat(version_dir: &Path, instance: &str, mods_dir: &Path) -> CompatReport {
    let json = version_dir.join(format!("{instance}.json"));
    let Some(loader) = fabric_loader_version(&json) else {
        return CompatReport::default();
    };
    let mc = std::fs::read_to_string(&json)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| {
            v.get("inheritsFrom")
                .and_then(|x| x.as_str())
                .map(|s| s.to_owned())
        });

    let mut issues = Vec::new();
    for entry in list(mods_dir) {
        if !entry.enabled {
            continue;
        }
        let infos = read_fabric_infos(&entry.path);
        let container = infos.first().map(|i| i.mod_id.clone()).unwrap_or_default();
        for info in infos {
            let Some(constraint) = &info.loader else {
                continue;
            };
            if fabric_ver::satisfies(&loader, constraint) {
                continue;
            }
            issues.push(CompatIssue {
                container_mod_id: container.clone(),
                mod_name: info.mod_name.clone(),
                mod_version: info.mod_version.clone(),
                constraint: constraint.clone(),
            });
        }
    }

    CompatReport {
        is_fabric: true,
        mc_version: mc,
        loader_version: Some(loader),
        issues,
    }
}

// ---------------- 安装 ----------------

#[derive(Clone, Debug)]
pub struct InstalledMod {
    pub path: PathBuf,
    pub file_name: String,
    pub version_number: String,
    pub already_installed: bool,
    pub note: Option<String>,
}

fn download_candidate(version: &modrinth::ModVersion) -> Result<Vec<u8>, String> {
    let mut urls: Vec<String> = vec![version.download_url.clone()];
    if !version.mirror_url.is_empty() && version.mirror_url != version.download_url {
        urls.push(version.mirror_url.clone());
    }
    let mut last = String::from("无可用下载源");
    for url in urls {
        match http::get_bytes(&url) {
            Ok(data) => {
                if data.is_empty() {
                    last = format!("{url}: 内容为空");
                    continue;
                }
                if version.size > 0 && data.len() as i64 != version.size {
                    last = format!(
                        "{url}: 大小校验失败（期望 {}，实际 {}）",
                        version.size,
                        data.len()
                    );
                    continue;
                }
                if !version.sha1.is_empty() {
                    let actual = http::sha1_hex(&data);
                    if !actual.eq_ignore_ascii_case(&version.sha1) {
                        last = format!("{url}: SHA1 校验失败");
                        continue;
                    }
                }
                return Ok(data);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// 下载单个版本文件（供资源包/光影使用，带大小与 SHA1 校验）。
pub fn download_version_file(version: &modrinth::ModVersion) -> Result<Vec<u8>, String> {
    download_candidate(version)
}

fn write_mod(
    data: &[u8],
    version: &modrinth::ModVersion,
    mods_dir: &Path,
    note: Option<String>,
) -> Result<InstalledMod, String> {
    let file_name = Path::new(&version.file_name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !file_name.to_lowercase().ends_with(".jar") {
        return Err(format!("返回了非法的文件名: {}", version.file_name));
    }
    std::fs::create_dir_all(mods_dir).map_err(|e| format!("创建 mods 目录失败: {e}"))?;
    let target = mods_dir.join(&file_name);

    if target.is_file() {
        let same_size = std::fs::metadata(&target)
            .map(|m| m.len() == data.len() as u64)
            .unwrap_or(false);
        let same_hash = version.sha1.is_empty()
            || http::sha1_file(&target)
                .map(|h| h.eq_ignore_ascii_case(&version.sha1))
                .unwrap_or(false);
        if same_size && same_hash {
            return Ok(InstalledMod {
                path: target,
                file_name,
                version_number: version.version_number.clone(),
                already_installed: true,
                note,
            });
        }
    }

    let tmp = target.with_extension("jar.tmp");
    std::fs::write(&tmp, data).map_err(|e| format!("写入模组失败: {e}"))?;
    std::fs::rename(&tmp, &target).map_err(|e| format!("落盘模组失败: {e}"))?;

    // 同一项目只保留一个版本：清理旧的 fabric-api-*.jar
    if version.project_id.eq_ignore_ascii_case("P7dR8mSH") || file_name.starts_with("fabric-api-")
    {
        if let Ok(entries) = std::fs::read_dir(mods_dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("fabric-api-")
                    && name.ends_with(".jar")
                    && !name.eq_ignore_ascii_case(&file_name)
                {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }

    Ok(InstalledMod {
        path: target,
        file_name,
        version_number: version.version_number.clone(),
        already_installed: false,
        note,
    })
}

/// 确保与指定 Loader 版本兼容的 Fabric API 已安装。
pub fn ensure_fabric_api(
    mc_version: &str,
    loader_version: &str,
    mods_dir: &Path,
    dl: &Downloader,
) -> Result<InstalledMod, String> {
    const FABRIC_API_SLUG: &str = "fabric-api";
    let candidates = modrinth::compatible_versions(FABRIC_API_SLUG, mc_version, "fabric")?;
    if candidates.is_empty() {
        return Err(format!(
            "未找到适用于 Minecraft {mc_version} 的 Fabric API（Modrinth 暂无该版本的 fabric 构建）"
        ));
    }
    let latest = candidates[0].version_number.clone();
    let mut latest_constraint: Option<String> = None;
    let mut last_error = String::new();

    for (i, candidate) in candidates.iter().take(30).enumerate() {
        (dl.progress)(
            0,
            1,
            &format!(
                "校验 Fabric API {} 与 Loader {loader_version} 的兼容性...",
                candidate.version_number
            ),
        );
        let Ok(data) = download_candidate(candidate) else {
            last_error = format!("{} 下载失败", candidate.version_number);
            continue;
        };
        // 从内存中读取 fabric.mod.json 约束
        let cursor = std::io::Cursor::new(data.clone());
        let infos = read_infos_from_archive(cursor);
        let mut incompatible = false;
        for info in &infos {
            if let Some(mc) = &info.minecraft {
                if !fabric_ver::satisfies(mc_version, mc) {
                    incompatible = true;
                    break;
                }
            }
            if let Some(constraint) = &info.loader {
                if !fabric_ver::satisfies(loader_version, constraint) {
                    if i == 0 && latest_constraint.is_none() {
                        latest_constraint = Some(constraint.clone());
                    }
                    incompatible = true;
                    break;
                }
            }
        }
        if incompatible {
            continue;
        }
        let note = if i > 0 {
            latest_constraint.clone().map(|c| {
                format!(
                    "Fabric Loader {loader_version} 不满足最新版 {latest}（要求 {c}），已自动选择兼容版本 {}",
                    candidate.version_number
                )
            })
        } else {
            None
        };
        return write_mod(&data, candidate, mods_dir, note);
    }

    let requirement = latest_constraint
        .map(|c| format!("（最新版 {latest} 要求 Fabric Loader {c}）"))
        .unwrap_or_default();
    Err(format!(
        "未找到与 Fabric Loader {loader_version} 兼容的 Fabric API{requirement}。请升级 Loader 后重试。{last_error}"
    ))
}

/// 安装任意 Modrinth 项目（不检查 Loader 版本约束，适合普通模组）。
pub fn install_project(
    slug: &str,
    display_name: &str,
    mc_version: &str,
    loader: &str,
    mods_dir: &Path,
    dl: &Downloader,
) -> Result<InstalledMod, String> {
    (dl.progress)(
        0,
        1,
        &format!("查询 {display_name} 兼容版本（{mc_version}/{loader}）..."),
    );
    let candidates = modrinth::compatible_versions(slug, mc_version, loader)?;
    let Some(best) = candidates.first() else {
        return Err(format!(
            "未找到适用于 Minecraft {mc_version} 的 {display_name}（Modrinth 暂无该版本构建）"
        ));
    };
    let data = download_candidate(best)?;
    write_mod(&data, best, mods_dir, None)
}

/// 下载模组版本并递归处理 required 依赖，返回安装数量。
pub fn install_with_dependencies(
    version: &modrinth::ModVersion,
    mods_dir: &Path,
    mc_version: &str,
    loader: &str,
    dl: &Downloader,
    installed_project_ids: &HashSet<String>,
    downloaded: &mut HashSet<String>,
) -> Result<usize, String> {
    if !downloaded.insert(version.id.clone()) {
        return Ok(0);
    }
    let mut count = 0;
    let target = mods_dir.join(&version.file_name);
    if target.is_file() {
        (dl.log)(
            &format!("已存在，跳过：{}", version.file_name),
            LogLevel::Info,
        );
    } else {
        (dl.progress)(
            0,
            1,
            &format!("下载 {} ({})", version.name, version.version_number),
        );
        let data = download_candidate(version)?;
        write_mod(&data, version, mods_dir, None)?;
        count += 1;
    }

    for dep in version
        .dependencies
        .iter()
        .filter(|d| d.dependency_type == "required")
    {
        if !dep.project_id.is_empty() && installed_project_ids.contains(&dep.project_id) {
            (dl.log)(
                &format!("前置 {} 已在本地，跳过", dep.project_id),
                LogLevel::Info,
            );
            continue;
        }
        let dep_version = if !dep.version_id.is_empty() {
            modrinth::version_by_id(&dep.version_id)?
        } else if !dep.project_id.is_empty() {
            modrinth::compatible_versions(&dep.project_id, mc_version, loader)?
                .into_iter()
                .next()
        } else {
            None
        };
        if let Some(dep_version) = dep_version {
            count += install_with_dependencies(
                &dep_version,
                mods_dir,
                mc_version,
                loader,
                dl,
                installed_project_ids,
                downloaded,
            )?;
        }
    }
    Ok(count)
}

// ---------------- 本地模组图标 ----------------

pub fn jar_sha1(path: &Path) -> Option<String> {
    http::sha1_file(path)
}

/// 取模组图标（缓存到 `<root>/cache/mod_icons`），返回 PNG 字节。
pub fn icon_bytes(minecraft_root: &Path, jar: &Path, project_id: &str) -> Option<Vec<u8>> {
    let cache_dir = minecraft_root.join("cache").join("mod_icons");
    let key = jar_sha1(jar).unwrap_or_else(|| project_id.to_owned());
    let cache = cache_dir.join(format!("{key}.png"));
    if let Ok(data) = std::fs::read(&cache) {
        if !data.is_empty() {
            return Some(data);
        }
    }
    if project_id.is_empty() {
        return None;
    }
    let url = modrinth::project_icon_url(project_id)?;
    let data = http::get_bytes(&url).ok()?;
    let _ = std::fs::create_dir_all(&cache_dir);
    let _ = std::fs::write(&cache, &data);
    Some(data)
}

pub fn ensure_mods_dir(path: &Path) -> PathBuf {
    let _ = std::fs::create_dir_all(path);
    path.to_path_buf()
}

pub fn log_fn(log: LogFn) -> LogFn {
    log
}
