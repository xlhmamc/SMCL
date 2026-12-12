//! 崩溃诊断：读取最新的 crash-report 或 latest.log，按特征给出中文建议。
//!
//! 规则类别参考 HMCL 的 CrashReportAnalyzer（GPL-3.0）思路，文本与本项目实现均为重写。

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Finding {
    pub title: String,
    pub advice: String,
    pub evidence: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CrashAnalysis {
    pub source: String,
    pub modified: String,
    pub findings: Vec<Finding>,
    pub excerpt: Vec<String>,
}

struct Rule {
    needles: &'static [&'static str],
    title: &'static str,
    advice: &'static str,
}

const RULES: &[Rule] = &[
    Rule {
        needles: &["outofmemoryerror", "insufficient memory for the java runtime"],
        title: "内存不足",
        advice: "在「实例设置 → 最大内存」调高分配（建议 4–8 GB，且不超过物理内存的 70%），或关闭其他占用内存的程序后重试。",
    },
    Rule {
        needles: &["unsupportedclassversionerror"],
        title: "Java 版本过低",
        advice: "该版本/模组需要更高版本的 Java。请换用匹配的运行时（1.17 起需要 Java 16+，1.18–1.20.4 用 Java 17，1.20.5+ 用 Java 21）。",
    },
    Rule {
        needles: &["could not reserve enough space", "invalid maximum heap size"],
        title: "内存参数超出 JVM 能力",
        advice: "常见于 32 位 Java 或设置值超过可用内存。请换成 64 位 Java 并降低最大内存。",
    },
    Rule {
        needles: &["pixel format not accelerated", "does not appear to support opengl", "glxbadfbconfig", "couldn't set pixel format"],
        title: "显卡驱动 / OpenGL 不支持",
        advice: "更新显卡驱动；虚拟机或远程桌面环境可尝试系统自带的软件渲染（llvmpipe）。也可调低游戏内画质与资源包分辨率。",
    },
    Rule {
        needles: &["found a duplicate mod", "found duplicate mods"],
        title: "存在重复模组",
        advice: "同一模组存在多个 jar（例如 fabric-api 与旧版本并存）。保留一个版本后重试，可先用「模组管理」禁用其余条目。",
    },
    Rule {
        needles: &["modresolutionexception", "missing or unsupported mandatory dependencies"],
        title: "模组依赖缺失或冲突",
        advice: "按日志里的缺失项补齐前置模组，并确认所有模组都支持当前游戏版本与加载器。",
    },
    Rule {
        needles: &["nosuchmethoderror", "noclassdeffounderror"],
        title: "模组或加载器不兼容",
        advice: "通常是模组与加载器/游戏版本不匹配，或安装文件损坏。可尝试升级加载器、移除最近加入的模组，或做一次完整性修复。",
    },
    Rule {
        needles: &["sha1 digest error", "signer information does not match"],
        title: "游戏核心文件被修改",
        advice: "核心库或客户端 Jar 与官方校验值不一致。请在「游戏配置 → 实例维护」执行完整性检查与修复。",
    },
    Rule {
        needles: &["zip end header not found", "zip exception", "invalid distance too far back"],
        title: "jar 文件损坏",
        advice: "登录器的客户端 Jar 或某个模组文件已损坏（下载中断/不完整）。请执行「完整性检查 → 修复缺失」，或在模组管理里重新下载出错的模组。",
    },
    Rule {
        needles: &["filealreadyexistsexception"],
        title: "目标文件已存在",
        advice: "某个模组试图创建已存在的文件。按报错路径删除该文件后重试。",
    },
    Rule {
        needles: &["could not execute entrypoint stage"],
        title: "Fabric 模组初始化崩溃",
        advice: "日志中会标注具体模组 id。先禁用该模组确认问题，再检查它是否与当前 Fabric Loader 版本兼容。",
    },
    Rule {
        needles: &["failed to create mod instance", "loaderexceptionmodcrash"],
        title: "模组加载时抛出异常",
        advice: "按日志中的模组名逐个排查，常见原因是模组版本与游戏版本不符或缺少前置。",
    },
    Rule {
        needles: &["openj9"],
        title: "OpenJ9 不受支持",
        advice: "Minecraft 与多数模组依赖 HotSpot JVM，请改用 Temurin / Zulu 等 HotSpot 运行时。",
    },
    Rule {
        needles: &["manually triggered debug crash"],
        title: "手动触发的调试崩溃",
        advice: "这是通过 F3+C 主动触发的崩溃，不是故障。",
    },
];

fn newest_file(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        let Ok(time) = meta.modified() else { continue };
        if best.as_ref().map(|(t, _)| time > *t).unwrap_or(true) {
            best = Some((time, p));
        }
    }
    best.map(|(_, p)| p)
}

fn collect_evidence(text_lower: &str, text_lines: &[&str], needle: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, line) in text_lines.iter().enumerate() {
        if line.to_lowercase().contains(needle) && out.len() < 3 {
            let start = i.saturating_sub(1);
            let end = (i + 3).min(text_lines.len());
            for l in &text_lines[start..end] {
                let trimmed = l.trim();
                if !trimmed.is_empty() && out.len() < 6 && !out.iter().any(|x| x == trimmed) {
                    out.push(trimmed.chars().take(200).collect());
                }
            }
        }
    }
    let _ = text_lower;
    out
}

/// 分析实例目录下最新的崩溃报告或日志。
pub fn analyze(game_dir: &Path) -> Option<CrashAnalysis> {
    let crash_dir = game_dir.join("crash-reports");
    let log_file = game_dir.join("logs").join("latest.log");

    let mut candidate: Option<(PathBuf, &'static str)> = None;
    let crash = newest_file(&crash_dir);
    let log_meta = std::fs::metadata(&log_file).ok();

    match (&crash, &log_meta) {
        (Some(c), Some(l)) => {
            let c_time = std::fs::metadata(c).and_then(|m| m.modified()).ok();
            let l_time = l.modified().ok();
            if c_time > l_time {
                candidate = Some((c.clone(), "崩溃报告"));
            } else {
                candidate = Some((log_file.clone(), "游戏日志"));
            }
        }
        (Some(c), None) => candidate = Some((c.clone(), "崩溃报告")),
        (None, Some(_)) => candidate = Some((log_file.clone(), "游戏日志")),
        (None, None) => return None,
    }

    let (path, kind) = candidate?;
    let meta = std::fs::metadata(&path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| {
            chrono::DateTime::from_timestamp(d.as_secs() as i64, 0)
                .map(|dt| {
                    dt.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default();

    // 只读尾部 2MB，避免超大日志占用内存
    let data = std::fs::read(&path).ok()?;
    let slice = if data.len() > 2 * 1024 * 1024 {
        &data[data.len() - 2 * 1024 * 1024..]
    } else {
        &data[..]
    };
    let text = String::from_utf8_lossy(slice);
    let lower = text.to_lowercase();
    let lines: Vec<&str> = text.lines().collect();

    let mut findings = Vec::new();
    for rule in RULES {
        let hit = rule.needles.iter().find(|n| lower.contains(**n));
        if let Some(needle) = hit {
            findings.push(Finding {
                title: rule.title.to_owned(),
                advice: rule.advice.to_owned(),
                evidence: collect_evidence(&lower, &lines, needle),
            });
        }
    }

    // 摘要：Description 行 + 前若干条 at 栈帧
    let mut excerpt = Vec::new();
    for line in &lines {
        let t = line.trim();
        if (t.starts_with("Description:") || t.starts_with("-- ") || t.contains("Exception"))
            && excerpt.len() < 8
        {
            excerpt.push(t.chars().take(220).collect());
        }
    }
    if excerpt.is_empty() {
        for line in lines.iter().rev().take(6).rev() {
            let t = line.trim();
            if !t.is_empty() {
                excerpt.push(t.chars().take(220).collect());
            }
        }
    }

    if findings.is_empty() {
        findings.push(Finding {
            title: "未匹配到已知故障模式".to_owned(),
            advice: "请查看完整崩溃报告；也可以先执行「完整性检查」并更新显卡驱动、加载器与可疑模组后重试。".to_owned(),
            evidence: Vec::new(),
        });
    }

    Some(CrashAnalysis {
        source: format!("{kind}：{}", path.display()),
        modified,
        findings,
        excerpt,
    })
}
