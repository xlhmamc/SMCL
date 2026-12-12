//! 导出可复用启动脚本：把当前实例的完整启动命令写成 .sh / .bat。

use std::path::{Path, PathBuf};

use crate::services::launch::LaunchPlan;

fn sh_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_owned();
    }
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "_-./:=+@%,".contains(c))
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', r"'\''"))
}

fn bat_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('%', "%%").replace('"', "\"\""))
}

/// 生成脚本；Unix 下附带可执行权限。
pub fn export(plan: &LaunchPlan, dir: &Path, name: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建目录失败: {e}"))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");

    if cfg!(target_os = "windows") {
        let path = dir.join(format!("{name}-{stamp}.bat"));
        let mut text = String::from("@echo off\r\n");
        text.push_str("rem 由 SMCL 生成：直接运行即可用相同参数启动本实例\r\n");
        text.push_str(&format!("cd /d {}\r\n", bat_quote(&plan.cwd.to_string_lossy())));
        text.push_str(&bat_quote(&plan.java));
        for arg in &plan.args {
            text.push(' ');
            text.push_str(&bat_quote(arg));
        }
        text.push_str("\r\nif errorlevel 1 pause\r\n");
        std::fs::write(&path, text).map_err(|e| format!("写入脚本失败: {e}"))?;
        Ok(path)
    } else {
        let path = dir.join(format!("{name}-{stamp}.sh"));
        let mut text = String::from("#!/bin/sh\n");
        text.push_str("# 由 SMCL 生成：直接运行即可用相同参数启动本实例\n");
        text.push_str(&format!(
            "cd {} || exit 1\n",
            sh_quote(&plan.cwd.to_string_lossy())
        ));
        text.push_str("exec ");
        text.push_str(&sh_quote(&plan.java));
        for arg in &plan.args {
            text.push(' ');
            text.push_str(&sh_quote(arg));
        }
        text.push('\n');
        std::fs::write(&path, text).map_err(|e| format!("写入脚本失败: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(&path) {
                let mut perms = meta.permissions();
                perms.set_mode(0o755);
                let _ = std::fs::set_permissions(&path, perms);
            }
        }
        Ok(path)
    }
}
