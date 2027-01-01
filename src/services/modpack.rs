//! 整合包：Modrinth `.mrpack` 导入与导出。
//!
//! 格式：zip 内含 `modrinth.index.json`、`overrides/` 与 `client-overrides/`。
//! 导入时先装基础版本与加载器，再按清单下载文件并覆盖 overrides。

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::Value;

use crate::services::download::{self, Downloader, LogFn, ProgressFn};
use crate::services::log::LogLevel;
use crate::services::{http, loader, modrinth, progress, system, version};

#[derive(Clone, Debug)]
pub struct PackFile {
    pub path: String,
    pub url: String,
    pub sha1: String,
    pub size: i64,
    /// "required" / "optional" / "unsupported"（客户端）
    pub client_env: String,
}

#[derive(Clone, Debug, Default)]
pub struct PackIndex {
    pub name: String,
    pub version_id: String,
    pub summary: String,
    pub minecraft: String,
    pub fabric_loader: Option<String>,
    pub forge: Option<String>,
    pub neoforge: Option<String>,
    pub quilt_loader: Option<String>,
    pub files: Vec<PackFile>,
}

impl PackIndex {
    pub fn loader_summary(&self) -> String {
        if let Some(v) = &self.fabric_loader {
            format!("Fabric {v}")
        } else if let Some(v) = &self.forge {
            format!("Forge {v}")
        } else if let Some(v) = &self.neoforge {
            format!("NeoForge {v}")
        } else if let Some(v) = &self.quilt_loader {
            format!("Quilt {v}")
        } else {
            "原版".to_owned()
        }
    }
}

pub fn read_index(zip_path: &Path) -> Result<PackIndex, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("打开整合包失败: {e}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("不是有效的 zip: {e}"))?;
    let mut entry = zip
        .by_name("modrinth.index.json")
        .map_err(|_| "整合包缺少 modrinth.index.json（仅支持 Modrinth 格式）".to_owned())?;
    let mut text = String::new();
    entry
        .read_to_string(&mut text)
        .map_err(|e| format!("读取清单失败: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("清单解析失败: {e}"))?;

    let deps = v.get("dependencies").cloned().unwrap_or(Value::Null);
    let dep_str = |key: &str| {
        deps.get(key)
            .and_then(|x| x.as_str())
            .map(|s| s.to_owned())
    };

    let mut files = Vec::new();
    if let Some(list) = v.get("files").and_then(|f| f.as_array()) {
        for item in list {
            let path = item.get("path").and_then(|p| p.as_str()).unwrap_or("");
            let url = item
                .get("downloads")
                .and_then(|d| d.as_array())
                .and_then(|d| d.first())
                .and_then(|d| d.as_str())
                .unwrap_or("");
            if path.is_empty() || url.is_empty() {
                continue;
            }
            let sha1 = item
                .get("hashes")
                .and_then(|h| h.get("sha1"))
                .and_then(|h| h.as_str())
                .unwrap_or("")
                .to_owned();
            let size = item.get("fileSize").and_then(|s| s.as_i64()).unwrap_or(0);
            let client_env = item
                .get("env")
                .and_then(|e| e.get("client"))
                .and_then(|e| e.as_str())
                .unwrap_or("required")
                .to_owned();
            files.push(PackFile {
                path: path.to_owned(),
                url: url.to_owned(),
                sha1,
                size,
                client_env,
            });
        }
    }

    Ok(PackIndex {
        name: v
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("整合包")
            .to_owned(),
        version_id: v
            .get("versionId")
            .and_then(|n| n.as_str())
            .unwrap_or("1.0")
            .to_owned(),
        summary: v
            .get("summary")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_owned(),
        minecraft: dep_str("minecraft").ok_or_else(|| "清单缺少 minecraft 依赖".to_owned())?,
        fabric_loader: dep_str("fabric-loader"),
        forge: dep_str("forge"),
        neoforge: dep_str("neoforge").or_else(|| dep_str("neo-forge")),
        quilt_loader: dep_str("quilt-loader"),
        files,
    })
}

/// 安全的实例名：去掉路径分隔符等非法字符。
pub fn sanitize_instance_name(name: &str, version_id: &str) -> String {
    let raw = format!("{name}-{version_id}");
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.' | ' ') {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    let out = out.trim().trim_matches('.').to_owned();
    if out.is_empty() {
        "modpack".to_owned()
    } else {
        out.chars().take(64).collect()
    }
}

fn extract_overrides(
    zip_path: &Path,
    game_dir: &Path,
    progress: &ProgressFn,
    log: &LogFn,
) -> Result<usize, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut written = 0usize;
    // overrides 先写，client-overrides 覆盖其上
    for prefix in ["overrides/", "client-overrides/"] {
        for i in 0..zip.len() {
            let mut entry = match zip.by_index(i) {
                Ok(e) => e,
                Err(_) => continue,
            };
            let Ok(name) = entry.name().map(|n| n.into_owned()) else {
                continue;
            };
            if !name.starts_with(prefix) || name.ends_with('/') {
                continue;
            }
            let rel = &name[prefix.len()..];
            if rel.is_empty() {
                continue;
            }
            let dest = game_dir.join(rel);
            if let Some(dir) = dest.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let mut data = Vec::new();
            if entry.read_to_end(&mut data).is_err() {
                continue;
            }
            if std::fs::write(&dest, &data).is_ok() {
                written += 1;
            }
        }
    }
    (progress)(written, written.max(1), "整合包覆盖文件已写入");
    (log)(
        &format!("overrides 写入 {written} 个文件"),
        LogLevel::Info,
    );
    Ok(written)
}

pub struct ImportOutcome {
    pub instance: String,
    pub files: usize,
    pub overrides: usize,
}

/// 导入整合包：装基础版本 → 装加载器 → 下载清单文件 → 展开 overrides。
#[allow(clippy::too_many_arguments)]
pub fn import(
    zip_path: &Path,
    minecraft_root: &Path,
    source: i32,
    threads: usize,
    cancel: Arc<AtomicBool>,
    java: &str,
    custom_name: Option<&str>,
    progress_cb: ProgressFn,
    log: LogFn,
) -> Result<ImportOutcome, String> {
    let (stage_start, stage_end) = progress::current_range();
    let span = (stage_end - stage_start).max(0.0);
    let r = |a: f32, b: f32| -> (f32, f32) {
        (stage_start + span * a, stage_start + span * b)
    };
    progress::stage(r(0.0, 0.03).0, r(0.0, 0.03).1, "读取整合包清单");
    let index = read_index(zip_path)?;
    (log)(
        &format!(
            "整合包：{} {}（Minecraft {}，{}，{} 个清单文件）",
            index.name,
            index.version_id,
            index.minecraft,
            index.loader_summary(),
            index.files.len()
        ),
        LogLevel::Info,
    );

    let versions_root = minecraft_root.join("versions");
    std::fs::create_dir_all(&versions_root).map_err(|e| format!("创建 versions 失败: {e}"))?;

    let loader_kind = if index.fabric_loader.is_some() {
        system::LoaderKind::Fabric
    } else if index.quilt_loader.is_some() {
        system::LoaderKind::Quilt
    } else if index.neoforge.is_some() {
        system::LoaderKind::NeoForge
    } else if index.forge.is_some() {
        system::LoaderKind::Forge
    } else {
        system::LoaderKind::Vanilla
    };
    let default_name = sanitize_instance_name(&index.name, &index.version_id);
    let instance = match custom_name.filter(|n| !n.trim().is_empty()) {
        Some(name) => system::resolve_instance_name(
            name,
            &default_name,
            &index.minecraft,
            &versions_root,
            loader_kind,
        )?,
        None => {
            // 默认名冲突时自动追加序号，避免覆盖已有实例
            let mut candidate = default_name.clone();
            let mut n = 2;
            while versions_root.join(&candidate).exists() && n < 100 {
                candidate = format!("{default_name}-{n}");
                n += 1;
            }
            candidate
        }
    };

    let dl = Downloader::new(
        source,
        threads,
        cancel,
        progress_cb.clone(),
        log.clone(),
    );

    // 1) 基础版本
    let base_json = versions_root
        .join(&index.minecraft)
        .join(format!("{}.json", index.minecraft));
    if !base_json.is_file() {
        progress::stage(
            r(0.03, 0.30).0,
            r(0.03, 0.30).1,
            &format!("安装基础版本 {}...", index.minecraft),
        );
        (progress_cb)(0, 3, &format!("正在安装基础版本 {}...", index.minecraft));
        let manifest = download::fetch_manifest(source)?;
        let entry = manifest
            .iter()
            .find(|v| v.id == index.minecraft)
            .ok_or_else(|| format!("版本清单中没有 Minecraft {}", index.minecraft))?;
        download::install_version(minecraft_root, &index.minecraft, &entry.url, &dl)?;
    }

    // 2) 加载器
    if let Some(fabric) = &index.fabric_loader {
        progress::stage(
            r(0.30, 0.45).0,
            r(0.30, 0.45).1,
            &format!("安装 Fabric {fabric}..."),
        );
        (progress_cb)(1, 3, &format!("正在安装 Fabric {fabric}..."));
        loader::install_fabric(minecraft_root, &index.minecraft, fabric, &instance, &dl)?;
    } else if let Some(quilt) = &index.quilt_loader {
        progress::stage(
            r(0.30, 0.45).0,
            r(0.30, 0.45).1,
            &format!("安装 Quilt {quilt}..."),
        );
        (progress_cb)(1, 3, &format!("正在安装 Quilt {quilt}..."));
        loader::install_quilt(minecraft_root, &index.minecraft, quilt, &instance, &dl)?;
    } else if let Some(forge) = &index.forge {
        progress::stage(
            r(0.30, 0.45).0,
            r(0.30, 0.45).1,
            &format!("安装 Forge {forge}..."),
        );
        (progress_cb)(1, 3, &format!("正在安装 Forge {forge}..."));
        let res = loader::install_forge(
            minecraft_root,
            &index.minecraft,
            forge,
            None,
            source,
            java,
            Some(&instance),
            &dl,
        )?;
        if res.version_name != instance {
            return Err(format!(
                "Forge 安装生成了 {}，与整合包实例名 {instance} 不一致",
                res.version_name
            ));
        }
    } else if let Some(neo) = &index.neoforge {
        progress::stage(
            r(0.30, 0.45).0,
            r(0.30, 0.45).1,
            &format!("安装 NeoForge {neo}..."),
        );
        (progress_cb)(1, 3, &format!("正在安装 NeoForge {neo}..."));
        let res = loader::install_neoforge(
            minecraft_root,
            &index.minecraft,
            neo,
            source,
            java,
            Some(&instance),
            &dl,
        )?;
        if res.version_name != instance {
            return Err(format!(
                "NeoForge 安装生成了 {}，与整合包实例名 {instance} 不一致",
                res.version_name
            ));
        }
    } else {
        // 原版整合包：创建别名实例
        if instance != index.minecraft {
            progress::stage(r(0.30, 0.45).0, r(0.30, 0.45).1, "创建原版实例");
            system::create_vanilla_alias(&versions_root, &index.minecraft, &instance)?;
        }
    }

    let game_dir = minecraft_root.join("versions").join(&instance);
    std::fs::create_dir_all(&game_dir).map_err(|e| format!("创建实例目录失败: {e}"))?;

    // 3) 清单文件
    let mut items = Vec::new();
    for f in &index.files {
        if f.client_env == "unsupported" {
            continue;
        }
        // 防止路径穿越
        let rel = f.path.replace('\\', "/");
        if rel.contains("..") || rel.starts_with('/') {
            (log)(
                &format!("跳过可疑路径：{}", f.path),
                LogLevel::Warn,
            );
            continue;
        }
        items.push(download::DownloadItem {
            url: f.url.clone(),
            path: game_dir.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR)),
            sha1: f.sha1.clone(),
            size: f.size,
        });
    }
    let file_count = items.len();
    progress::stage_counts(r(0.45, 0.95).0, r(0.45, 0.95).1, "下载整合包文件", file_count);
    let failures = dl.fetch_all(items);
    if !failures.is_empty() {
        (log)(
            &format!("{} 个整合包文件下载失败，示例：{}", failures.len(), failures[0]),
            LogLevel::Warn,
        );
    }

    // 4) overrides
    progress::stage_counts(r(0.95, 1.0).0, r(0.95, 1.0).1, "解压覆盖文件", 1);
    let overrides = extract_overrides(zip_path, &game_dir, &progress_cb, &log)?;
    progress::count_set(1, 1, "覆盖文件已写入");

    (log)(
        &format!("整合包导入完成：{instance}（{file_count} 个文件，{overrides} 个覆盖文件）"),
        LogLevel::Info,
    );
    Ok(ImportOutcome {
        instance,
        files: file_count,
        overrides,
    })
}

fn sha512_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha512};
    let mut h = Sha512::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 导出实例为 `.mrpack`（Modrinth 格式）。
///
/// 能在 Modrinth 找到对应版本的 jar 以远程文件形式引用（含 sha1/sha512/下载地址），
/// 其余文件（config、资源包、光影等）写入 `overrides/`。存档、日志、备份与版本文件不导出。
pub fn export(
    minecraft_root: &Path,
    instance: &str,
    out_dir: &Path,
    log: &LogFn,
) -> Result<PathBuf, String> {
    let game_dir = minecraft_root.join("versions").join(instance);
    let version_json = game_dir.join(format!("{instance}.json"));
    if !version_json.is_file() {
        return Err(format!("实例版本 JSON 不存在：{}", version_json.display()));
    }
    let text = std::fs::read_to_string(&version_json).map_err(|e| e.to_string())?;
    let root: Value = serde_json::from_str(&text).map_err(|e| format!("解析版本 JSON 失败: {e}"))?;

    let mut deps = serde_json::Map::new();
    let minecraft = root
        .get("inheritsFrom")
        .and_then(|v| v.as_str())
        .unwrap_or(instance)
        .to_owned();
    deps.insert("minecraft".into(), Value::String(minecraft.clone()));
    let mut loader_name = String::new();
    if let Some(libs) = root.get("libraries").and_then(|l| l.as_array()) {
        for lib in libs {
            let name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let mut parts = name.split(':');
            let group = parts.next().unwrap_or("");
            let artifact = parts.next().unwrap_or("");
            let ver = parts.next().unwrap_or("");
            match (group, artifact) {
                ("net.fabricmc", "fabric-loader") => {
                    deps.insert("fabric-loader".into(), Value::String(ver.into()));
                    loader_name = format!("Fabric {ver}");
                }
                ("org.quiltmc", "quilt-loader") => {
                    deps.insert("quilt-loader".into(), Value::String(ver.into()));
                    loader_name = format!("Quilt {ver}");
                }
                ("net.minecraftforge", "forge") => {
                    // Forge 依赖里版本形如 1.20.1-47.2.0
                    let v = ver.rsplit('-').next().unwrap_or(ver);
                    deps.insert("forge".into(), Value::String(v.into()));
                    loader_name = format!("Forge {v}");
                }
                ("net.neoforged", "neoforge") => {
                    deps.insert("neoforge".into(), Value::String(ver.into()));
                    loader_name = format!("NeoForge {ver}");
                }
                _ => {}
            }
        }
    }

    // 收集需要打包的文件
    let skip_dirs = [
        "natives",
        "logs",
        "crash-reports",
        "backups",
        "saves",
        "downloads",
        "libraries",
        "versions",
        "cache",
    ];
    let mut local_files: Vec<(PathBuf, String)> = Vec::new(); // (绝对路径, 相对路径)
    let mut stack = vec![game_dir.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(meta) = e.metadata() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if meta.is_dir() {
                if dir == game_dir && skip_dirs.contains(&name.as_str()) {
                    continue;
                }
                stack.push(path);
                continue;
            }
            // 跳过实例自身的版本文件与导出产物
            if dir == game_dir
                && (name == format!("{instance}.json")
                    || name == format!("{instance}.jar")
                    || name.ends_with(".mrpack")
                    || name.starts_with("instance_settings"))
            {
                continue;
            }
            let Ok(rel) = path.strip_prefix(&game_dir) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            local_files.push((path, rel));
        }
    }

    // 用 Modrinth 反查 jar 的远程地址
    let mut hash_to_version: std::collections::HashMap<String, Value> =
        std::collections::HashMap::new();
    let mut jar_hashes: Vec<String> = Vec::new();
    for (path, rel) in &local_files {
        if !rel.ends_with(".jar") {
            continue;
        }
        if let Some(h) = http::sha1_file(path) {
            jar_hashes.push(h);
        }
    }
    if !jar_hashes.is_empty() {
        if let Ok(Value::Object(map)) = modrinth::version_files(&jar_hashes) {
            for (hash, info) in map {
                let url = info
                    .get("files")
                    .and_then(|f| f.as_array())
                    .and_then(|f| {
                        f.iter().find(|x| {
                            x.get("primary").and_then(|p| p.as_bool()).unwrap_or(false)
                        })
                    })
                    .and_then(|f| f.get("url"))
                    .and_then(|u| u.as_str())
                    .unwrap_or("");
                if !url.is_empty() {
                    hash_to_version.insert(hash, info);
                }
            }
        }
    }

    std::fs::create_dir_all(out_dir).map_err(|e| format!("创建导出目录失败: {e}"))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let out_path = out_dir.join(format!("{instance}-{stamp}.mrpack"));
    let file = std::fs::File::create(&out_path).map_err(|e| format!("创建整合包失败: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut remote_entries: Vec<Value> = Vec::new();
    let mut overrides = 0usize;
    for (path, rel) in &local_files {
        let hash = http::sha1_file(path).unwrap_or_default();
        if rel.ends_with(".jar") {
            if let Some(info) = hash_to_version.get(&hash) {
                let file_info = info
                    .get("files")
                    .and_then(|f| f.as_array())
                    .and_then(|f| {
                        f.iter().find(|x| {
                            x.get("primary").and_then(|p| p.as_bool()).unwrap_or(false)
                        })
                    });
                if let Some(fi) = file_info {
                    let url = fi.get("url").and_then(|u| u.as_str()).unwrap_or("");
                    let sha1 = fi
                        .get("hashes")
                        .and_then(|h| h.get("sha1"))
                        .and_then(|h| h.as_str())
                        .unwrap_or(&hash);
                    let size = fi.get("size").and_then(|s| s.as_i64()).unwrap_or(0);
                    let mut sha512 = String::new();
                    if let Ok(data) = std::fs::read(path) {
                        sha512 = sha512_hex(&data);
                    }
                    remote_entries.push(serde_json::json!({
                        "path": rel,
                        "hashes": { "sha1": sha1, "sha512": sha512 },
                        "env": { "client": "required", "server": "optional" },
                        "downloads": [url],
                        "fileSize": size
                    }));
                    continue;
                }
            }
        }
        // 其余文件写入 overrides
        if let Ok(data) = std::fs::read(path) {
            if zip.start_file(format!("overrides/{rel}"), options).is_ok() {
                let _ = zip.write_all(&data);
                overrides += 1;
            }
        }
    }

    let index = serde_json::json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": stamp.to_string(),
        "name": instance,
        "summary": format!("由 SMCL 导出的整合包（{}）", if loader_name.is_empty() { "原版" } else { &loader_name }),
        "files": remote_entries,
        "dependencies": deps
    });
    let index_text =
        serde_json::to_string_pretty(&index).map_err(|e| format!("序列化清单失败: {e}"))?;
    zip.start_file("modrinth.index.json", options)
        .map_err(|e| format!("写入清单失败: {e}"))?;
    zip.write_all(index_text.as_bytes())
        .map_err(|e| format!("写入清单失败: {e}"))?;
    zip.finish().map_err(|e| format!("完成整合包失败: {e}"))?;

    (log)(
        &format!(
            "整合包已导出：{}（远程引用 {} 个，覆盖文件 {overrides} 个）",
            out_path.display(),
            remote_entries.len()
        ),
        LogLevel::Info,
    );
    Ok(out_path)
}

/// 校验 mrpack 是否可导入（给 UI 做前置提示）。
pub fn describe(zip_path: &Path) -> Result<String, String> {
    let index = read_index(zip_path)?;
    Ok(format!(
        "{} {}　·　Minecraft {}　·　{}　·　{} 个文件",
        index.name,
        index.version_id,
        index.minecraft,
        index.loader_summary(),
        index.files.len()
    ))
}

/// 列出目录中的 .mrpack 文件（供导入对话框使用）。
pub fn list_local_packs(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_file()
                && p.extension()
                    .map(|x| x.eq_ignore_ascii_case("mrpack"))
                    .unwrap_or(false)
            {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

pub fn _version_hint(root: &Value) -> Option<String> {
    root.get("id").and_then(|v| v.as_str()).map(|s| s.to_owned())
}

pub fn _version_resolve(root: &Path, name: &str) -> Result<version::VersionSpec, String> {
    version::resolve(root, name)
}
