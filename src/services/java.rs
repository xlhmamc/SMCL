//! Java 运行时发现与版本查询。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::services::system;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaInfo {
    pub path: String,
    pub version: String,
}

pub fn query_version(java_path: &str) -> String {
    if !Path::new(java_path).exists() {
        return "未找到".to_owned();
    }
    let output = Command::new(java_path)
        .arg("-version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags_no_window()
        .output();
    let Ok(out) = output else {
        return "Java Runtime".to_owned();
    };
    let mut text = String::from_utf8_lossy(&out.stderr).into_owned();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&out.stdout).into_owned();
    }
    // version "21.0.1" 2024-...
    if let Some(idx) = text.find("version \"") {
        let rest = &text[idx + 9..];
        if let Some(end) = rest.find('"') {
            return rest[..end].to_owned();
        }
    }
    "Java Runtime".to_owned()
}

/// `1.8.0_341` → 8，`21.0.1` → 21
pub fn major_version(version: &str) -> i32 {
    let cleaned = version.trim();
    if let Some(rest) = cleaned.strip_prefix("1.") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        return digits.parse().unwrap_or(0);
    }
    let digits: String = cleaned.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or(0)
}

fn try_add(path: &Path, found: &mut Vec<JavaInfo>, seen: &mut Vec<PathBuf>) {
    let Ok(canon) = path.canonicalize() else {
        return;
    };
    if !canon.is_file() || seen.contains(&canon) {
        return;
    }
    seen.push(canon.clone());
    let version = query_version(&canon.to_string_lossy());
    found.push(JavaInfo {
        path: canon.to_string_lossy().into_owned(),
        version,
    });
}

fn scan_dir(dir: &Path, exe: &str, depth: usize, found: &mut Vec<JavaInfo>, seen: &mut Vec<PathBuf>) {
    if depth > 4 || !dir.is_dir() {
        return;
    }
    try_add(&dir.join(exe), found, seen);
    try_add(&dir.join("bin").join(exe), found, seen);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        if !path.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.')
            && !matches!(name.as_str(), ".jdks" | ".sdkman" | ".minecraft" | ".local")
        {
            continue;
        }
        scan_dir(&path, exe, depth + 1, found, seen);
    }
}

/// 综合扫描：PATH、JAVA_HOME、常见安装目录、启动器自带 runtime。
pub fn scan_all(minecraft_root: &str) -> Vec<JavaInfo> {
    let exe = system::java_exe_name();
    let mut found = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();

    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            try_add(&dir.join(exe), &mut found, &mut seen);
        }
    }
    for var in ["JAVA_HOME", "JDK_HOME"] {
        if let Ok(home) = std::env::var(var) {
            try_add(&PathBuf::from(&home).join("bin").join(exe), &mut found, &mut seen);
        }
    }

    let mut roots: Vec<PathBuf> = vec![PathBuf::from(minecraft_root).join("runtime")];
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.push(home.join(".sdkman/candidates/java"));
        roots.push(home.join(".jdks"));
        roots.push(home.join(".local/share/hmcl/java"));
        roots.push(home.join(".local/share/multimc/java"));
    }
    #[cfg(target_os = "windows")]
    {
        roots.push(PathBuf::from("C:/Program Files/Java"));
        roots.push(PathBuf::from("C:/Program Files (x86)/Java"));
        roots.push(PathBuf::from("C:/Program Files/Eclipse Adoptium"));
        roots.push(PathBuf::from("C:/Program Files/Amazon Corretto"));
        roots.push(PathBuf::from("C:/Program Files/Zulu"));
        if let Ok(appdata) = std::env::var("APPDATA") {
            roots.push(PathBuf::from(appdata).join(".hmcl/java"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        roots.push(PathBuf::from("/usr/lib/jvm"));
        roots.push(PathBuf::from("/usr/java"));
        roots.push(PathBuf::from("/opt/java"));
    }
    #[cfg(target_os = "macos")]
    {
        roots.push(PathBuf::from("/Library/Java/JavaVirtualMachines"));
        roots.push(PathBuf::from(
            "/System/Library/Java/JavaVirtualMachines",
        ));
    }

    for root in roots {
        scan_dir(&root, exe, 0, &mut found, &mut seen);
    }

    // 启动器自己下载的运行时（runtime/ 目录）
    for exe_path in crate::services::java_dl::installed_runtimes() {
        try_add(&exe_path, &mut found, &mut seen);
    }

    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// 依据基础版本给出 Java 主版本建议区间：(最低, 最高, 推荐)。
pub fn java_range(minecraft_root: &str, instance: &str) -> (i32, i32, i32) {
    let base = system::base_version_of(minecraft_root, instance).unwrap_or_else(|| instance.to_owned());
    let version_part = base
        .split_once('-')
        .map(|(a, _)| a.to_owned())
        .unwrap_or(base);
    let mut it = version_part.split('.');
    let _ = it.next(); // "1"
    let minor = it.next().and_then(|x| x.parse::<i32>().ok());
    let patch = it.next().and_then(|x| x.parse::<i32>().ok()).unwrap_or(0);
    match minor {
        Some(m) if m > 20 || (m == 20 && patch >= 5) => (21, 25, 21),
        Some(m) if m >= 18 => (17, 21, 17),
        Some(17) => (16, 17, 16),
        _ => (8, 15, 8),
    }
}

#[cfg(target_os = "windows")]
trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}

#[cfg(target_os = "windows")]
impl NoWindow for Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000)
    }
}

#[cfg(not(target_os = "windows"))]
trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}

#[cfg(not(target_os = "windows"))]
impl NoWindow for Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        self
    }
}
