//! 模组加载器安装：Fabric / Quilt（纯 JSON 拼装）与 Forge / NeoForge（运行官方安装器）。

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::services::config::append_service_log;
use crate::services::download::{Downloader, LogFn};
use crate::services::log::LogLevel;
use crate::services::{http, progress, system};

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

/// 安装 Fabric Loader：拉取 profile JSON、改写 id、下载其声明的依赖库。
pub fn install_fabric(
    minecraft_root: &Path,
    mc_version: &str,
    loader_version: &str,
    instance: &str,
    dl: &Downloader,
) -> Result<(), String> {
    let url = format!(
        "https://meta.fabricmc.net/v2/versions/loader/{mc_version}/{loader_version}/profile/json"
    );
    install_profile_loader(minecraft_root, loader_version, instance, dl, "Fabric", &url)
}

/// 安装 Quilt Loader：与 Fabric 同为 profile JSON 方式（KnotClient + quilt-loader 依赖）。
pub fn install_quilt(
    minecraft_root: &Path,
    mc_version: &str,
    loader_version: &str,
    instance: &str,
    dl: &Downloader,
) -> Result<(), String> {
    let url = format!(
        "https://meta.quiltmc.org/v3/versions/loader/{mc_version}/{loader_version}/profile/json"
    );
    install_profile_loader(minecraft_root, loader_version, instance, dl, "Quilt", &url)
}

/// 将某个 Maven 基础地址的依赖转换为候选下载地址（BMCLAPI 源下优先国内镜像）。
fn library_candidates(base_url: &str, rel: &str, source: i32) -> Vec<String> {
    let base = if base_url.ends_with('/') {
        base_url.to_owned()
    } else {
        format!("{base_url}/")
    };
    let primary = format!("{base}{rel}");
    let mut out = Vec::new();
    let mirrored = base_url.starts_with("https://maven.quiltmc.org/")
        || base_url.starts_with("https://maven.fabricmc.net/");
    if source == http::SOURCE_BMCLAPI && mirrored {
        out.push(format!("https://bmclapi2.bangbang93.com/maven/{rel}"));
    }
    out.push(primary);
    out
}

/// 通用 profile 加载器安装（Fabric / Quilt）。
fn install_profile_loader(
    minecraft_root: &Path,
    loader_version: &str,
    instance: &str,
    dl: &Downloader,
    label: &str,
    profile_url: &str,
) -> Result<(), String> {
    let version_dir = minecraft_root.join("versions").join(instance);
    std::fs::create_dir_all(&version_dir).map_err(|e| format!("创建实例目录失败: {e}"))?;

    let (base_start, base_end) = progress::current_range();
    let span = (base_end - base_start).max(0.0);
    let fetch_end = base_start + span * 0.05;
    progress::stage(base_start, fetch_end, &format!("获取 {label} 配置"));
    (dl.log)(
        &format!("获取 {label} 配置：{profile_url}"),
        LogLevel::Info,
    );
    let body = http::get_string(profile_url)?;
    let mut value: Value = serde_json::from_str(&body)
        .map_err(|e| format!("{label} 配置解析失败: {e}"))?;
    value["id"] = Value::String(instance.to_owned());
    let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    std::fs::write(version_dir.join(format!("{instance}.json")), &text)
        .map_err(|e| format!("写入 {label} 版本 JSON 失败: {e}"))?;

    let libraries = value
        .get("libraries")
        .and_then(|l| l.as_array())
        .cloned()
        .unwrap_or_default();
    let total = libraries.len();
    progress::stage_counts(fetch_end, base_end, &format!("下载 {label} 依赖库"), total);
    let mut done = 0usize;

    for lib in libraries {
        let name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let base_url = lib.get("url").and_then(|u| u.as_str()).unwrap_or("");
        if name.is_empty() || base_url.is_empty() {
            done += 1;
            continue;
        }
        let Some(rel) = maven_rel(name) else {
            done += 1;
            continue;
        };
        let file_name = rel.rsplit('/').next().unwrap_or("lib.jar");
        let dest = minecraft_root
            .join("libraries")
            .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));

        let needs = match std::fs::metadata(&dest) {
            Ok(m) => m.len() < 1024,
            Err(_) => true,
        };
        if needs {
            if dest.exists() {
                let _ = std::fs::remove_file(&dest);
            }
            progress::set_detail(file_name);
            let candidates = library_candidates(base_url, &rel, dl.source);
            let mut last = String::from("无可用下载源");
            let mut ok = false;
            for url in &candidates {
                match http::download_to_file(url, &dest) {
                    Ok(_) => {
                        ok = true;
                        break;
                    }
                    Err(e) => last = e,
                }
            }
            if !ok {
                return Err(format!("下载 {label} 依赖失败 {file_name}: {last}"));
            }
        }
        done += 1;
        progress::count_set(done, total, file_name);
        (dl.progress)(done, total, file_name);
    }

    (dl.log)(
        &format!("{label} Loader {loader_version} 安装完成（{done} 个依赖库）"),
        LogLevel::Info,
    );
    Ok(())
}

pub struct ForgeInstallResult {
    pub version_name: String,
    pub verified: bool,
    pub summary: String,
}

fn require_launcher_profiles(minecraft_root: &Path, log: &LogFn) {
    let standard = minecraft_root.join("launcher_profiles.json");
    let store = minecraft_root.join("launcher_profiles_microsoft_store.json");
    if store.is_file() {
        log("已存在 Microsoft Store 版 launcher profiles", LogLevel::Info);
        return;
    }
    if standard.is_file() {
        if let Ok(text) = std::fs::read_to_string(&standard) {
            if serde_json::from_str::<Value>(&text).is_ok() {
                log("launcher_profiles.json 有效，跳过生成", LogLevel::Debug);
                return;
            }
        }
        let backup = standard.with_extension(format!(
            "broken-{}",
            chrono::Local::now().format("%Y%m%d%H%M%S")
        ));
        let _ = std::fs::rename(&standard, &backup);
        log(
            &format!("launcher_profiles.json 损坏，已备份到 {}", backup.display()),
            LogLevel::Warn,
        );
    }
    let json = serde_json::json!({ "profiles": {}, "settings": {}, "version": 3 });
    if let Ok(text) = serde_json::to_string_pretty(&json) {
        let _ = std::fs::write(&standard, text);
        log("已创建最小 launcher_profiles.json", LogLevel::Info);
    }
}

/// 加载器安装器类型。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InstallerFlavor {
    Forge,
    NeoForge,
}

impl InstallerFlavor {
    fn label(self) -> &'static str {
        match self {
            InstallerFlavor::Forge => "Forge",
            InstallerFlavor::NeoForge => "NeoForge",
        }
    }
}

fn installer_candidates(
    flavor: InstallerFlavor,
    mc_version: &str,
    forge_version: &str,
    build: Option<i64>,
    source: i32,
    hint: Option<&str>,
) -> Vec<(&'static str, String)> {
    if flavor == InstallerFlavor::NeoForge {
        // 1.20.1 的 NeoForge 仍在 net.neoforged:forge 分组下
        let legacy = mc_version == "1.20.1";
        let official = if legacy {
            format!(
                "https://maven.neoforged.net/releases/net/neoforged/forge/{mc_version}-{forge_version}/forge-{mc_version}-{forge_version}-installer.jar"
            )
        } else {
            format!(
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/{forge_version}/neoforge-{forge_version}-installer.jar"
            )
        };
        let bmcl_maven = if legacy {
            format!(
                "https://bmclapi2.bangbang93.com/maven/net/neoforged/forge/{mc_version}-{forge_version}/forge-{mc_version}-{forge_version}-installer.jar"
            )
        } else {
            format!(
                "https://bmclapi2.bangbang93.com/maven/net/neoforged/neoforge/{forge_version}/neoforge-{forge_version}-installer.jar"
            )
        };
        let mut out: Vec<(&'static str, String)> = Vec::new();
        // 镜像优先时，1.20.1 的镜像安装器可能是旧构建（无 --installClient），所以旧版一律官方优先
        let prefer_official = source != http::SOURCE_BMCLAPI || legacy;
        if prefer_official {
            out.push(("official", official));
            if let Some(h) = hint {
                out.push(("list", h.to_owned()));
            }
            out.push(("bmclapi", bmcl_maven));
        } else {
            if let Some(h) = hint {
                out.push(("list", h.to_owned()));
            }
            out.push(("bmclapi", bmcl_maven));
            out.push(("official", official));
        }
        return out;
    }
    let official = format!(
        "https://maven.minecraftforge.net/net/minecraftforge/forge/{mc_version}-{forge_version}/forge-{mc_version}-{forge_version}-installer.jar"
    );
    let bmcl = build.map(|b| format!("https://bmclapi2.bangbang93.com/forge/download/{b}"));
    let mut out = Vec::new();
    if source == http::SOURCE_BMCLAPI {
        if let Some(u) = &bmcl {
            out.push(("bmclapi", u.clone()));
        }
        out.push(("official", official));
    } else {
        out.push(("official", official));
        if let Some(u) = &bmcl {
            out.push(("bmclapi", u.clone()));
        }
    }
    out
}

/// 运行 `java -jar installer --help`，判断安装器是否支持静默客户端安装。
fn installer_supports_client(java: &str, installer: &Path) -> bool {
    use std::io::Read;
    let mut cmd = Command::new(java);
    cmd.arg("-jar")
        .arg(installer)
        .arg("--help")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(mut child) = cmd.spawn() else {
        // 无法运行则不做判断，交给后续安装步骤报错
        return true;
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut s) = stdout {
            let _ = s.read_to_string(&mut buf);
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut s) = stderr {
            let _ = s.read_to_string(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    break;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(_) => break,
        }
    }
    let text = format!(
        "{} {}",
        out_handle.join().unwrap_or_default(),
        err_handle.join().unwrap_or_default()
    )
    .to_lowercase();
    text.contains("install-client") || text.contains("installclient")
}

#[allow(clippy::too_many_arguments)]
fn download_installer(
    flavor: InstallerFlavor,
    mc_version: &str,
    forge_version: &str,
    build: Option<i64>,
    source: i32,
    hint: Option<&str>,
    java: &str,
    dest: &Path,
    log: &LogFn,
) -> Result<(), String> {
    let candidates =
        installer_candidates(flavor, mc_version, forge_version, build, source, hint);
    let mut last_err = String::from("未知错误");
    for (name, url) in &candidates {
        log(&format!("尝试安装器下载源 {name}: {url}"), LogLevel::Info);
        if let Some(dir) = dest.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        progress::bytes_reset();
        match http::download_to_file(url, dest) {
            Ok(len) => {
                let magic_ok = std::fs::File::open(dest)
                    .ok()
                    .and_then(|mut f| {
                        use std::io::Read;
                        let mut buf = [0u8; 2];
                        f.read_exact(&mut buf).ok().map(|_| buf == [0x50, 0x4B])
                    })
                    .unwrap_or(false);
                if len < 1024 || !magic_ok {
                    last_err = format!("{name} 返回的内容不是有效 Jar");
                    log(&last_err, LogLevel::Warn);
                    let _ = std::fs::remove_file(dest);
                    continue;
                }
                log(
                    &format!("安装器下载完成：{len} 字节"),
                    LogLevel::Info,
                );
                // 校验安装器是否支持静默客户端安装（部分镜像的历史构建只支持服务端/GUI）
                if !installer_supports_client(java, dest) {
                    last_err = format!("{name} 的安装器不支持静默客户端安装，尝试下一个源");
                    log(&last_err, LogLevel::Warn);
                    let _ = std::fs::remove_file(dest);
                    continue;
                }
                return Ok(());
            }
            Err(e) => {
                last_err = format!("{name} 下载失败: {e}");
                log(&last_err, LogLevel::Warn);
            }
        }
    }
    Err(format!(
        "{} 安装器下载失败（已尝试 {} 个源）：{last_err}",
        flavor.label(),
        candidates.len()
    ))
}

fn predict_version(installer: &Path, log: &LogFn) -> Option<String> {
    let file = std::fs::File::open(installer).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let mut entry = archive.by_name("install_profile.json").ok()?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut entry, &mut text).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let version = v.get("version").and_then(|x| x.as_str())?.to_owned();
    log(
        &format!("安装器将生成版本目录：{version}"),
        LogLevel::Info,
    );
    Some(version)
}

fn run_installer(
    java: &str,
    installer: &Path,
    minecraft_root: &Path,
    log: &LogFn,
) -> Result<(), String> {
    let mut cmd = Command::new(java);
    cmd.arg("-jar")
        .arg(installer)
        .arg("--installClient")
        .arg(minecraft_root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法启动安装器进程（{java}）：{e}"))?;

    let stdout_lines: std::sync::Arc<std::sync::Mutex<Vec<String>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    if let Some(out) = child.stdout.take() {
        let sink = stdout_lines.clone();
        let log = log.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                append_service_log("forge.stdout", "DEBUG", &line);
                if let Ok(mut v) = sink.lock() {
                    if v.len() < 400 {
                        v.push(line.clone());
                    }
                }
                log(&line, LogLevel::Debug);
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        let sink = stdout_lines.clone();
        let log = log.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                append_service_log("forge.stderr", "WARN", &line);
                if let Ok(mut v) = sink.lock() {
                    if v.len() < 400 {
                        v.push(line.clone());
                    }
                }
                log(&line, LogLevel::Warn);
            }
        });
    }

    let deadline = Instant::now() + Duration::from_secs(15 * 60);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                let tail = stdout_lines
                    .lock()
                    .map(|v| {
                        let start = v.len().saturating_sub(12);
                        v[start..].join("\n")
                    })
                    .unwrap_or_default();
                return Err(format!(
                    "Forge 安装器退出码 {}。\n尾部输出：\n{tail}",
                    status.code().unwrap_or(-1)
                ));
            }
            Ok(None) => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    return Err("Forge 安装超时（超过 15 分钟），已终止安装进程。".to_owned());
                }
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(e) => return Err(format!("等待安装器失败: {e}")),
        }
    }
}

fn verify_installation(minecraft_root: &Path, version: &str, mc_version: &str) -> (bool, String) {
    let json_path = minecraft_root
        .join("versions")
        .join(version)
        .join(format!("{version}.json"));
    let Ok(text) = std::fs::read_to_string(&json_path) else {
        return (false, format!("版本 JSON 不存在: {}", json_path.display()));
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return (false, "版本 JSON 无法解析".to_owned());
    };
    let main_class = v
        .get("mainClass")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    let inherits = v
        .get("inheritsFrom")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    let libs = v
        .get("libraries")
        .and_then(|l| l.as_array())
        .map(|l| l.len())
        .unwrap_or(0);
    let base_jar = minecraft_root
        .join("versions")
        .join(mc_version)
        .join(format!("{mc_version}.jar"))
        .is_file();
    let has_add_opens = v
        .to_string()
        .contains("--add-opens");
    let verified = !main_class.is_empty() && libs > 0 && base_jar;
    let summary = format!(
        "mainClass={main_class}, inheritsFrom={inherits}, libraries={libs}, addOpens={has_add_opens}, baseJar={base_jar}"
    );
    (verified, summary)
}

/// 安装 Forge 客户端（下载安装器 → 静默运行 → 检测/重命名 → 校验）。
#[allow(clippy::too_many_arguments)]
pub fn install_forge(
    minecraft_root: &Path,
    mc_version: &str,
    forge_version: &str,
    build: Option<i64>,
    source: i32,
    java: &str,
    custom_name: Option<&str>,
    dl: &Downloader,
) -> Result<ForgeInstallResult, String> {
    install_loader(
        InstallerFlavor::Forge,
        minecraft_root,
        mc_version,
        forge_version,
        build,
        source,
        None,
        java,
        custom_name,
        dl,
    )
}

/// NeoForge 安装（可显式指定安装器直链，来自 BMCLAPI 列表接口）。
#[allow(clippy::too_many_arguments)]
pub fn install_neoforge_with_hint(
    minecraft_root: &Path,
    mc_version: &str,
    forge_version: &str,
    source: i32,
    java: &str,
    custom_name: Option<&str>,
    installer_hint: Option<&str>,
    dl: &Downloader,
) -> Result<ForgeInstallResult, String> {
    install_loader(
        InstallerFlavor::NeoForge,
        minecraft_root,
        mc_version,
        forge_version,
        None,
        source,
        installer_hint,
        java,
        custom_name,
        dl,
    )
}

/// NeoForge 安装（与 Forge 共用安装器流程，只换下载源与默认目录名）。
#[allow(clippy::too_many_arguments)]
pub fn install_neoforge(
    minecraft_root: &Path,
    mc_version: &str,
    forge_version: &str,
    source: i32,
    java: &str,
    custom_name: Option<&str>,
    dl: &Downloader,
) -> Result<ForgeInstallResult, String> {
    install_loader(
        InstallerFlavor::NeoForge,
        minecraft_root,
        mc_version,
        forge_version,
        None,
        source,
        None,
        java,
        custom_name,
        dl,
    )
}

#[allow(clippy::too_many_arguments)]
fn install_loader(
    flavor: InstallerFlavor,
    minecraft_root: &Path,
    mc_version: &str,
    forge_version: &str,
    build: Option<i64>,
    source: i32,
    installer_hint: Option<&str>,
    java: &str,
    custom_name: Option<&str>,
    dl: &Downloader,
) -> Result<ForgeInstallResult, String> {
    let log = dl.log.clone();
    let versions_root = minecraft_root.join("versions");
    std::fs::create_dir_all(&versions_root).map_err(|e| format!("创建 versions 失败: {e}"))?;

    let (stage_start, stage_end) = progress::current_range();
    let span = (stage_end - stage_start).max(0.0);
    let download_end = stage_start + span * 0.25;
    let install_end = stage_start + span * 0.92;

    let installer = std::env::temp_dir().join(format!(
        "forge-installer-{mc_version}-{forge_version}-{}.jar",
        std::process::id()
    ));

    append_service_log(
        "forge.install",
        "INFO",
        &format!("开始安装 MC={mc_version} Forge={forge_version} build={build:?} java={java}"),
    );

    let result = (|| -> Result<ForgeInstallResult, String> {
        progress::stage_bytes(
            stage_start,
            download_end,
            &format!("下载 {} 安装器...", flavor.label()),
            0,
        );
        (dl.progress)(0, 1, &format!("正在下载 {} 安装器...", flavor.label()));
        download_installer(
            flavor,
            mc_version,
            forge_version,
            build,
            source,
            installer_hint,
            java,
            &installer,
            &log,
        )?;

        let predicted = predict_version(&installer, &log);
        let fallback_name = match flavor {
            InstallerFlavor::Forge => format!("{mc_version}-forge-{forge_version}"),
            InstallerFlavor::NeoForge => format!("neoforge-{forge_version}"),
        };
        let default_name = predicted.clone().unwrap_or(fallback_name);
        let has_custom = custom_name.map(|s| !s.trim().is_empty()).unwrap_or(false);

        let mut final_name = default_name.clone();
        if has_custom {
            let requested = custom_name.unwrap_or("");
            let kind = match flavor {
                InstallerFlavor::Forge => system::LoaderKind::Forge,
                InstallerFlavor::NeoForge => system::LoaderKind::NeoForge,
            };
            final_name = system::resolve_instance_name(
                requested,
                &default_name,
                mc_version,
                &versions_root,
                kind,
            )?;
            if final_name != default_name && versions_root.join(&final_name).exists() {
                return Err(format!(
                    "目标实例名已存在：versions/{final_name}。请更换名称，或先删除旧实例。"
                ));
            }
        }

        require_launcher_profiles(minecraft_root, &log);

        let before: Vec<String> = system::list_version_dirs(&versions_root);

        progress::stage(
            download_end,
            install_end,
            &format!("正在静默安装 {}（外部安装器，无实时进度）...", flavor.label()),
        );
        (dl.progress)(
            0,
            1,
            &format!("正在静默安装 {}（首次安装可能需要几分钟）...", flavor.label()),
        );
        run_installer(java, &installer, minecraft_root, &log)
            .inspect_err(|e| append_service_log("forge.installer", "ERROR", e))?;

        let created = if let Some(p) = &predicted {
            if versions_root.join(p).is_dir() {
                Some(p.clone())
            } else {
                None
            }
        } else {
            None
        }
        .or_else(|| {
            let after = system::list_version_dirs(&versions_root);
            after
                .into_iter()
                .find(|n| {
                !before.contains(n) && is_loader_version(&versions_root, n, mc_version, flavor)
            })
        })
        .ok_or_else(|| {
            "Forge 安装结束，但未在 versions 目录找到新生成的版本，请刷新版本列表".to_owned()
        })?;

        let target = if has_custom { final_name.clone() } else { created.clone() };
        if created != target {
            progress::stage(install_end, stage_end, "重命名实例");
            (dl.progress)(0, 1, &format!("重命名实例 {created} → {target}"));
            system::rename_version_dir(&versions_root, &created, &target)?;
        }
        progress::stage(install_end, stage_end, "校验安装结果");

        let (verified, summary) = verify_installation(minecraft_root, &target, mc_version);
        append_service_log(
            "forge.verify",
            if verified { "INFO" } else { "WARN" },
            &summary,
        );
        (dl.progress)(1, 1, &format!("{} 安装完成：{target}", flavor.label()));

        Ok(ForgeInstallResult {
            version_name: target,
            verified,
            summary,
        })
    })();

    let _ = std::fs::remove_file(&installer);
    result
}

fn is_loader_version(
    versions_root: &Path,
    name: &str,
    mc_version: &str,
    flavor: InstallerFlavor,
) -> bool {
    let json = versions_root.join(name).join(format!("{name}.json"));
    let Ok(text) = std::fs::read_to_string(&json) else {
        return false;
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    if let Some(inherit) = v.get("inheritsFrom").and_then(|x| x.as_str()) {
        if !inherit.eq_ignore_ascii_case(mc_version) {
            return false;
        }
    }
    let lower = name.to_lowercase();
    match flavor {
        InstallerFlavor::Forge => {
            (lower.contains("forge") && !lower.contains("neoforge"))
                || v.get("mainClass")
                    .and_then(|m| m.as_str())
                    .map(|m| m.contains("cpw.mods") || m.contains("bootstraplauncher"))
                    .unwrap_or(false)
        }
        InstallerFlavor::NeoForge => {
            lower.contains("neoforge")
                || v.get("mainClass")
                    .and_then(|m| m.as_str())
                    .map(|m| m.contains("neoforged"))
                    .unwrap_or(false)
        }
    }
}
