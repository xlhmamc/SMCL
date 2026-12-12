//! 版本解析：继承链、平台规则过滤、依赖库/native 分类、加载器附加参数。

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::services::http;

#[derive(Clone, Debug, Default)]
pub struct VersionSpec {
    pub main_class: String,
    pub asset_index: String,
    pub parent_jar: Option<PathBuf>,
    pub libraries: Vec<PathBuf>,
    pub natives: Vec<PathBuf>,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
    pub suppress_parent_jar: bool,
}

/// 版本 JSON 的 rules 求值（OS 名称/架构；带 features 的规则视为不匹配）。
pub fn rules_allow(rules: &Value) -> bool {
    let Some(list) = rules.as_array() else {
        return true;
    };
    let mut allowed = false;
    let os = http::os_key();
    let arch = http::os_arch_name();
    for rule in list {
        let action = rule.get("action").and_then(|a| a.as_str()).unwrap_or("allow");
        if rule.get("features").is_some() && action == "allow" {
            // 可选特性（demo、quick play）默认关闭
            continue;
        }
        let mut matches = true;
        if let Some(os_obj) = rule.get("os") {
            if let Some(name) = os_obj.get("name").and_then(|n| n.as_str()) {
                matches &= name == os;
            }
            if let Some(a) = os_obj.get("arch").and_then(|n| n.as_str()) {
                matches &= a.eq_ignore_ascii_case(arch);
            }
            // os.version 是正则（如 ^10\.），这里不做求值：仅按平台/架构过滤
        }
        match action {
            "allow" if matches => allowed = true,
            "disallow" if matches => allowed = false,
            _ => {}
        }
    }
    allowed
}

fn maven_path(name: &str) -> Option<String> {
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

struct Builder {
    spec: VersionSpec,
    asset_index: Option<String>,
    inherits_from: Option<String>,
    native_paths: Vec<String>,
    seen_libs: Vec<PathBuf>,
    libraries_root: PathBuf,
}

impl Builder {
    fn parse(&mut self, path: &Path, is_current: bool) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("读取失败 {path:?}: {e}"))?;
        let root: Value =
            serde_json::from_str(&text).map_err(|e| format!("解析失败 {path:?}: {e}"))?;

        // 资源索引可能只写在父版本里，因此两级都读取（子版本优先）
        if self.asset_index.is_none() {
            if let Some(id) = root
                .get("assetIndex")
                .and_then(|ai| ai.get("id"))
                .and_then(|id| id.as_str())
            {
                self.asset_index = Some(id.to_owned());
            } else if let Some(assets) = root.get("assets").and_then(|a| a.as_str()) {
                self.asset_index = Some(assets.to_owned());
            }
        }

        if is_current {
            if let Some(mc) = root.get("mainClass").and_then(|v| v.as_str()) {
                self.spec.main_class = mc.to_owned();
            }
            let mc_lower = self.spec.main_class.to_lowercase();
            if mc_lower.contains("bootstraplauncher") || mc_lower.contains("launchwrapper") {
                self.spec.suppress_parent_jar = true;
            }
            if let Some(inherit) = root.get("inheritsFrom").and_then(|v| v.as_str()) {
                self.inherits_from = Some(inherit.to_owned());
            }
        }

        if let Some(libs) = root.get("libraries").and_then(|l| l.as_array()) {
            for lib in libs {
                if let Some(rules) = lib.get("rules") {
                    if !rules_allow(rules) {
                        continue;
                    }
                }
                let name = lib.get("name").and_then(|n| n.as_str()).unwrap_or("");
                if is_current
                    && (name.starts_with("net.minecraftforge:fmlloader")
                        || name.starts_with("cpw.mods:bootstraplauncher")
                        || name.starts_with("net.neoforged:fmlloader"))
                {
                    self.spec.suppress_parent_jar = true;
                }

                let has_natives_prop = lib.get("natives").is_some();
                let is_native_by_name = name.contains("natives-");

                if has_natives_prop || is_native_by_name {
                    self.push_native(lib, name, has_natives_prop, is_native_by_name);
                    continue; // native 库绝不进入 classpath
                }

                let mut rel: Option<String> = lib
                    .get("downloads")
                    .and_then(|d| d.get("artifact"))
                    .and_then(|a| a.get("path"))
                    .and_then(|p| p.as_str())
                    .map(|s| s.to_owned());
                if rel.is_none() && !name.is_empty() {
                    rel = maven_path(name);
                }
                if let Some(rel) = rel {
                    let full = self
                        .libraries_root
                        .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                    if !self.seen_libs.contains(&full) {
                        self.seen_libs.push(full.clone());
                        self.spec.libraries.push(full);
                    }
                }
            }
        }

        // 仅当前版本收集加载器自定义参数，避免与原版参数重复
        let is_modded = is_current
            && (self.inherits_from.is_some()
                || self.spec.main_class != "net.minecraft.client.main.Main");
        if is_modded {
            if let Some(args) = root.get("arguments") {
                if let Some(jvm) = args.get("jvm").and_then(|j| j.as_array()) {
                    for item in jvm {
                        if let Some(s) = item.as_str() {
                            self.spec.jvm_args.push(s.to_owned());
                        }
                    }
                }
                if let Some(game) = args.get("game").and_then(|g| g.as_array()) {
                    for item in game {
                        if let Some(s) = item.as_str() {
                            self.spec.game_args.push(s.to_owned());
                            continue;
                        }
                        if let Some(rules) = item.get("rules") {
                            if !rules_allow(rules) {
                                continue;
                            }
                        }
                        match item.get("value") {
                            Some(Value::String(s)) => self.spec.game_args.push(s.clone()),
                            Some(Value::Array(list)) => {
                                for v in list {
                                    if let Some(s) = v.as_str() {
                                        self.spec.game_args.push(s.to_owned());
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            if let Some(legacy) = root.get("minecraftArguments").and_then(|m| m.as_str()) {
                self.spec.game_args.extend(split_argument_string(legacy));
            }
        }
        Ok(())
    }

    fn push_native(&mut self, lib: &Value, name: &str, has_natives_prop: bool, by_name: bool) {
        let os = http::os_key();
        let arch = http::arch_bits();
        let mut rel: Option<String> = None;

        if has_natives_prop {
            let Some(obj) = lib.get("natives") else {
                return;
            };
            let Some(tpl) = obj.get(os).and_then(|v| v.as_str()) else {
                return; // 该 native 不适用于当前平台
            };
            let classifier = tpl.replace("${arch}", arch);
            rel = lib
                .get("downloads")
                .and_then(|d| d.get("classifiers"))
                .and_then(|c| c.get(&classifier))
                .and_then(|c| c.get("path"))
                .and_then(|p| p.as_str())
                .map(|s| s.to_owned());
        }

        if rel.is_none() {
            rel = lib
                .get("downloads")
                .and_then(|d| d.get("artifact"))
                .and_then(|a| a.get("path"))
                .and_then(|p| p.as_str())
                .map(|s| s.to_owned());
        }
        if rel.is_none() && !name.is_empty() {
            rel = maven_path(name);
        }
        let Some(rel) = rel else { return };
        if !rel.contains("natives") {
            return;
        }
        if by_name && !has_natives_prop && !rel.contains(&format!("natives-{os}")) {
            return;
        }
        if !self.native_paths.iter().any(|p| p == &rel) {
            self.native_paths.push(rel);
        }
    }
}

/// 解析实例版本（含 inheritsFrom 父版本）。
pub fn resolve(minecraft_root: &Path, version: &str) -> Result<VersionSpec, String> {
    let version_dir = minecraft_root.join("versions").join(version);
    let json_path = version_dir.join(format!("{version}.json"));
    if !json_path.is_file() {
        return Err(format!("版本 JSON 不存在: {}", json_path.display()));
    }

    let mut b = Builder {
        spec: VersionSpec {
            main_class: "net.minecraft.client.main.Main".to_owned(),
            asset_index: version.to_owned(),
            ..Default::default()
        },
        asset_index: None,
        inherits_from: None,
        native_paths: Vec::new(),
        seen_libs: Vec::new(),
        libraries_root: minecraft_root.join("libraries"),
    };

    b.parse(&json_path, true)?;

    if let Some(parent) = b.inherits_from.clone() {
        let parent_json = minecraft_root
            .join("versions")
            .join(&parent)
            .join(format!("{parent}.json"));
        b.parse(&parent_json, false)?;
        if !b.spec.suppress_parent_jar {
            let jar = minecraft_root
                .join("versions")
                .join(&parent)
                .join(format!("{parent}.jar"));
            if jar.is_file() {
                b.spec.parent_jar = Some(jar);
            }
        }
    } else if let Some(base) = guess_base_version(version) {
        // 自定义命名的原版实例：父 Jar 仍从标准版本目录复用
        let jar = minecraft_root
            .join("versions")
            .join(&base)
            .join(format!("{base}.jar"));
        if jar.is_file() {
            b.spec.parent_jar = Some(jar);
        }
    }

    if let Some(idx) = b.asset_index.clone() {
        b.spec.asset_index = idx;
    }

    for rel in std::mem::take(&mut b.native_paths) {
        let full = minecraft_root
            .join("libraries")
            .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if !b.spec.natives.contains(&full) {
            b.spec.natives.push(full);
        }
    }

    Ok(b.spec)
}

pub fn guess_base_version(version: &str) -> Option<String> {
    let chars: Vec<char> = version.chars().collect();
    for i in 0..chars.len().saturating_sub(1) {
        if chars[i] == '1' && chars[i + 1] == '.' {
            let mut end = i + 2;
            while end < chars.len() && (chars[end].is_ascii_digit() || chars[end] == '.') {
                end += 1;
            }
            let cand: String = chars[i..end].iter().collect();
            let cand = cand.trim_end_matches('.').to_owned();
            if cand != version {
                return Some(cand);
            }
            return None;
        }
    }
    None
}

pub fn split_argument_string(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
            continue;
        }
        if c.is_whitespace() && !quoted {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// 解压 native 压缩包中的动态库（.so/.dll/.dylib/.jnilib）。
pub fn extract_natives(jar: &Path, target: &Path) -> usize {
    use std::io::{Read, Write};
    let Ok(file) = std::fs::File::open(jar) else {
        return 0;
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return 0;
    };
    let _ = std::fs::create_dir_all(target);
    let mut count = 0;
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name().map(|n| n.into_owned()) else {
            continue;
        };
        if name.starts_with("META-INF") {
            continue;
        }
        let lower = name.to_lowercase();
        if !(lower.ends_with(".so")
            || lower.ends_with(".dll")
            || lower.ends_with(".dylib")
            || lower.ends_with(".jnilib"))
        {
            continue;
        }
        let Some(fname) = Path::new(&name).file_name() else {
            continue;
        };
        let dest = target.join(fname);
        let mut buf = Vec::new();
        if Read::read_to_end(&mut entry, &mut buf).is_err() {
            continue;
        }
        if let Ok(mut out) = std::fs::File::create(&dest) {
            if out.write_all(&buf).is_ok() {
                count += 1;
            }
        }
    }
    count
}

/// 每次启动前重建 natives 目录：清空 → 解压版本声明的所有 native 包。
pub fn rebuild_natives(spec: &VersionSpec, natives_dir: &Path) -> Result<usize, String> {
    if natives_dir.exists() {
        let _ = std::fs::remove_dir_all(natives_dir);
    }
    std::fs::create_dir_all(natives_dir).map_err(|e| format!("创建 natives 目录失败: {e}"))?;
    let mut total = 0;
    for jar in &spec.natives {
        if jar.is_file() {
            total += extract_natives(jar, natives_dir);
        }
    }
    Ok(total)
}
