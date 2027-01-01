//! 配置持久化：`config.json` 与实例级 `instance_settings.json`。
//!
//! 字段名保持原版 PascalCase 结构，已有的配置文件可直接沿用。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountModel {
    #[serde(rename = "Username")]
    pub username: String,
    #[serde(rename = "Uuid")]
    pub uuid: String,
    #[serde(rename = "AccessToken")]
    pub access_token: String,
    #[serde(rename = "AccountType")]
    pub account_type: String,
    #[serde(rename = "YggdrasilServerUrl")]
    pub yggdrasil_server_url: Option<String>,
    #[serde(rename = "SkinPath")]
    pub skin_path: Option<String>,
    /// 正版（Microsoft）刷新令牌；离线/外置账户为空
    #[serde(rename = "RefreshToken")]
    pub refresh_token: String,
    /// Minecraft 访问令牌过期时间（Unix 秒），0 = 未知
    #[serde(rename = "TokenExpiresAt")]
    pub token_expires_at: i64,
}

impl Default for AccountModel {
    fn default() -> Self {
        Self {
            username: String::new(),
            uuid: String::new(),
            access_token: "0".to_owned(),
            account_type: "离线账户".to_owned(),
            yggdrasil_server_url: None,
            skin_path: None,
            refresh_token: String::new(),
            token_expires_at: 0,
        }
    }
}

impl AccountModel {
    pub fn offline(name: &str) -> Self {
        Self {
            username: name.to_owned(),
            uuid: generate_offline_uuid(name),
            access_token: "0".to_owned(),
            account_type: "离线账户".to_owned(),
            yggdrasil_server_url: None,
            skin_path: None,
            refresh_token: String::new(),
            token_expires_at: 0,
        }
    }

    /// 正版（Microsoft）账户
    pub fn is_msa(&self) -> bool {
        self.account_type == "正版账户"
    }

    /// 账户类型的展示短名
    pub fn kind_label(&self) -> &'static str {
        if self.is_offline() {
            "离线账户"
        } else if self.is_msa() {
            "正版账户"
        } else {
            "外置登录"
        }
    }

    pub fn is_offline(&self) -> bool {
        self.account_type == "离线账户"
    }

    /// 启动时传给 --userType 的值
    pub fn user_type(&self) -> &'static str {
        if self.is_offline() { "Legacy" } else { "msa" }
    }
}

fn empty_game_roots() -> Vec<String> {
    Vec::new()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    #[serde(rename = "MinecraftRoot")]
    pub minecraft_root: String,
    /// 已登记的 Minecraft 游戏根目录；`MinecraftRoot` 始终表示当前选中目录。
    /// 使用 Vec 保持与旧版单根目录配置兼容，并允许用户在设置页切换。
    #[serde(rename = "MinecraftRoots", default = "empty_game_roots")]
    pub minecraft_roots: Vec<String>,
    #[serde(rename = "SelectedGameVersion")]
    pub selected_game_version: Option<String>,
    #[serde(rename = "SelectedJavaPath")]
    pub selected_java_path: Option<String>,
    #[serde(rename = "MaxMemory")]
    pub max_memory: String,
    #[serde(rename = "IsSimplifiedLogEnabled")]
    pub is_simplified_log_enabled: bool,
    #[serde(rename = "Accounts")]
    pub accounts: Vec<AccountModel>,
    #[serde(rename = "SelectedAccountUuid")]
    pub selected_account_uuid: Option<String>,
    #[serde(rename = "VersionIsolationIndex")]
    pub version_isolation_index: i32,
    #[serde(rename = "JvmArgs")]
    pub jvm_args: String,
    #[serde(rename = "DownloadSourceIndex")]
    pub download_source_index: i32,
    #[serde(rename = "MaxDownloadThreads")]
    pub max_download_threads: i32,
    #[serde(rename = "GameLaunchBehaviorIndex")]
    pub game_launch_behavior_index: i32,
    #[serde(rename = "AutoOpenConsole")]
    pub auto_open_console: bool,
    #[serde(rename = "AutoCheckUpdates")]
    pub auto_check_updates: bool,
    #[serde(rename = "HideInheritedVanilla")]
    pub hide_inherited_vanilla: bool,
    /// 新增：减少动态效果（背景呼吸、弹窗入场、按下缩放）
    #[serde(rename = "ReduceMotion")]
    pub reduce_motion: bool,
    /// 新增：记住窗口尺寸
    #[serde(rename = "WindowWidth")]
    pub window_width: f32,
    #[serde(rename = "WindowHeight")]
    pub window_height: f32,

    // ---- 网络与下载 ----
    /// 版本清单来源：-1 跟随下载源，0 BMCLAPI，1 MCBBS，2 官方
    #[serde(rename = "ManifestSourceIndex")]
    pub manifest_source_index: i32,
    /// Modrinth 接口源：0 自动（官方优先，失败回退 MCIM），1 仅官方，2 镜像优先（MCIM）
    #[serde(rename = "ModrinthSourceIndex")]
    pub modrinth_source_index: i32,
    /// Modrinth 文件 CDN 自定义加速前缀（替换 https://cdn.modrinth.com；空 = 不使用）
    #[serde(rename = "ModrinthCdnPrefix")]
    pub modrinth_cdn_prefix: String,
    /// 下载限速 KB/s，0 = 不限
    #[serde(rename = "DownloadSpeedLimit")]
    pub download_speed_limit: i32,
    /// HTTP 代理，例如 http://127.0.0.1:7890；空 = 不使用代理
    #[serde(rename = "ProxyUrl")]
    pub proxy_url: String,

    // ---- 启动与界面 ----
    /// 切换实例时按推荐版本自动选择 Java
    #[serde(rename = "AutoSelectJava")]
    pub auto_select_java: bool,
    /// 界面缩放（0.8 ~ 1.5）
    #[serde(rename = "UiScale")]
    pub ui_scale: f32,
    /// 控制台保留的最大行数
    #[serde(rename = "LogLines")]
    pub log_lines: i32,
    /// 日志文件保留天数（0 = 永久）
    #[serde(rename = "LogRetentionDays")]
    pub log_retention_days: i32,
    /// 启动时检查启动器更新（GitHub Release）
    #[serde(rename = "CheckLauncherUpdate")]
    pub check_launcher_update: bool,
    /// 点击光效（窗口内任意位置）
    #[serde(rename = "ClickEffect")]
    pub click_effect: bool,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        let root = base_dir().join(".minecraft").to_string_lossy().into_owned();
        Self {
            minecraft_root: root.clone(),
            minecraft_roots: vec![root],
            selected_game_version: None,
            selected_java_path: None,
            max_memory: "4096".to_owned(),
            is_simplified_log_enabled: false,
            accounts: Vec::new(),
            selected_account_uuid: None,
            version_isolation_index: 0,
            jvm_args: String::new(),
            download_source_index: 0,
            max_download_threads: 6,
            game_launch_behavior_index: 0,
            auto_open_console: false,
            auto_check_updates: true,
            hide_inherited_vanilla: true,
            reduce_motion: false,
            window_width: 1180.0,
            window_height: 780.0,
            manifest_source_index: -1,
            modrinth_source_index: 0,
            modrinth_cdn_prefix: String::new(),
            download_speed_limit: 0,
            proxy_url: String::new(),
            auto_select_java: true,
            ui_scale: 1.0,
            log_lines: 2000,
            log_retention_days: 7,
            check_launcher_update: true,
            click_effect: true,
        }
    }
}

impl LauncherConfig {
    /// 将旧版单根目录配置迁移为目录列表，并清理空值/重复项。
    /// 返回值表示配置是否发生了变化，调用方可据此持久化迁移结果。
    pub fn normalize_game_roots(&mut self) -> bool {
        let before = self.minecraft_roots.clone();
        let active = self.minecraft_root.trim().to_owned();
        let mut roots = Vec::new();
        for root in self.minecraft_roots.iter().chain(std::iter::once(&active)) {
            let root = root.trim();
            if root.is_empty() {
                continue;
            }
            let duplicate = roots.iter().any(|item: &String| {
                if cfg!(windows) {
                    item.eq_ignore_ascii_case(root)
                } else {
                    item == root
                }
            });
            if !duplicate {
                roots.push(root.to_owned());
            }
        }
        if roots.is_empty() {
            roots.push(base_dir().join(".minecraft").to_string_lossy().into_owned());
        }
        if !roots.iter().any(|root| {
            if cfg!(windows) {
                root.eq_ignore_ascii_case(&self.minecraft_root)
            } else {
                root == &self.minecraft_root
            }
        }) {
            self.minecraft_root = roots[0].clone();
        }
        let changed = before != roots || self.minecraft_root != active;
        self.minecraft_roots = roots;
        changed
    }

    fn same_root(a: &str, b: &str) -> bool {
        if cfg!(windows) {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    }

    /// 返回当前目录是否已登记。
    pub fn has_game_root(&self, root: &str) -> bool {
        self.minecraft_roots.iter().any(|item| Self::same_root(item, root))
    }

    /// 登记一个游戏根目录。返回值表示列表是否发生变化。
    pub fn add_game_root(&mut self, root: impl Into<String>) -> bool {
        let root = root.into().trim().to_owned();
        if root.is_empty() || self.has_game_root(&root) {
            return false;
        }
        self.minecraft_roots.push(root);
        true
    }

    /// 移除已登记的目录；不会删除磁盘上的任何文件。
    /// 当前目录不能被直接移除，调用方应先切换到另一个目录。
    pub fn remove_game_root(&mut self, root: &str) -> bool {
        // 当前目录必须先切换，避免界面仍在使用已移除的根目录。
        if self.minecraft_roots.len() <= 1
            || !self.has_game_root(root)
            || Self::same_root(root, &self.minecraft_root)
        {
            return false;
        }
        self.minecraft_roots.retain(|item| {
            if cfg!(windows) {
                !item.eq_ignore_ascii_case(root)
            } else {
                item != root
            }
        });
        true
    }

    /// 生效内存（MB）：非法值回落到 4096。
    pub fn memory_mb(&self) -> i64 {
        self.max_memory.trim().parse::<i64>().unwrap_or(4096).max(512)
    }

    /// 版本清单实际使用的来源索引。
    pub fn manifest_source(&self) -> i32 {
        if self.manifest_source_index < 0 {
            self.download_source_index
        } else {
            self.manifest_source_index
        }
    }

    pub fn threads(&self) -> usize {
        self.max_download_threads.clamp(1, 64) as usize
    }

    pub fn isolated(&self) -> bool {
        self.version_isolation_index == 0
    }

    pub fn selected_account(&self) -> Option<&AccountModel> {
        if let Some(uuid) = &self.selected_account_uuid {
            if let Some(a) = self.accounts.iter().find(|a| &a.uuid == uuid) {
                return Some(a);
            }
        }
        self.accounts.first()
    }

    /// 指定实例的 mods 目录（考虑版本隔离）。
    pub fn mods_dir(&self, instance: &str) -> PathBuf {
        let root = PathBuf::from(&self.minecraft_root);
        if self.isolated() {
            root.join("versions").join(instance).join("mods")
        } else {
            root.join("mods")
        }
    }

    /// 指定实例的游戏工作目录。
    pub fn game_dir(&self, instance: &str) -> PathBuf {
        let root = PathBuf::from(&self.minecraft_root);
        if self.isolated() {
            root.join("versions").join(instance)
        } else {
            root
        }
    }
}

/// 启动器数据目录：优先便携式（可执行文件同级），不可写时回落到系统用户配置目录。
pub fn base_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .filter(|p| p.exists())
            .unwrap_or_else(|| {
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
            });
        if is_writable(&exe_dir) {
            exe_dir
        } else {
            let fallback = user_config_dir();
            let _ = std::fs::create_dir_all(&fallback);
            eprintln!(
                "[config] {} 不可写，改用用户配置目录 {}",
                exe_dir.display(),
                fallback.display()
            );
            fallback
        }
    })
    .clone()
}

fn is_writable(dir: &PathBuf) -> bool {
    let probe = dir.join(".smcl-write-test");
    match std::fs::write(&probe, b"1") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn user_config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("SMCL");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("SMCL");
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("smcl");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("smcl");
    }
    PathBuf::from(".smcl")
}

pub fn config_path() -> PathBuf {
    base_dir().join("config.json")
}

pub fn log_dir() -> PathBuf {
    base_dir().join("logs")
}

pub fn service_log_path() -> PathBuf {
    log_dir().join("forge-install.log")
}

pub fn load() -> LauncherConfig {
    let path = config_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        match serde_json::from_str::<LauncherConfig>(&text) {
            Ok(mut cfg) => {
                if cfg.normalize_game_roots() {
                    // 将旧版 MinecraftRoot 迁移为目录列表；只写配置，不触碰游戏文件。
                    save(&cfg);
                }
                return cfg;
            }
            Err(e) => eprintln!("[config] 解析失败 {path:?}: {e}，回退到默认配置"),
        }
    }
    LauncherConfig::default()
}

pub fn save(cfg: &LauncherConfig) {
    let path = config_path();
    match serde_json::to_string_pretty(cfg) {
        Ok(json) => {
            if let Err(e) = std::fs::write(&path, json) {
                eprintln!("[config] 写入失败 {path:?}: {e}");
            }
        }
        Err(e) => eprintln!("[config] 序列化失败: {e}"),
    }
}

/// 标准离线 UUID：MD5("OfflinePlayer:<name>") 强制 v3 位。
pub fn generate_offline_uuid(username: &str) -> String {
    let digest = md5::compute(format!("OfflinePlayer:{username}").as_bytes());
    let mut b = digest.0;
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex = b
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join("");
    hex
}

// ---------------- 实例级配置 ----------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct InstanceConfig {
    #[serde(rename = "UseCustomSettings")]
    pub use_custom_settings: bool,
    #[serde(rename = "CustomMemory")]
    pub custom_memory: i32,
    #[serde(rename = "CustomJvmArgs")]
    pub custom_jvm_args: String,
    #[serde(rename = "CustomMcArgs")]
    pub custom_mc_args: String,
    /// JVM 参数预设：custom / g1 / zgc / vanilla
    #[serde(rename = "JvmPreset")]
    pub jvm_preset: String,
    /// 游戏窗口宽度（0 = 使用游戏内设置）
    #[serde(rename = "WindowWidth")]
    pub window_width: i32,
    #[serde(rename = "WindowHeight")]
    pub window_height: i32,
    #[serde(rename = "Fullscreen")]
    pub fullscreen: bool,
}

impl Default for InstanceConfig {
    fn default() -> Self {
        Self {
            use_custom_settings: false,
            custom_memory: 4096,
            custom_jvm_args: String::new(),
            custom_mc_args: String::new(),
            jvm_preset: "g1".to_owned(),
            window_width: 0,
            window_height: 0,
            fullscreen: false,
        }
    }
}

pub fn instance_config_path(minecraft_root: &str, instance: &str) -> PathBuf {
    PathBuf::from(minecraft_root)
        .join("versions")
        .join(instance)
        .join("instance_settings.json")
}

pub fn load_instance_config(minecraft_root: &str, instance: &str) -> InstanceConfig {
    let path = instance_config_path(minecraft_root, instance);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_instance_config(minecraft_root: &str, instance: &str, cfg: &InstanceConfig) {
    let path = instance_config_path(minecraft_root, instance);
    if !path.parent().map(|p| p.exists()).unwrap_or(false) {
        return; // 实例目录不存在时不写文件
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(path, json);
    }
}

/// 追加服务日志（Forge 安装、下载诊断），超过 5MB 轮转。
pub fn append_service_log(source: &str, level: &str, message: &str) {
    use std::io::Write;
    let path = service_log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let line = format!(
        "[{}] [{}/{}] {}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        source,
        level,
        message
    );
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 5 * 1024 * 1024 {
            let _ = std::fs::rename(&path, path.with_extension("log.old"));
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::LauncherConfig;

    #[test]
    fn old_single_root_config_migrates_to_root_list() {
        let mut cfg: LauncherConfig = serde_json::from_str(
            r#"{
                "MinecraftRoot": "/games/.minecraft",
                "SelectedGameVersion": "1.20.1"
            }"#,
        )
        .expect("旧配置应可解析");
        assert!(cfg.minecraft_roots.is_empty());
        assert!(cfg.normalize_game_roots());
        assert_eq!(cfg.minecraft_roots, vec!["/games/.minecraft"]);
        assert_eq!(cfg.minecraft_root, "/games/.minecraft");
    }

    #[test]
    fn game_root_list_deduplicates_and_keeps_active_root() {
        let mut cfg = LauncherConfig::default();
        cfg.minecraft_root = "/games/active".to_owned();
        cfg.minecraft_roots = vec![
            "/games/other".to_owned(),
            "/games/other".to_owned(),
            " ".to_owned(),
        ];
        cfg.normalize_game_roots();
        assert_eq!(cfg.minecraft_roots, vec!["/games/other", "/games/active"]);
        assert!(cfg.has_game_root("/games/active"));
        assert!(cfg.add_game_root("/games/new"));
        assert!(!cfg.add_game_root("/games/new"));
        assert!(cfg.remove_game_root("/games/new"));
        assert!(!cfg.remove_game_root("/games/active"));
    }
}
