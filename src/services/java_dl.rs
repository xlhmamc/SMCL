//! Java 运行时下载：从 Adoptium（Eclipse Temurin）按游戏版本获取匹配的 JDK。
//!
//! 仅下载 `jdk` 包，解压到 `<启动器数据目录>/runtime/`，随后可从 Java 列表直接选用。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;


use crate::services::config;
use crate::services::http;
use crate::services::log::LogLevel;
use crate::services::progress;

pub type ProgressFn = Arc<dyn Fn(usize, usize, &str) + Send + Sync>;
pub type LogFn = Arc<dyn Fn(&str, LogLevel) + Send + Sync>;

#[derive(Clone, Debug)]
pub struct JavaRelease {
    pub feature: i32,
    pub version: String,
    pub url: String,
    pub checksum: String,
    pub size: i64,
    pub file_name: String,
}

fn os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    }
}

fn arch_name() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "x64"
    }
}

/// 查询某个主版本（8/11/17/21/25）的最新 Temurin JDK。
pub fn query_latest(feature: i32) -> Result<JavaRelease, String> {
    let url = format!(
        "https://api.adoptium.net/v3/assets/latest/{feature}/hotspot?architecture={}&image_type=jdk&os={}&vendor=eclipse",
        arch_name(),
        os_name()
    );
    let v = http::get_json_quick(&url)?;
    let first = v
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| format!("Adoptium 未返回 Java {feature} 的构建"))?;
    let package = first
        .get("binary")
        .and_then(|b| b.get("package"))
        .ok_or_else(|| "响应缺少 binary.package".to_owned())?;
    let version = first
        .get("version")
        .and_then(|v| v.get("openjdk_version"))
        .and_then(|v| v.as_str())
        .or_else(|| {
            first
                .get("release_name")
                .and_then(|v| v.as_str())
        })
        .unwrap_or("")
        .to_owned();
    Ok(JavaRelease {
        feature,
        version,
        url: package
            .get("link")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned(),
        checksum: package
            .get("checksum")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned(),
        size: package.get("size").and_then(|v| v.as_i64()).unwrap_or(0),
        file_name: package
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned(),
    })
}

/// 根据 MC 版本推荐 Java 主版本。
pub fn recommended_feature(mc_version: &str) -> i32 {
    let mut it = mc_version.split('.');
    let _ = it.next();
    let minor = it.next().and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
    let patch = it.next().and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
    match minor {
        m if m >= 21 => 21,
        20 => {
            if patch >= 5 {
                21
            } else {
                17
            }
        }
        18 | 19 => 17,
        17 => 16,
        _ => 8,
    }
}

fn runtime_root() -> PathBuf {
    config::base_dir().join("runtime")
}

/// 下载并解压到 runtime/，返回 java 可执行文件路径。
pub fn install(
    release: &JavaRelease,
    _cancel: Arc<AtomicBool>,
    progress: ProgressFn,
    log: LogFn,
) -> Result<PathBuf, String> {
    if release.url.is_empty() {
        return Err("下载地址为空".to_owned());
    }
    (log)(
        &format!("开始下载 Java {}（{}）", release.version, release.file_name),
        LogLevel::Info,
    );

    let root = runtime_root();
    std::fs::create_dir_all(&root).map_err(|e| format!("创建 runtime 目录失败: {e}"))?;
    let archive = root.join(&release.file_name);
    progress::stage_bytes(
        0.05,
        0.55,
        "下载 Java 运行时",
        release.size.max(0) as u64,
    );
    (progress)(0, 3, "正在下载 Java 运行时...");
    http::download_to_file(&release.url, &archive)?;

    if !release.checksum.is_empty() {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        let mut file =
            std::fs::File::open(&archive).map_err(|e| format!("打开下载文件失败: {e}"))?;
        let mut buf = vec![0u8; 128 * 1024];
        loop {
            let n = file.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let actual = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if !actual.eq_ignore_ascii_case(&release.checksum) {
            let _ = std::fs::remove_file(&archive);
            return Err("Java 安装包 SHA256 校验失败".to_owned());
        }
    }

    progress::stage(0.55, 0.85, "解压 Java 运行时");
    (progress)(1, 3, "正在解压 Java 运行时...");
    let target = root.join(format!(
        "temurin-{}-{}-{}",
        release.feature,
        os_name(),
        arch_name()
    ));
    if target.exists() {
        let _ = std::fs::remove_dir_all(&target);
    }
    std::fs::create_dir_all(&target).map_err(|e| format!("创建目标目录失败: {e}"))?;
    extract_archive(&archive, &target)?;
    let _ = std::fs::remove_file(&archive);

    progress::stage(0.85, 1.0, "定位 java 可执行文件");
    (progress)(2, 3, "正在定位 java 可执行文件...");
    let exe = find_java_exe(&target).ok_or_else(|| "解压完成但未找到 java 可执行文件".to_owned())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(&exe) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(&exe, perms);
        }
    }
    (progress)(3, 3, "Java 安装完成");
    (log)(
        &format!("Java 运行时已就绪：{}", exe.display()),
        LogLevel::Info,
    );
    Ok(exe)
}

fn extract_archive(archive: &Path, target: &Path) -> Result<(), String> {
    let name = archive
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.ends_with(".zip") {
        let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("打开 zip 失败: {e}"))?;
        for i in 0..zip.len() {
            let mut entry = match zip.by_index(i) {
                Ok(e) => e,
                Err(_) => continue,
            };
            if entry.is_dir() {
                continue;
            }
            let Ok(name) = entry.name().map(|n| n.into_owned()) else {
                continue;
            };
            let Some(rel) = strip_first_component(&name) else {
                continue;
            };
            let dest = target.join(rel);
            if let Some(dir) = dest.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let mut out = std::fs::File::create(&dest).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }

    // tar.gz
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let gz = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(gz);
    let entries = tar.entries().map_err(|e| format!("读取 tar 失败: {e}"))?;
    for entry in entries {
        let mut entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let Ok(path) = entry.path().map(|p| p.to_path_buf()) else {
            continue;
        };
        let Some(rel) = strip_first_component(&path.to_string_lossy()) else {
            continue;
        };
        let dest = target.join(rel);
        if entry.header().entry_type().is_dir() {
            let _ = std::fs::create_dir_all(&dest);
            continue;
        }
        if let Some(dir) = dest.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = entry.unpack(&dest);
    }
    Ok(())
}

/// 去掉压缩包内第一层目录（Temurin 包都带 `jdk-xx/` 前缀）。
fn strip_first_component(path: &str) -> Option<PathBuf> {
    let mut comps = Path::new(path).components();
    comps.next()?;
    let rest: PathBuf = comps.collect();
    if rest.as_os_str().is_empty() {
        None
    } else {
        Some(rest)
    }
}

fn find_java_exe(root: &Path) -> Option<PathBuf> {
    let exe = if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    };
    // macOS: Contents/Home/bin/java
    let candidates = [
        root.join("bin").join(exe),
        root.join("Contents").join("Home").join("bin").join(exe),
    ];
    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    // 兜底：深度有限地搜索
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 4 {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push((p, depth + 1));
                } else if p.file_name().map(|n| n == exe).unwrap_or(false) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// 列出已下载的运行时（用于 Java 列表补充）。
pub fn installed_runtimes() -> Vec<PathBuf> {
    let root = runtime_root();
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return out;
    };
    for e in entries.flatten() {
        let dir = e.path();
        if dir.is_dir() {
            if let Some(exe) = find_java_exe(&dir) {
                out.push(exe);
            }
        }
    }
    out.sort();
    out
}

