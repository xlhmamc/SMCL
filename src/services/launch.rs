//! 启动参数构建与游戏进程管理。

use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use crate::services::config::{AccountModel, InstanceConfig, LauncherConfig};
use crate::services::log::{LogLevel, LogLine};
use crate::services::version::{self, VersionSpec};
use crate::services::{http, java, system};

pub struct LaunchRequest {
    pub cfg: LauncherConfig,
    pub instance_cfg: InstanceConfig,
    pub account: AccountModel,
    pub instance: String,
    pub java: String,
}

pub struct LaunchPlan {
    pub java: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub natives_extracted: usize,
    pub classpath_entries: usize,
    pub main_class: String,
}

/// 保证 native 包在本地存在（缺失时从镜像补齐），返回补齐后的版本描述。
fn ensure_natives(spec: &mut VersionSpec, minecraft_root: &Path, source: i32) -> Vec<String> {
    let mut messages = Vec::new();
    let libraries_root = minecraft_root.join("libraries");
    let mut missing: Vec<PathBuf> = Vec::new();
    for jar in &spec.natives {
        if !jar.is_file() {
            missing.push(jar.clone());
        }
    }
    if missing.is_empty() {
        return messages;
    }
    for jar in missing {
        let Ok(rel) = jar.strip_prefix(&libraries_root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
        let url = format!("https://libraries.minecraft.net/{rel_str}");
        let url = http::mirror(&url, source);
        match http::download_to_file(&url, &jar) {
            Ok(n) => messages.push(format!(
                "补齐缺失的原生库 {rel_str}（{n} 字节）"
            )),
            Err(e) => messages.push(format!("原生库缺失且下载失败：{rel_str} → {e}")),
        }
    }
    messages
}

fn placeholder_map(
    spec: &VersionSpec,
    instance: &str,
    natives_dir: &Path,
    game_dir: &Path,
    assets_dir: &Path,
    classpath: &str,
    account: &AccountModel,
    libraries_root: &Path,
) -> Vec<(String, String)> {
    let sep = http::classpath_separator().to_owned();
    let uuid = if account.uuid.is_empty() {
        crate::services::config::generate_offline_uuid(&account.username)
    } else {
        account.uuid.clone()
    };
    let token = if account.access_token.is_empty() {
        "0".to_owned()
    } else {
        account.access_token.clone()
    };
    vec![
        ("${natives_directory}".into(), natives_dir.to_string_lossy().into_owned()),
        ("${launcher_name}".into(), "SMCL".into()),
        ("${launcher_version}".into(), "0.2.0".into()),
        ("${classpath}".into(), classpath.to_owned()),
        ("${classpath_separator}".into(), sep),
        ("${library_directory}".into(), libraries_root.to_string_lossy().into_owned()),
        ("${version_name}".into(), instance.to_owned()),
        ("${game_directory}".into(), game_dir.to_string_lossy().into_owned()),
        ("${assets_root}".into(), assets_dir.to_string_lossy().into_owned()),
        ("${assets_index_name}".into(), spec.asset_index.clone()),
        ("${auth_player_name}".into(), account.username.clone()),
        ("${auth_uuid}".into(), uuid),
        ("${auth_access_token}".into(), token),
        ("${auth_session}".into(), "0".into()),
        ("${user_type}".into(), account.user_type().to_owned()),
        ("${version_type}".into(), "SMCL_Launcher".into()),
        ("${clientid}".into(), String::new()),
        ("${auth_xuid}".into(), String::new()),
        ("${resolution_width}".into(), "854".into()),
        ("${resolution_height}".into(), "480".into()),
    ]
}

fn resolve_placeholders(value: &str, map: &[(String, String)]) -> String {
    let mut out = value.to_owned();
    for (k, v) in map {
        if out.contains(k.as_str()) {
            out = out.replace(k, v);
        }
    }
    out
}

pub fn build(req: LaunchRequest, log: &mut Vec<LogLine>) -> Result<LaunchPlan, String> {
    let minecraft_root = PathBuf::from(&req.cfg.minecraft_root);
    let instance = req.instance.clone();
    let isolated = req.cfg.isolated();
    let version_dir = minecraft_root.join("versions").join(&instance);
    let game_dir = if isolated {
        version_dir.clone()
    } else {
        minecraft_root.clone()
    };
    let natives_dir = version_dir.join("natives");
    let assets_dir = minecraft_root.join("assets");
    let libraries_root = minecraft_root.join("libraries");

    std::fs::create_dir_all(&natives_dir).map_err(|e| format!("创建 natives 目录失败: {e}"))?;
    if isolated {
        std::fs::create_dir_all(&game_dir).map_err(|e| format!("创建工作目录失败: {e}"))?;
        let _ = std::fs::create_dir_all(game_dir.join("mods"));
    }

    log.push(LogLine::new(
        format!(
            "启动实例 [{instance}]，版本隔离：{}，工作目录：{}",
            if isolated { "启用" } else { "关闭" },
            game_dir.display()
        ),
        "@.launcher.ProcessBuilder",
        LogLevel::Info,
        false,
    ));

    // 预检：客户端 Jar 必须是有效 zip
    for candidate in [
        version_dir.join(format!("{instance}.jar")),
        minecraft_root
            .join("versions")
            .join(version::guess_base_version(&instance).unwrap_or_default())
            .join(format!(
                "{}.jar",
                version::guess_base_version(&instance).unwrap_or_default()
            )),
    ] {
        if !candidate.is_file() {
            continue;
        }
        let valid = std::fs::File::open(&candidate)
            .ok()
            .and_then(|f| zip::ZipArchive::new(f).ok())
            .is_some();
        if !valid {
            log.push(LogLine::new(
                format!(
                    "客户端 Jar 损坏：{}（请在「实例维护 → 完整性检查」修复或重新安装该版本）",
                    candidate.display()
                ),
                "@.launcher.ProcessBuilder",
                LogLevel::Error,
                false,
            ));
        }
    }

    // 预检：损坏的模组 jar 会导致加载器抛出 zip 异常，提前给出明确提示
    for dir in [game_dir.join("mods"), minecraft_root.join("mods")] {
        for entry in crate::services::mods::list_resources(&dir, &[".jar"]) {
            if !entry.enabled {
                continue;
            }
            let readable = std::fs::File::open(&entry.path)
                .ok()
                .and_then(|f| zip::ZipArchive::new(f).ok())
                .is_some();
            if !readable {
                log.push(LogLine::new(
                    format!(
                        "模组文件损坏，游戏很可能启动失败：{}（请在「模组管理」中删除或重新下载）",
                        entry.file_name
                    ),
                    "@.launcher.ProcessBuilder",
                    LogLevel::Error,
                    false,
                ));
            }
        }
    }

    let mut spec = version::resolve(&minecraft_root, &instance)?;

    for msg in ensure_natives(&mut spec, &minecraft_root, req.cfg.download_source_index) {
        log.push(LogLine::new(
            msg,
            "@.launcher.ProcessBuilder",
            LogLevel::Warn,
            false,
        ));
    }
    let extracted = version::rebuild_natives(&spec, &natives_dir)?;
    log.push(LogLine::new(
        format!(
            "原生库：{} 个包里解压出 {} 个文件 → {}",
            spec.natives.len(),
            extracted,
            natives_dir.display()
        ),
        "@.launcher.ProcessBuilder",
        LogLevel::Info,
        false,
    ));

    let mut classpath_entries: Vec<PathBuf> = Vec::new();
    if spec.suppress_parent_jar {
        log.push(LogLine::new(
            "已抑制原版父 Jar（Forge/NeoForge patched client 已包含游戏类）",
            "@.launcher.ProcessBuilder",
            LogLevel::Info,
            false,
        ));
    } else if let Some(parent) = &spec.parent_jar {
        classpath_entries.push(parent.clone());
    }
    let client_jar = version_dir.join(format!("{instance}.jar"));
    if client_jar.is_file() {
        classpath_entries.push(client_jar);
    }
    for lib in &spec.libraries {
        if lib.is_file() {
            classpath_entries.push(lib.clone());
        }
    }
    // 去重，保持顺序
    let mut seen = HashSet::new();
    classpath_entries.retain(|p| seen.insert(p.clone()));

    if classpath_entries.is_empty() {
        return Err(
            "classpath 为空：该实例缺少客户端 Jar 与依赖库，请先在「下载」页重新安装。".to_owned(),
        );
    }

    let classpath = classpath_entries
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(http::classpath_separator());

    let placeholders = placeholder_map(
        &spec,
        &instance,
        &natives_dir,
        &game_dir,
        &assets_dir,
        &classpath,
        &req.account,
        &libraries_root,
    );

    let memory = if req.instance_cfg.use_custom_settings {
        req.instance_cfg.custom_memory.max(512)
    } else {
        req.cfg.memory_mb() as i32
    };

    let mut args: Vec<String> = Vec::new();
    args.push(format!("-Xmx{memory}m"));
    args.push("-Dfile.encoding=UTF-8".to_owned());
    args.push("-Dstdout.encoding=UTF-8".to_owned());
    args.push("-Dstderr.encoding=UTF-8".to_owned());

    // JVM 预设：优先使用实例选择；custom 时用自定义参数
    let preset = if req.instance_cfg.use_custom_settings {
        req.instance_cfg.jvm_preset.as_str()
    } else {
        "g1"
    };
    let mut preset_args: Vec<&str> = Vec::new();
    match preset {
        "g1" => preset_args = vec![
            "-XX:+UseG1GC",
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:G1NewSizePercent=20",
            "-XX:G1ReservePercent=20",
            "-XX:MaxGCPauseMillis=50",
            "-XX:G1HeapRegionSize=32M",
        ],
        "zgc" => preset_args = vec!["-XX:+UseZGC", "-XX:+UnlockExperimentalVMOptions"],
        "vanilla" => {}
        _ => {}
    }
    for a in preset_args {
        args.push(a.to_owned());
    }

    let custom_jvm = if req.instance_cfg.use_custom_settings {
        req.instance_cfg.custom_jvm_args.clone()
    } else {
        req.cfg.jvm_args.clone()
    };
    if !custom_jvm.trim().is_empty() {
        args.extend(
            custom_jvm
                .split_whitespace()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_owned()),
        );
    }

    // 加载器 JVM 参数（--add-opens / -p / --add-modules ...）
    let mut i = 0;
    while i < spec.jvm_args.len() {
        let raw = resolve_placeholders(&spec.jvm_args[i], &placeholders);
        if raw == "-cp" || raw == "-classpath" {
            i += 2;
            continue;
        }
        if raw.starts_with("-Djava.library.path=") {
            i += 1;
            continue;
        }
        if raw == "${classpath}" || raw.is_empty() {
            i += 1;
            continue;
        }
        args.push(raw);
        i += 1;
    }

    args.push(format!("-Djava.library.path={}", natives_dir.display()));
    args.push("-cp".to_owned());
    args.push(classpath.clone());
    args.push(spec.main_class.clone());

    args.push("--username".into());
    args.push(req.account.username.clone());
    args.push("--version".into());
    args.push(instance.clone());
    args.push("--gameDir".into());
    args.push(game_dir.to_string_lossy().into_owned());
    args.push("--assetsDir".into());
    args.push(assets_dir.to_string_lossy().into_owned());
    args.push("--assetIndex".into());
    args.push(spec.asset_index.clone());
    args.push("--uuid".into());
    args.push(
        placeholders
            .iter()
            .find(|(k, _)| k == "${auth_uuid}")
            .map(|(_, v)| v.clone())
            .unwrap_or_default(),
    );
    args.push("--accessToken".into());
    args.push(
        placeholders
            .iter()
            .find(|(k, _)| k == "${auth_access_token}")
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| "0".into()),
    );
    args.push("--userType".into());
    args.push(req.account.user_type().to_owned());
    if req.account.is_msa() {
        // 正版（MSA）会话的标准附带参数；离线/外置保持原样
        args.push("--userProperties".into());
        args.push("{}".into());
    }
    args.push("--versionType".into());
    args.push("SMCL_Launcher".into());

    // 加载器游戏参数（--launchTarget / --fml.*），过滤掉启动器已手动添加的原版参数
    let value_options: HashSet<&str> = [
        "--username",
        "--version",
        "--gameDir",
        "--assetsDir",
        "--assetIndex",
        "--uuid",
        "--accessToken",
        "--userType",
        "--versionType",
        "--clientId",
        "--xuid",
        "--userProperties",
        "--profileProperties",
        "--width",
        "--height",
        "--server",
        "--port",
        "--quickPlayPath",
        "--quickPlaySingleplayer",
        "--quickPlayMultiplayer",
        "--quickPlayRealms",
    ]
    .into_iter()
    .collect();
    let flag_options: HashSet<&str> = ["--demo", "--fullscreen"].into_iter().collect();

    let mut extra_count = 0usize;
    let mut j = 0;
    while j < spec.game_args.len() {
        let raw = resolve_placeholders(&spec.game_args[j], &placeholders);
        if value_options.contains(raw.as_str()) {
            j += 2;
            continue;
        }
        if flag_options.contains(raw.as_str()) {
            j += 1;
            continue;
        }
        if raw.is_empty() {
            j += 1;
            continue;
        }
        args.push(raw);
        extra_count += 1;
        j += 1;
    }

    // 窗口参数（实例设置优先）
    if req.instance_cfg.use_custom_settings {
        if req.instance_cfg.fullscreen {
            args.push("--fullscreen".into());
        } else {
            if req.instance_cfg.window_width > 0 {
                args.push("--width".into());
                args.push(req.instance_cfg.window_width.to_string());
            }
            if req.instance_cfg.window_height > 0 {
                args.push("--height".into());
                args.push(req.instance_cfg.window_height.to_string());
            }
        }
    }

    if req.instance_cfg.use_custom_settings && !req.instance_cfg.custom_mc_args.trim().is_empty() {
        args.extend(
            req.instance_cfg
                .custom_mc_args
                .split_whitespace()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_owned()),
        );
    }

    log.push(LogLine::new(
        format!(
            "参数构建完成：mainClass={}, classpath 条目 {}, 加载器附加参数 {}",
            spec.main_class,
            classpath_entries.len(),
            extra_count
        ),
        "@.launcher.ProcessBuilder",
        LogLevel::Info,
        false,
    ));

    Ok(LaunchPlan {
        java: req.java,
        args,
        cwd: game_dir,
        natives_extracted: extracted,
        classpath_entries: classpath_entries.len(),
        main_class: spec.main_class,
    })
}

pub struct RunningGame {
    pub child: Arc<Mutex<Child>>,
    pub pid: u32,
}

/// 启动进程并把 stdout/stderr 逐行转发到回调。
pub fn spawn(
    plan: LaunchPlan,
    on_line: Arc<dyn Fn(LogLine) + Send + Sync>,
) -> Result<RunningGame, String> {
    let java_path = if Path::new(&plan.java).is_file() {
        plan.java.clone()
    } else {
        // 允许 PATH 中的 java
        plan.java.clone()
    };

    let mut cmd = Command::new(&java_path);
    cmd.args(&plan.args)
        .current_dir(&plan.cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008); // DETACHED_PROCESS 避免弹出控制台
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法启动 Java 进程（{java_path}）：{e}"))?;
    let pid = child.id();

    if let Some(stdout) = child.stdout.take() {
        let on_line = on_line.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if line.trim().is_empty() {
                    continue;
                }
                on_line(LogLine::parse_mc(&line));
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        let on_line = on_line.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines().map_while(Result::ok) {
                if line.trim().is_empty() {
                    continue;
                }
                on_line(LogLine::new(line, "STDERR", LogLevel::Error, true));
            }
        });
    }

    Ok(RunningGame {
        child: Arc::new(Mutex::new(child)),
        pid,
    })
}

/// 检查 Java 版本是否落在建议区间，返回提示文本。
pub fn java_hint(minecraft_root: &str, instance: &str, java_version: &str) -> Option<LogLine> {
    let major = java::major_version(java_version);
    if major == 0 {
        return None;
    }
    let (min, max, rec) = java::java_range(minecraft_root, instance);
    let level = if major < min {
        LogLevel::Error
    } else if major > max {
        LogLevel::Warn
    } else {
        LogLevel::Info
    };
    let text = if major < min {
        format!("当前 Java {major} 低于最低要求 Java {min}，游戏很可能启动失败")
    } else if major > max {
        format!("当前 Java {major} 高于推荐上限 Java {max}，部分模组可能不兼容")
    } else if major == rec {
        format!("Java {major} 正好匹配推荐版本")
    } else {
        format!("Java {major} 位于支持区间 Java {min} ~ {max}")
    };
    Some(LogLine::new(text, "java.JavaManager", level, false))
}

pub fn os_note() -> String {
    format!(
        "{} / {} / 内存 {:.1} GiB",
        system::os_description(),
        std::env::consts::ARCH,
        system::total_memory_gib().unwrap_or(0.0)
    )
}
