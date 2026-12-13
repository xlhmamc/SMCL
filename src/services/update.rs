//! 启动器自更新检查：读取 GitHub Release，比较版本号。

use serde_json::Value;

use crate::services::http;

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub notes: String,
    pub published: String,
}

fn parse_version(text: &str) -> Vec<u64> {
    text.trim()
        .trim_start_matches('v')
        .split(['.', '-', '+'])
        .filter_map(|p| p.parse::<u64>().ok())
        .collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    let (a, b) = (parse_version(latest), parse_version(current));
    for i in 0..a.len().max(b.len()) {
        let x = *a.get(i).unwrap_or(&0);
        let y = *b.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// 查询最新 Release；有更新时返回版本信息。
pub fn check() -> Result<Option<UpdateInfo>, String> {
    let url = "https://api.github.com/repos/xlhmamc/SMCL/releases/latest";
    let v: Value = http::get_json_quick(url)?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or_else(|| "响应缺少 tag_name".to_owned())?;
    let current = env!("CARGO_PKG_VERSION");
    if !is_newer(tag, current) {
        return Ok(None);
    }
    Ok(Some(UpdateInfo {
        version: tag.trim_start_matches('v').to_owned(),
        url: v
            .get("html_url")
            .and_then(|t| t.as_str())
            .unwrap_or("https://github.com/xlhmamc/SMCL/releases/latest")
            .to_owned(),
        notes: v
            .get("body")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .chars()
            .take(600)
            .collect(),
        published: v
            .get("published_at")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .chars()
            .take(10)
            .collect(),
    }))
}

/// 当前平台对应的发布资产名。
pub fn platform_asset_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "smcl-windows-x86_64.zip"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "smcl-macos-aarch64.tar.gz"
        } else {
            "smcl-macos-x86_64.tar.gz"
        }
    } else {
        "smcl-linux-x86_64.tar.gz"
    }
}
