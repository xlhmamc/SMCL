//! 存档管理：列出存档（读取 level.dat）、备份为 zip、删除。

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::services::nbt;

#[derive(Clone, Debug)]
pub struct WorldInfo {
    pub dir: PathBuf,
    pub folder: String,
    pub name: String,
    pub game_mode: String,
    pub version: String,
    pub last_played: Option<i64>,
    pub size: u64,
    pub icon: Option<Vec<u8>>,
    pub locked: bool,
}

fn game_mode_name(v: i64) -> &'static str {
    match v {
        0 => "生存",
        1 => "创造",
        2 => "冒险",
        3 => "旁观",
        _ => "未知",
    }
}

fn walk_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            match e.metadata() {
                Ok(m) if m.is_dir() => stack.push(p),
                Ok(m) => total += m.len(),
                Err(_) => {}
            }
        }
    }
    total
}

/// 扫描 saves 目录（level.dat 缺失的目录会被跳过）。
pub fn list(saves_dir: &Path) -> Vec<WorldInfo> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(saves_dir) else {
        return out;
    };
    for e in entries.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let level = dir.join("level.dat");
        if !level.is_file() {
            continue;
        }
        let folder = e.file_name().to_string_lossy().into_owned();
        let mut name = folder.clone();
        let mut game_mode = "未知".to_owned();
        let mut version = String::new();
        let mut last_played = None;

        if let Ok(root) = nbt::parse_file(&level) {
            if let Some(data) = root.get("Data") {
                if let Some(n) = data.get("LevelName").and_then(|v| v.as_str()) {
                    if !n.trim().is_empty() {
                        name = n.to_owned();
                    }
                }
                if let Some(g) = data.get("GameType").and_then(|v| v.as_i64()) {
                    game_mode = game_mode_name(g).to_owned();
                }
                if let Some(v) = data.get("Version").and_then(|v| v.get("Name")) {
                    if let Some(s) = v.as_str() {
                        version = s.to_owned();
                    }
                }
                last_played = data.get("LastPlayed").and_then(|v| v.as_i64());
            }
        }

        let icon = std::fs::read(dir.join("icon.png")).ok().filter(|d| !d.is_empty());
        let locked = dir.join("session.lock").is_file();

        out.push(WorldInfo {
            size: walk_size(&dir),
            dir,
            folder,
            name,
            game_mode,
            version,
            last_played,
            icon,
            locked,
        });
    }
    out.sort_by(|a, b| b.last_played.unwrap_or(0).cmp(&a.last_played.unwrap_or(0)));
    out
}

pub fn format_last_played(ts: Option<i64>) -> String {
    let Some(ms) = ts else {
        return "未知".to_owned();
    };
    let secs = ms / 1000;
    match chrono::DateTime::from_timestamp(secs, 0) {
        Some(dt) => dt
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        None => "未知".to_owned(),
    }
}

pub fn human_size(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.2} GB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// 备份存档目录为 zip（放在 `<game_dir>/backups`）。
pub fn backup(world: &WorldInfo, game_dir: &Path) -> Result<PathBuf, String> {
    let backups = game_dir.join("backups");
    std::fs::create_dir_all(&backups).map_err(|e| format!("创建备份目录失败: {e}"))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let base = format!("{stamp}_{}", world.folder);
    let mut target = backups.join(format!("{base}.zip"));
    let mut index = 1;
    while target.exists() && index < 256 {
        target = backups.join(format!("{base} {index}.zip"));
        index += 1;
    }

    let file = std::fs::File::create(&target).map_err(|e| format!("创建备份失败: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let mut stack = vec![world.dir.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            // 跳过会话锁与备份自身
            let name = e.file_name().to_string_lossy().into_owned();
            if name == "session.lock" {
                continue;
            }
            let Ok(rel) = path.strip_prefix(&world.dir) else {
                continue;
            };
            let entry_name = format!(
                "{}/{}",
                world.folder,
                rel.to_string_lossy().replace('\\', "/")
            );
            if zip.start_file(entry_name, options).is_err() {
                continue;
            }
            if let Ok(data) = std::fs::read(&path) {
                let _ = zip.write_all(&data);
            }
        }
    }
    zip.finish().map_err(|e| format!("写入备份失败: {e}"))?;
    Ok(target)
}

pub fn delete(world: &WorldInfo) -> Result<(), String> {
    std::fs::remove_dir_all(&world.dir).map_err(|e| format!("删除存档失败: {e}"))
}
