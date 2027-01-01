//! 系统相关：桌面集成、平台信息、实例目录命名与重命名。

use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};

/// 用系统默认程序打开 URL。
pub fn open_url(url: &str) -> bool {
    if url.trim().is_empty() {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(url).spawn().is_ok()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }
}

/// 在文件管理器中打开目录（不存在则先创建）。
pub fn open_path(path: &Path) -> bool {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer").arg(path).spawn().is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(path).spawn().is_ok()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }
}

pub fn os_description() -> String {
    #[cfg(target_os = "windows")]
    {
        format!("Windows ({})", std::env::consts::ARCH)
    }
    #[cfg(target_os = "macos")]
    {
        format!("macOS ({})", std::env::consts::ARCH)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut name = String::from("Linux");
        if let Ok(text) = std::fs::read_to_string("/etc/os-release") {
            if let Some(line) = text.lines().find(|l| l.starts_with("PRETTY_NAME=")) {
                name = line
                    .trim_start_matches("PRETTY_NAME=")
                    .trim_matches('"')
                    .to_owned();
            }
        }
        format!("{name} ({})", std::env::consts::ARCH)
    }
}

pub fn total_memory_gib() -> Option<f64> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: f64 = rest
                    .trim()
                    .trim_end_matches(" kB")
                    .trim()
                    .parse()
                    .ok()?;
                return Some(kb / 1024.0 / 1024.0);
            }
        }
        None
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        None
    }
}

pub fn java_exe_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    }
}

pub fn format_timestamp() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

// ---------------- 实例命名 ----------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoaderKind {
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
}

const MAX_NAME_LEN: usize = 64;

fn reserved_windows(name: &str) -> bool {
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let stem = name.split('.').next().unwrap_or("").trim().to_uppercase();
    RESERVED.contains(&stem.as_str())
}

/// 只校验名称本身（不检查目录冲突）。
pub fn validate_name(name: &str, base_version: &str, kind: LoaderKind) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() {
        return Ok(());
    }
    if n.chars().count() > MAX_NAME_LEN {
        return Err(format!("实例名称不能超过 {MAX_NAME_LEN} 个字符。"));
    }
    if n == "." || n == ".." {
        return Err("实例名称不能是 . 或 ..".to_owned());
    }
    if n.ends_with('.') || n.ends_with(' ') {
        return Err("实例名称不能以点或空格结尾。".to_owned());
    }
    if n.starts_with('-') {
        return Err("实例名称不能以 - 开头（会被误认为启动参数）。".to_owned());
    }
    if n.chars().any(|c| c.is_control()) {
        return Err("实例名称不能包含控制字符。".to_owned());
    }
    if let Some(c) = n.chars().find(|c| "\\/:*?\"<>|".contains(*c)) {
        return Err(format!("实例名称包含非法字符：{c}"));
    }
    if reserved_windows(n) {
        return Err(format!("“{n}”是 Windows 保留设备名，请换一个实例名称。"));
    }
    if kind != LoaderKind::Vanilla && n.eq_ignore_ascii_case(base_version) {
        return Err(format!(
            "实例名称不能与基础游戏版本“{base_version}”相同，否则会覆盖原版版本目录。"
        ));
    }
    Ok(())
}

/// 解析最终实例名：留空用默认名，并检查目录冲突是否可覆盖。
pub fn resolve_instance_name(
    requested: &str,
    default_name: &str,
    base_version: &str,
    versions_root: &Path,
    kind: LoaderKind,
) -> Result<String, String> {
    let candidate = requested.trim();
    if candidate.is_empty() {
        return Ok(default_name.to_owned());
    }
    validate_name(candidate, base_version, kind)?;

    let target = versions_root.join(candidate);
    if target.is_dir() && candidate != default_name {
        if !can_overwrite(&target, candidate, base_version, kind) {
            return Err(format!(
                "实例名称已存在：versions/{candidate}（不是基于 Minecraft {base_version} 的同类实例）。请更换名称或先删除该实例。"
            ));
        }
    }
    Ok(candidate.to_owned())
}

fn can_overwrite(dir: &Path, name: &str, base_version: &str, kind: LoaderKind) -> bool {
    let json_path = dir.join(format!("{name}.json"));
    let Ok(text) = std::fs::read_to_string(json_path) else {
        return false;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let inherits = v.get("inheritsFrom").and_then(|x| x.as_str()).unwrap_or("");
    if !inherits.eq_ignore_ascii_case(base_version) {
        return false;
    }
    let mut fabric = false;
    let mut forge = false;
    let mut neoforge = false;
    let mut quilt = false;
    if let Some(libs) = v.get("libraries").and_then(|l| l.as_array()) {
        for lib in libs {
            let name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");
            if name.starts_with("net.fabricmc:fabric-loader:") {
                fabric = true;
            } else if name.starts_with("net.neoforged:") {
                neoforge = true;
            } else if name.starts_with("net.minecraftforge:") {
                forge = true;
            } else if name.starts_with("org.quiltmc:quilt-loader:") {
                quilt = true;
            }
        }
    }
    match kind {
        LoaderKind::Fabric => fabric,
        LoaderKind::Quilt => quilt,
        LoaderKind::Forge => forge,
        LoaderKind::NeoForge => neoforge,
        LoaderKind::Vanilla => !fabric && !forge && !neoforge && !quilt,
    }
}

/// 原版别名实例：只写一个 inheritsFrom 的最小 JSON，复用基础版本的文件。
pub fn create_vanilla_alias(
    versions_root: &Path,
    base_version: &str,
    alias: &str,
) -> Result<(), String> {
    let dir = versions_root.join(alias);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建实例目录失败: {e}"))?;
    let json = serde_json::json!({ "id": alias, "inheritsFrom": base_version });
    let text = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{alias}.json")), text)
        .map_err(|e| format!("写入版本 JSON 失败: {e}"))
}

/// 重命名实例目录（JSON 内 id 同步改写）。
pub fn rename_version_dir(versions_root: &Path, old: &str, new: &str) -> Result<(), String> {
    if old == new {
        return Ok(());
    }
    let old_dir = versions_root.join(old);
    let new_dir = versions_root.join(new);
    if !old_dir.is_dir() {
        return Err(format!("未找到要重命名的实例目录：versions/{old}"));
    }
    if new_dir.exists() {
        return Err(format!("目标实例名已存在：versions/{new}"));
    }

    let old_json = old_dir.join(format!("{old}.json"));
    let new_json = old_dir.join(format!("{new}.json"));
    let old_jar = old_dir.join(format!("{old}.jar"));
    let new_jar = old_dir.join(format!("{new}.jar"));

    let mut json_renamed = false;
    let mut jar_renamed = false;

    let result = (|| -> Result<(), String> {
        if old_json.exists() {
            std::fs::rename(&old_json, &new_json).map_err(|e| e.to_string())?;
            json_renamed = true;
            if let Ok(text) = std::fs::read_to_string(&new_json) {
                if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&text) {
                    v["id"] = serde_json::Value::String(new.to_owned());
                    if let Ok(out) = serde_json::to_string_pretty(&v) {
                        let _ = std::fs::write(&new_json, out);
                    }
                }
            }
        }
        if old_jar.exists() {
            std::fs::rename(&old_jar, &new_jar).map_err(|e| e.to_string())?;
            jar_renamed = true;
        }
        std::fs::rename(&old_dir, &new_dir).map_err(|e| e.to_string())
    })();

    if result.is_err() {
        if json_renamed && new_json.exists() && !old_json.exists() {
            let _ = std::fs::rename(&new_json, &old_json);
        }
        if jar_renamed && new_jar.exists() && !old_jar.exists() {
            let _ = std::fs::rename(&new_jar, &old_jar);
        }
    }
    result
}

/// 删除实例目录（含存档、模组、配置；不可恢复）。
pub fn delete_version(versions_root: &Path, name: &str) -> Result<(), String> {
    let dir = versions_root.join(name);
    if !dir.is_dir() {
        return Err(format!("未找到实例目录：versions/{name}"));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("删除实例失败: {e}"))
}

/// 复制实例：复制目录与全部内容（可选包含存档），并把 JSON 的 id 改成新名称。
pub fn duplicate_version(
    versions_root: &Path,
    old: &str,
    new: &str,
    include_worlds: bool,
) -> Result<(), String> {
    let src = versions_root.join(old);
    let dst = versions_root.join(new);
    if !src.is_dir() {
        return Err(format!("未找到实例目录：versions/{old}"));
    }
    if dst.exists() {
        return Err(format!("目标实例名已存在：versions/{new}"));
    }
    copy_dir_filtered(&src, &dst, include_worlds)?;

    // 重命名 JSON/Jar 并改写 id
    let old_json = dst.join(format!("{old}.json"));
    let new_json = dst.join(format!("{new}.json"));
    if old_json.exists() {
        let _ = std::fs::rename(&old_json, &new_json);
        if let Ok(text) = std::fs::read_to_string(&new_json) {
            if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&text) {
                v["id"] = serde_json::Value::String(new.to_owned());
                if let Ok(out) = serde_json::to_string_pretty(&v) {
                    let _ = std::fs::write(&new_json, out);
                }
            }
        }
    }
    let old_jar = dst.join(format!("{old}.jar"));
    let new_jar = dst.join(format!("{new}.jar"));
    if old_jar.exists() {
        let _ = std::fs::rename(&old_jar, &new_jar);
    }
    Ok(())
}

fn copy_dir_filtered(src: &Path, dst: &Path, include_worlds: bool) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("创建目录失败: {e}"))?;
    let entries = std::fs::read_dir(src).map_err(|e| format!("读取目录失败: {e}"))?;
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if matches!(
            name.as_str(),
            "natives" | "logs" | "crash-reports" | "backups" | "cache"
        ) {
            continue;
        }
        if !include_worlds && name == "saves" {
            continue;
        }
        let target = dst.join(&name);
        if path.is_dir() {
            copy_dir_filtered(&path, &target, include_worlds)?;
        } else {
            std::fs::copy(&path, &target)
                .map_err(|e| format!("复制 {name} 失败: {e}"))?;
        }
    }
    Ok(())
}

/// 实例自定义图标（实例目录下的 icon.png）。
pub fn instance_icon(game_dir: &Path) -> Option<Vec<u8>> {
    let path = game_dir.join("icon.png");
    std::fs::read(&path).ok().filter(|d| !d.is_empty())
}

pub fn list_version_dirs(versions_root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(versions_root) {
        for e in entries.flatten() {
            if e.path().is_dir() {
                if let Some(name) = e.file_name().to_str() {
                    out.push(name.to_owned());
                }
            }
        }
    }
    out.sort();
    out
}

fn instance_json(root: &str, name: &str) -> Option<Value> {
    let path = Path::new(root)
        .join("versions")
        .join(name)
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

// HMCL 合并后的 JSON 将 Minecraft 与加载器分别记录在 patches 中。
// 不能把 game 以外的补丁版本（例如 Fabric 0.20.1）当成游戏版本。
fn loader_patch(v: &Value) -> Option<(&'static str, &'static str, &Value)> {
    v.get("patches")?.as_array()?.iter().find_map(|patch| {
        let (key, label) = match patch.get("id")?.as_str()? {
            "fabric" | "fabric-loader" => ("fabric", "Fabric"),
            "quilt" | "quilt-loader" => ("quilt", "Quilt"),
            "forge" => ("forge", "Forge"),
            "neoforge" => ("neoforge", "NeoForge"),
            _ => return None,
        };
        Some((key, label, patch))
    })
}

pub fn loader_of_instance(minecraft_root: &str, name: &str) -> &'static str {
    instance_json(minecraft_root, name)
        .as_ref()
        .map(loader_from_json)
        .unwrap_or("vanilla")
}

fn loader_from_json(v: &Value) -> &'static str {
    if let Some((key, _, _)) = loader_patch(v) {
        return key;
    }
    let Some(libs) = v.get("libraries").and_then(|l| l.as_array()) else {
        return "vanilla";
    };
    let mut has_mcforge_group = false;
    let mut has_fml_group = false;
    for lib in libs {
        let lib_name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let mut parts = lib_name.split(':');
        let group = parts.next().unwrap_or("");
        let artifact = parts.next().unwrap_or("");
        // 第一轮：明确带加载器标记的
        if group == "net.fabricmc" && artifact == "fabric-loader" {
            return "fabric";
        }
        if group == "org.quiltmc" && artifact == "quilt-loader" {
            return "quilt";
        }
        if group == "net.neoforged" && matches!(artifact, "neoforge" | "forge" | "fmlloader") {
            return "neoforge";
        }
        if group == "net.minecraftforge" {
            if matches!(artifact, "forge" | "fmlloader") {
                return "forge";
            }
            has_mcforge_group = true;
        }
        if group == "net.neoforged.fancymodloader" {
            has_fml_group = true;
        }
    }
    // 第二轮：1.20.1 Forge 等不写主 artifact 的布局
    if has_fml_group || has_mcforge_group {
        return "forge";
    }
    "vanilla"
}

/// 读取实例的加载器与版本，例如 ("NeoForge", "21.1.80") / ("Fabric", "0.16.9")。
pub fn loader_version_of_instance(minecraft_root: &str, name: &str) -> Option<(String, String)> {
    let v = instance_json(minecraft_root, name)?;
    if let Some((_, label, patch)) = loader_patch(&v) {
        if let Some(version) = nonempty(&patch["version"]) {
            return Some((label.to_owned(), version.to_owned()));
        }
    }
    let libs = v.get("libraries")?.as_array()?;
    let from_name = || -> Option<(String, String)> {
        // 例如 1.20.1-forge-47.1.84 / 1.21.1-neoforge-21.1.80
        for (tag, label) in [("-neoforge-", "NeoForge"), ("-forge-", "Forge")] {
            if let Some((_, ver)) = name.split_once(tag) {
                return Some((label.to_owned(), ver.to_owned()));
            }
        }
        None
    };
    for lib in libs {
        let lib_name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let mut parts = lib_name.split(':');
        let group = parts.next().unwrap_or("");
        let artifact = parts.next().unwrap_or("");
        let version = parts.next().unwrap_or("");
        match (group, artifact) {
            ("net.fabricmc", "fabric-loader") => {
                return Some(("Fabric".to_owned(), version.to_owned()))
            }
            ("org.quiltmc", "quilt-loader") => {
                return Some(("Quilt".to_owned(), version.to_owned()))
            }
            ("net.neoforged", "neoforge") => {
                return Some(("NeoForge".to_owned(), version.to_owned()))
            }
            ("net.neoforged", "forge") => {
                // 1.20.1 的 NeoForge 仍以 forge 名称发布（1.20.1-47.1.x）
                return Some(("NeoForge".to_owned(), version.to_owned()))
            }
            ("net.neoforged", "fmlloader") => {
                return Some(("NeoForge".to_owned(), version.to_owned()))
            }
            ("net.minecraftforge", "forge") | ("net.minecraftforge", "fmlloader") => {
                return Some(("Forge".to_owned(), version.to_owned()))
            }
            _ => {}
        }
    }
    from_name()
}

pub fn read_inherits_from(json_path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(json_path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("inheritsFrom")
        .and_then(|x| x.as_str())
        .map(|s| s.to_owned())
}

/// 游戏版本不一定是实例名或 jar 名。保留 read_inherits_from 的原始语义，
/// 以免把独立的 HMCL 实例误算成依赖原版目录的子版本。
fn base_from_json<'a>(v: &'a Value, instance: &'a str) -> &'a str {
    if let Some(patches) = v["patches"].as_array() {
        for patch in patches {
            if matches!(patch["id"].as_str(), Some("game" | "minecraft")) {
                if let Some(mc) = nonempty(&patch["version"]) {
                    return mc;
                }
            }
        }
    }
    if let Some(mc) = nonempty(&v["inheritsFrom"]).or_else(|| nonempty(&v["clientVersion"])) {
        return mc;
    }
    // 其他启动器生成的扁平版本文件可能没有 patches。
    if let Some(args) = v["arguments"]["game"].as_array() {
        for pair in args.windows(2) {
            if pair[0] == "--fml.mcVersion" {
                if let Some(mc) = nonempty(&pair[1]) {
                    return mc;
                }
            }
        }
    }
    if let Some(libs) = v["libraries"].as_array() {
        for lib in libs {
            if let Some(mc) = nonempty(&lib["name"])
                .and_then(|name| name.strip_prefix("net.fabricmc:intermediary:"))
                .and_then(|rest| rest.split(':').next())
                .filter(|mc| !mc.is_empty())
            {
                return mc;
            }
        }
    }
    // 只剥离明确的加载器后缀，不能把 1.21-pre1 等合法版本截断。
    if let Some((mc, suffix)) = instance.rsplit_once('-') {
        if ["fabric", "forge", "neoforge", "quilt"]
            .iter()
            .any(|loader| suffix.eq_ignore_ascii_case(loader))
            && mc.contains('.')
            && mc.split('.').all(|part| part.parse::<u32>().is_ok())
        {
            return mc;
        }
    }
    instance
}

/// 搜索时从同一份实例元数据解析 Modrinth 的版本与加载器筛选条件。
pub fn resource_target(root: &str, instance: &str) -> (String, &'static str) {
    let v = instance_json(root, instance).unwrap_or_default();
    (base_from_json(&v, instance).to_owned(), loader_from_json(&v))
}

pub fn base_version_of(minecraft_root: &str, instance: &str) -> Option<String> {
    let v = instance_json(minecraft_root, instance).unwrap_or_default();
    Some(base_from_json(&v, instance).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hmcl_game_patch_is_not_the_instance_or_loader_version() {
        let v = json!({
            "id": "1.20.1-Fabric", "jar": "1.20.1-Fabric", "assets": "5",
            "patches": [
                {"id": "fabric", "version": "0.20.1"},
                {"id": "game", "version": "1.20.1"}
            ]
        });
        assert_eq!(base_from_json(&v, "1.20.1-Fabric"), "1.20.1");
        assert_eq!(base_from_json(&v, "我的整合包"), "1.20.1");
        assert_eq!(loader_from_json(&v), "fabric");
    }

    #[test]
    fn explicit_neoforge_patch_beats_forge_group_fallback() {
        let v = json!({
            "patches": [
                {"id": "game", "version": "1.21.1"},
                {"id": "neoforge", "version": "21.1.246"}
            ],
            "libraries": [{"name": "net.neoforged.fancymodloader:loader:4.0.43"}]
        });
        assert_eq!(base_from_json(&v, "1.21.1-NeoForge"), "1.21.1");
        assert_eq!(loader_from_json(&v), "neoforge");
    }

    #[test]
    fn inherited_and_flat_profiles_resolve_without_game_patch() {
        let mut v = json!({
            "inheritsFrom": "1.20.1",
            "libraries": [
                {"name": "net.fabricmc:intermediary:1.20.1"},
                {"name": "net.fabricmc:fabric-loader:0.16.9"}
            ]
        });
        assert_eq!(loader_from_json(&v), "fabric");
        assert_eq!(base_from_json(&v, "Pack"), "1.20.1");
        v["inheritsFrom"] = Value::Null;
        assert_eq!(base_from_json(&v, "Pack"), "1.20.1");
        let forge = json!({"arguments":{"game":["--fml.mcVersion", "1.19.2"]}});
        assert_eq!(base_from_json(&forge, "Pack"), "1.19.2");
        let alias = json!({"inheritsFrom":"1.18.2"});
        assert_eq!(base_from_json(&alias, "1.20.1-Fabric"), "1.18.2");
        assert_eq!(loader_from_json(&alias), "vanilla");
        assert_eq!(base_from_json(&Value::Null, "1.21-pre1"), "1.21-pre1");
        assert_eq!(base_from_json(&Value::Null, "1.20.1-Fabric"), "1.20.1");
    }
}
