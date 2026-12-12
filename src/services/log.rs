//! 日志模型：控制台行、级别配色与文件落盘。

use eframe::egui::Color32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

impl LogLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
            Self::Fatal => "FATAL",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_uppercase().as_str() {
            "TRACE" => Some(Self::Trace),
            "DEBUG" => Some(Self::Debug),
            "INFO" => Some(Self::Info),
            "WARN" | "WARNING" => Some(Self::Warn),
            "ERROR" => Some(Self::Error),
            "FATAL" => Some(Self::Fatal),
            _ => None,
        }
    }

    /// 浅色日志面板上的语义用色（仅文字）。
    pub fn color(&self, is_mc: bool) -> Color32 {
        match self {
            Self::Trace => Color32::from_rgb(0x8a, 0x97, 0xa3),
            Self::Debug => Color32::from_rgb(0x45, 0x53, 0x62),
            Self::Info => {
                if is_mc {
                    Color32::from_rgb(0x2f, 0x7d, 0x32)
                } else {
                    Color32::from_rgb(0x15, 0x65, 0xc0)
                }
            }
            Self::Warn => Color32::from_rgb(0xa4, 0x76, 0x1a),
            Self::Error | Self::Fatal => Color32::from_rgb(0xa3, 0x3b, 0x3b),
        }
    }
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub time: String,
    pub source: String,
    pub level: LogLevel,
    pub message: String,
    pub is_mc: bool,
}

impl LogLine {
    pub fn new(message: impl Into<String>, source: &str, level: LogLevel, is_mc: bool) -> Self {
        Self {
            time: crate::services::system::format_timestamp(),
            source: source.to_owned(),
            level,
            message: message.into(),
            is_mc,
        }
    }

    pub fn launcher(message: impl Into<String>) -> Self {
        Self::new(message, "@.Launcher.main", LogLevel::Info, false)
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self::new(message, "@.Launcher.main", LogLevel::Error, false)
    }

    pub fn formatted(&self) -> String {
        let m = &self.message;
        if self.source.is_empty() || m.starts_with(" - ") || m.starts_with("   ") {
            return format!("[{}] {}", self.time, m);
        }
        if self.is_mc {
            format!("[{}] [{}/{}]: {}", self.time, self.source, self.level.as_str(), m)
        } else {
            format!("[{}] [{}/{}] {}", self.time, self.source, self.level.as_str(), m)
        }
    }

    /// 解析 Minecraft 输出行：`[12:34:56] [Client thread/INFO]: message`
    pub fn parse_mc(raw: &str) -> Self {
        let mut source = "Minecraft".to_owned();
        let mut level = LogLevel::Info;
        let mut message = raw.to_owned();

        if let Some(open) = raw.find('[') {
            if let Some(close_rel) = raw[open..].find(']') {
                let inner = &raw[open + 1..open + close_rel];
                if let Some((src, lvl)) = inner.rsplit_once('/') {
                    source = src.trim().to_owned();
                    if let Some(parsed) = LogLevel::parse(lvl.trim().trim_end_matches(':')) {
                        level = parsed;
                    }
                    let rest = &raw[open + close_rel + 1..];
                    let rest = rest.trim_start_matches(':').trim_start();
                    if !rest.is_empty() {
                        message = rest.to_owned();
                    }
                }
            }
        }
        Self::new(message, &source, level, true)
    }
}

/// 追加启动器主日志（smcl-latest.log）。
pub fn append_main_log(lines: &[LogLine]) {
    use std::io::Write;
    if lines.is_empty() {
        return;
    }
    let path = crate::services::config::base_dir().join("smcl-latest.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 8 * 1024 * 1024 {
            let _ = std::fs::remove_file(&path);
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        for l in lines {
            let _ = writeln!(f, "{}", l.formatted());
        }
    }
}
