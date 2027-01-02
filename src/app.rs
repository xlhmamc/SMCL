//! 应用外壳：状态、后台事件总线、顶栏 / 底部导航 / 背景 / 提示 / 弹窗调度。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, atomic::AtomicBool};

use eframe::egui::{
    self, Align, Align2, Color32, Id, Layout, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2,
};

use crate::paint;
use crate::services::config::{self, LauncherConfig};
use crate::services::download::ManifestItem;
use crate::services::launch::RunningGame;
use crate::services::log::{LogLevel, LogLine};
use crate::services::modrinth;
use crate::services::mods::CompatReport;
use crate::services::{java, mods, system};
use crate::theme::*;
use crate::widgets;

// ---------------------------------------------------------------- 页面与状态

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Download,
    Instance,
    Settings,
    Accounts,
}

impl Page {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Home => "主页",
            Self::Download => "下载",
            Self::Instance => "实例",
            Self::Settings => "设置",
            Self::Accounts => "账户",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DlTab {
    Minecraft,
    Mods,
    Modpack,
    Java,
}

#[derive(Clone)]
pub struct ModRow {
    pub file_name: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub size: u64,
    pub project_id: String,
    pub icon: Option<String>,
}

pub struct BrowseHit {
    pub hit: modrinth::SearchHit,
    pub icon: Option<String>,
}

pub struct DetailState {
    pub project_id: String,
    pub mc: String,
    pub title: String,
    pub description: String,
    pub icon: Option<String>,
    pub groups: Vec<modrinth::VersionGroup>,
    pub expanded: Vec<bool>,
    pub selected: Option<modrinth::ModVersion>,
    pub loading: bool,
    pub installing: bool,
    pub status: String,
}

impl DetailState {
    pub fn current_mc(&self) -> &str {
        &self.mc
    }
}

pub struct LoginForm {
    pub username: String,
    pub password: String,
    pub error: String,
    pub busy: bool,
}

/// 正版（Microsoft）登录弹窗状态
#[derive(Clone, Debug)]
pub struct MsLoginState {
    /// true = 已打开浏览器，正在等回跳
    pub waiting: bool,
    pub error: String,
    /// 生成好的授权链接（浏览器没自动打开时可复制）
    pub url: String,
}

pub enum ConfirmAction {
    DeleteAccount(String),
    DeleteMod(PathBuf),
    DeleteWorld(std::path::PathBuf),
    DeleteInstance(String),
}

pub enum Dialog {
    None,
    Folder(String),
    /// 添加新的游戏根目录；确认后登记并切换到该目录。
    AddGameRoot(String),
    RenameInstance(String),
    Login(LoginForm),
    MicrosoftLogin(MsLoginState),
    ModDetail,
    Confirm {
        title: String,
        text: String,
        action: ConfirmAction,
    },
    /// 启动命令预览（只读，可复制）
    LaunchPreview(String),
    /// 选择离线皮肤 PNG：账户 UUID + 当前浏览目录 + 已选文件
    SkinFile {
        uuid: String,
        dir: String,
        selected: String,
    },
    /// 导入整合包：目录 + 路径输入 + 扫描到的 .mrpack
    ImportPack {
        dir: String,
        path: String,
        error: String,
        busy: bool,
    },
}

pub struct Docker {
    /// 仅显示未安装的版本
    pub only_installed_filter: usize, // 0=全部 1=未安装
    pub mc: Vec<ManifestItem>,
    pub mc_filter: String,
    pub mc_selected: Option<String>,
    pub loader: usize, // 0=原版 1=Fabric 2=Forge
    pub loader_versions: Vec<String>,
    pub loader_builds: Vec<i64>,
    pub loader_installers: Vec<Option<String>>,
    pub loader_selected: Option<String>,
    pub custom_name: String,
    pub fabric_api: bool,
    pub installing: bool,
    pub progress: f32,
    pub progress_indeterminate: bool,
    pub status: String,
    pub status_error: bool,
}

impl Default for Docker {
    fn default() -> Self {
        Self {
            mc: Vec::new(),
            mc_filter: String::new(),
            mc_selected: None,
            loader: 0,
            loader_versions: Vec::new(),
            loader_builds: Vec::new(),
            loader_installers: Vec::new(),
            loader_selected: None,
            custom_name: String::new(),
            fabric_api: true,
            installing: false,
            progress: 0.0,
            progress_indeterminate: false,
            status: String::new(),
            status_error: false,
            only_installed_filter: 0,
        }
    }
}

pub struct Browser {
    /// 资源类型：0=模组 1=资源包 2=光影
    pub kind: usize,
    /// 排序：0=下载量 1=最近更新
    pub sort: usize,
    /// 当前实例已安装的 Modrinth 项目 id
    pub installed: std::collections::HashSet<String>,
    /// 首次进入模组页时自动拉一次推荐列表
    pub auto_started: bool,
    // 切换筛选条件即作废之前的异步结果，不能让旧请求覆盖当前实例。
    search_id: u64,
    pub query: String,
    pub hits: Vec<BrowseHit>,
    /// None 表示尚未收到有效响应，区别于成功返回 0 项。
    pub total: Option<i64>,
    pub page: i32,
    pub pages: i32,
    pub loading: bool,
    pub status: String,
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            kind: 0,
            sort: 0,
            installed: std::collections::HashSet::new(),
            auto_started: false,
            search_id: 0,
            query: String::new(),
            hits: Vec::new(),
            total: None,
            page: 1,
            pages: 1,
            loading: false,
            status: String::new(),
        }
    }
}

impl Browser {
    /// 保留关键词、类型和排序，不保留上一个目标的列表和分页。
    pub fn invalidate_search(&mut self) {
        self.search_id = self.search_id.wrapping_add(1);
        self.auto_started = false;
        self.loading = false;
        self.hits.clear();
        self.total = None;
        self.page = 1;
        self.pages = 1;
        self.status.clear();
    }

    pub fn begin_search(&mut self, page: i32) -> u64 {
        let pages = if page == 1 { 1 } else { self.pages.max(page) };
        self.invalidate_search();
        self.pages = pages;
        self.auto_started = true;
        self.loading = true;
        self.page = page;
        self.status = format!("正在获取第 {page} 页...");
        self.search_id
    }

    fn finish_search(&mut self, id: u64) -> bool {
        if !self.loading || id != self.search_id {
            return false;
        }
        self.loading = false;
        true
    }
}

pub struct InstanceState {
    pub name: String,
    pub tab: usize, // 0=游戏配置 1=模组管理 2=存档 3=诊断
    pub cfg: config::InstanceConfig,
    pub mods: Vec<ModRow>,
    pub compat: CompatReport,
    pub status: String,
    pub status_error: bool,
    /// 存档列表
    pub worlds: Vec<crate::services::worlds::WorldInfo>,
    pub worlds_loaded: bool,
    /// 完整性检查结果
    pub integrity: Option<crate::services::integrity::CheckReport>,
    pub integrity_busy: bool,
    /// 可更新的模组
    pub updates: Vec<crate::services::updates::ModUpdate>,
    pub updates_checked: bool,
    pub updates_busy: bool,
    /// 最近一次检查中因不在 Modrinth 而跳过的模组数
    pub updates_skipped: usize,
    /// 崩溃诊断
    pub crash: Option<crate::services::crash::CrashAnalysis>,
    pub crash_checked: bool,
    /// 资源包 / 光影
    pub resourcepacks: Vec<crate::services::mods::ModEntry>,
    pub shaderpacks: Vec<crate::services::mods::ModEntry>,
}

impl Default for InstanceState {
    fn default() -> Self {
        Self {
            name: String::new(),
            tab: 0,
            cfg: config::InstanceConfig::default(),
            mods: Vec::new(),
            compat: CompatReport::default(),
            status: String::new(),
            status_error: false,
            worlds: Vec::new(),
            worlds_loaded: false,
            integrity: None,
            integrity_busy: false,
            updates: Vec::new(),
            updates_checked: false,
            updates_busy: false,
            updates_skipped: 0,
            crash: None,
            crash_checked: false,
            resourcepacks: Vec::new(),
            shaderpacks: Vec::new(),
        }
    }
}

pub struct AccountsState {
    pub editing: Option<(String, String)>, // (uuid, 编辑中的名字)
}

// ---------------------------------------------------------------- 事件

/// 后台线程发送事件后必须唤醒 UI（egui 是反应式重绘）。
static REPAINT_CTX: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

pub fn emit(tx: &Sender<Event>, event: Event) {
    let _ = tx.send(event);
    if let Some(ctx) = REPAINT_CTX.get() {
        ctx.request_repaint();
    }
}

pub enum Event {
    Log(LogLine),
    Versions(String, Vec<String>),
    Java(String, Vec<java::JavaInfo>),
    Manifest(Result<Vec<ManifestItem>, String>),
    LoaderVersions(Vec<crate::services::download::LoaderVersion>),
    Progress(usize, usize, String),
    Install(Option<String>, Result<String, String>),
    Search(u64, Result<(Vec<modrinth::SearchHit>, i64), String>),
    ModGroups(String, Vec<modrinth::VersionGroup>),
    ModInstalled(Result<String, String>),
    Icon(String, Vec<u8>),
    Mods(PathBuf, Vec<ModRow>, CompatReport, std::collections::HashSet<String>),
    GameExit(i32),
    Toast(String),
    Launched(std::sync::Arc<std::sync::Mutex<std::process::Child>>, u32),
    Worlds(Vec<crate::services::worlds::WorldInfo>),
    Integrity(crate::services::integrity::CheckReport),
    IntegrityRepaired(Result<usize, String>),
    ModUpdates(Result<crate::services::updates::CheckReport, String>),
    ModUpdated(Result<String, String>),
    Crash(Option<crate::services::crash::CrashAnalysis>),
    JavaInstalled(Result<(String, String), String>),
    PackImported(Result<(String, String), String>),
    PackExported(Result<String, String>),
    Resources(Vec<crate::services::mods::ModEntry>, Vec<crate::services::mods::ModEntry>),
    InstanceDeleted(Result<String, String>),
    SpeedTest(Vec<Option<u128>>),
    ModrinthSpeedTest(Vec<Option<u128>>),
    UpdateChecked(Result<Option<crate::services::update::UpdateInfo>, String>),
    LoginOk(String, String, String, String),
    LoginFailed(String),
    /// 正版（Microsoft）登录成功
    MsaLoginOk {
        username: String,
        uuid: String,
        access_token: String,
        refresh_token: String,
        expires_at: i64,
    },
    MsaLoginFailed(String),
    /// 启动前静默续期得到的新令牌，回写配置
    MsaTokenUpdated {
        uuid: String,
        access_token: String,
        refresh_token: String,
        expires_at: i64,
    },
    /// 皮肤站拉取到的皮肤 PNG（账户 UUID, bytes）
    SkinBytes(String, Vec<u8>),
}

// ---------------------------------------------------------------- App

pub struct App {
    pub cfg: LauncherConfig,
    pub page: Page,
    pub dl_tab: DlTab,
    pub logs: Vec<LogLine>,
    pub simple_log: bool,
    pub toast: Option<(String, f64)>,
    pub logo: Option<TextureHandle>,
    pub textures: HashMap<String, TextureHandle>,
    pub pending_icons: Vec<(String, Vec<u8>)>,
    /// 账户皮肤头像贴图（按 UUID）
    pub skin_heads: HashMap<String, TextureHandle>,

    pub tx: Sender<Event>,
    pub rx: Receiver<Event>,

    pub versions: Vec<String>,
    pub java_list: Vec<java::JavaInfo>,
    pub java_input: String,
    pub selected_version: Option<String>,
    pub launching: bool,
    pub game: Option<RunningGame>,

    pub docker: Docker,
    pub browser: Browser,
    pub inst: InstanceState,
    pub settings_tab: usize,
    pub acct: AccountsState,

    pub dialog: Dialog,
    pub mod_detail: Option<DetailState>,
    pub confirm_action: Option<ConfirmAction>,
    pub cfg_dirty: bool,
    pub inst_dirty: bool,
    pub busy: bool,
    /// 安装/下载共用的取消标记
    pub cancel: Arc<AtomicBool>,
    pub scroll_logs_to_bottom: bool,
    pub account_busy: bool,
    /// 正版登录的取消标志（每次登录新建一个）
    pub msa_cancel: Arc<AtomicBool>,
    /// 日志过滤词与自动滚动
    pub log_filter: String,
    pub log_follow: bool,
    /// 控制台排版缓存：(行数, 过滤词, 精简, 宽度, galley)
    pub log_cache: Option<(usize, String, bool, i32, std::sync::Arc<egui::Galley>)>,
    /// 游戏开始时间（本地时间秒），用于运行计时
    pub run_started: Option<f64>,
    /// 首帧检查窗口是否超出显示器（记住的尺寸可能来自更大的屏幕）
    pub size_checked: bool,
    /// Java 运行时下载
    pub java_dl_busy: bool,
    pub java_dl_feature: usize,
    pub java_dl_status: String,
    /// 下载速度测试结果（顺序同下载源索引）
    pub speed_results: Vec<Option<u128>>,
    pub speed_testing: bool,
    /// Modrinth 接口测速（0 官方 / 1 MCIM）
    pub modrinth_speed_results: Vec<Option<u128>>,
    pub modrinth_speed_testing: bool,
    /// 点击光效状态
    pub fx: crate::fx::ClickFx,
    /// 启动器更新检查结果
    pub update_info: Option<crate::services::update::UpdateInfo>,
    pub update_checked: bool,
    pub update_checking: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::theme::install_fonts(&cc.egui_ctx);
        crate::theme::configure_style(&cc.egui_ctx);

        let _ = REPAINT_CTX.set(cc.egui_ctx.clone());
        let mut cfg = config::load();
        if cfg.normalize_game_roots() {
            config::save(&cfg);
        }
        let (tx, rx) = channel();

        let logo = load_texture(&cc.egui_ctx, "smcl-logo", include_bytes!("../assets/brand/smcl-logo.png"));

        let mut app = Self {
            java_input: cfg.selected_java_path.clone().unwrap_or_default(),
            selected_version: cfg.selected_game_version.clone(),
            simple_log: cfg.is_simplified_log_enabled,
            cfg,
            page: Page::Home,
            dl_tab: DlTab::Minecraft,
            logs: Vec::new(),
            toast: None,
            logo,
            textures: HashMap::new(),
            pending_icons: Vec::new(),
            skin_heads: HashMap::new(),
            tx,
            rx,
            versions: Vec::new(),
            java_list: Vec::new(),
            launching: false,
            game: None,
            docker: Docker::default(),
            browser: Browser::default(),
            inst: InstanceState::default(),
            settings_tab: 0,
            acct: AccountsState { editing: None },
            dialog: Dialog::None,
            mod_detail: None,
            confirm_action: None,
            cfg_dirty: false,
            inst_dirty: false,
            busy: false,
            cancel: Arc::new(AtomicBool::new(false)),
            scroll_logs_to_bottom: true,
            account_busy: false,
            msa_cancel: Arc::new(AtomicBool::new(false)),
            log_filter: String::new(),
            log_follow: true,
            log_cache: None,
            run_started: None,
            size_checked: false,
            java_dl_busy: false,
            java_dl_feature: 2,
            java_dl_status: String::new(),
            speed_results: vec![None; 3],
            speed_testing: false,
            modrinth_speed_results: vec![None; 2],
            modrinth_speed_testing: false,
            fx: crate::fx::ClickFx::default(),
            update_info: None,
            update_checked: false,
            update_checking: false,
        };

        app.log_line(LogLine::launcher("Okaerinasai, Sensei!"));
        app.log_line(LogLine::launcher("SMCL 已启动（Rust + egui 重写版）"));
        app.log_line(LogLine::launcher(crate::services::launch::os_note()));
        app.log_line(LogLine::launcher(format!(
            "游戏根目录：{}",
            app.cfg.minecraft_root
        )));
        app.log_line(LogLine::launcher(format!(
            "详细日志：{}",
            config::service_log_path().display()
        )));

        // 网络设置（代理 / 限速）与界面缩放
        crate::services::http::configure(&app.cfg.proxy_url, app.cfg.download_speed_limit);
        crate::services::http::set_range_chunks(chunk_count_for_threads(app.cfg.threads()));
        crate::services::modrinth::configure(
            app.cfg.modrinth_source_index,
            &app.cfg.modrinth_cdn_prefix,
        );
        cc.egui_ctx.set_zoom_factor(app.cfg.ui_scale.clamp(0.8, 1.6));
        app.purge_old_logs();

        app.refresh_java();
        app.refresh_versions();
        app.ensure_instance_loaded();
        app.bootstrap_skins(&cc.egui_ctx);
        if app.cfg.auto_check_updates {
            app.load_manifest();
        }
        if app.cfg.check_launcher_update {
            app.check_update();
        }

        // 开发/截图定位用：SMCL_START_PAGE=download|download-mods|download-java|
        // download-packs|instance|instance-mods|settings|settings2|accounts|dialog-*
        if let Ok(page) = std::env::var("SMCL_START_PAGE") {
            match page.as_str() {
                "download" => app.page = Page::Download,
                "download-mods" => {
                    app.page = Page::Download;
                    app.dl_tab = DlTab::Mods;
                }
                "download-java" => {
                    app.page = Page::Download;
                    app.dl_tab = DlTab::Java;
                }
                "download-packs" => {
                    app.page = Page::Download;
                    app.dl_tab = DlTab::Mods;
                    app.browser.kind = 1;
                }
                "download-modpack" => {
                    app.page = Page::Download;
                    app.dl_tab = DlTab::Modpack;
                }
                "instance" => app.page = Page::Instance,
                "instance-mods" => {
                    app.page = Page::Instance;
                    app.inst.tab = 1;
                }
                "settings" => app.page = Page::Settings,
                "settings2" => {
                    app.page = Page::Settings;
                    app.settings_tab = 1;
                }
                "settings-network" => {
                    app.page = Page::Settings;
                    app.settings_tab = 2;
                }
                "accounts" => app.page = Page::Accounts,
                "dialog-folder" => {
                    app.page = Page::Settings;
                    app.dialog = Dialog::Folder(app.cfg.minecraft_root.clone());
                }
                "dialog-login" => {
                    app.page = Page::Accounts;
                    app.dialog = Dialog::Login(LoginForm {
                        username: String::new(),
                        password: String::new(),
                        error: "账号或密码错误".to_owned(),
                        busy: false,
                    });
                }
                "dialog-detail" => {
                    app.page = Page::Download;
                    app.dl_tab = DlTab::Mods;
                    crate::pages::download::open_detail_by_id(
                        &mut app,
                        "AANobbMI",
                        "Sodium",
                        "现代化渲染优化模组，大幅提升帧率。",
                        None,
                    );
                }
                "dialog-import" => {
                    app.page = Page::Download;
                    app.dl_tab = DlTab::Modpack;
                    app.dialog = Dialog::ImportPack {
                        dir: crate::services::config::base_dir()
                            .join("modpacks")
                            .display()
                            .to_string(),
                        path: String::new(),
                        error: String::new(),
                        busy: false,
                    };
                }
                "dialog-confirm" => {
                    app.page = Page::Accounts;
                    app.dialog = Dialog::Confirm {
                        title: "删除账户".to_owned(),
                        text: "确定删除账户「Steve_101」吗？".to_owned(),
                        action: ConfirmAction::DeleteAccount(String::new()),
                    };
                }
                _ => {}
            }
        }
        app
    }

    // ---------------- 基础工具 ----------------

    pub fn log_line(&mut self, line: LogLine) {
        crate::services::log::append_main_log(std::slice::from_ref(&line));
        self.logs.push(line);
        if self.logs.len() > 4000 {
            self.logs.drain(0..1000);
        }
        self.scroll_logs_to_bottom = true;
    }

    pub fn log(&mut self, message: impl Into<String>) {
        self.log_line(LogLine::launcher(message));
    }

    pub fn log_error(&mut self, message: impl Into<String>) {
        self.log_line(LogLine::error(message));
    }

    pub fn toast(&mut self, message: impl Into<String>) {
        let time = 0.0;
        self.toast = Some((message.into(), time));
    }

    pub fn save_cfg(&mut self) {
        config::save(&self.cfg);
        self.cfg_dirty = false;
    }

    pub fn mark_dirty(&mut self) {
        self.cfg_dirty = true;
    }

    /// 切换当前生效的 Minecraft 游戏根目录。
    ///
    /// 根目录变化后，旧目录的版本/实例状态不能继续留在界面中，必须清空并重新扫描，
    /// 否则用户会看到旧目录的实例，却在新目录上启动或编辑它们。
    pub fn switch_game_root(&mut self, root: impl Into<String>) {
        let root = root.into().trim().to_owned();
        if root.is_empty() {
            return;
        }
        let changed = self.cfg.minecraft_root != root;
        self.cfg.add_game_root(root.clone());
        if !changed {
            self.mark_dirty();
            self.refresh_versions();
            self.refresh_java();
            return;
        }

        self.cfg.minecraft_root = root.clone();
        self.select_version(None);
        self.versions.clear();
        self.inst = InstanceState::default();
        self.log(format!("游戏根目录已切换为 {root}"));
        self.toast("正在扫描新的游戏根目录...");
        self.refresh_versions();
        self.refresh_java();
    }

    /// 从已登记列表中移除目录，并切换到剩余列表中的第一个目录。
    /// 只修改配置列表，不删除目录内的游戏文件。
    pub fn remove_game_root(&mut self, root: &str) {
        if self.cfg.minecraft_roots.len() <= 1 || !self.cfg.has_game_root(root) {
            self.toast("至少保留一个游戏根目录");
            return;
        }
        let next = self
            .cfg
            .minecraft_roots
            .iter()
            .find(|candidate| *candidate != root)
            .cloned()
            .unwrap_or_else(|| self.cfg.minecraft_root.clone());
        // 配置层禁止移除当前活动目录，因此先切换到另一个目录，再移除旧目录。
        if self.cfg.minecraft_root == root {
            self.switch_game_root(next);
        }
        if self.cfg.remove_game_root(root) {
            self.mark_dirty();
            self.toast("已移除游戏根目录（磁盘文件未删除）");
        } else {
            self.toast("无法移除当前游戏根目录");
        }
    }

    // ---------------- 数据刷新 ----------------

    pub fn refresh_versions(&mut self) {
        let root = self.cfg.minecraft_root.clone();
        let hide = self.cfg.hide_inherited_vanilla;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let versions_root = PathBuf::from(&root).join("versions");
            let raw = system::list_version_dirs(&versions_root);
            let mut inherited_bases: Vec<String> = Vec::new();
            for v in &raw {
                let json = versions_root.join(v).join(format!("{v}.json"));
                if let Some(base) = system::read_inherits_from(&json) {
                    inherited_bases.push(base);
                }
            }
            let mut out = Vec::new();
            for v in raw {
                let lower = v.to_lowercase();
                let is_loader = lower.contains("fabric")
                    || lower.contains("forge")
                    || lower.contains("neoforge")
                    || lower.contains("quilt");
                if hide && inherited_bases.contains(&v) && !is_loader {
                    continue;
                }
                out.push(v);
            }
            crate::app::emit(&tx, Event::Versions(root, out));
        });
    }

    pub fn refresh_java(&mut self) {
        let root = self.cfg.minecraft_root.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let list = java::scan_all(&root);
            crate::app::emit(&tx, Event::Java(root, list));
        });
    }

    pub fn load_manifest(&mut self) {
        let source = self.cfg.manifest_source();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = crate::services::download::fetch_manifest(source).map(|mut list| {
                list.retain(|v| v.kind == "release");
                list
            });
            crate::app::emit(&tx, Event::Manifest(result));
        });
    }

    pub fn ensure_instance_loaded(&mut self) {
        let Some(name) = self.selected_version.clone() else {
            return;
        };
        if self.inst.name != name {
            self.inst.name = name.clone();
            self.inst.cfg = config::load_instance_config(&self.cfg.minecraft_root, &name);
            self.refresh_mods();
        }
    }

    pub fn refresh_mods(&mut self) {
        let name = self.inst.name.clone();
        if name.is_empty() {
            self.inst.mods.clear();
            return;
        }
        let root = self.cfg.minecraft_root.clone();
        let mods_dir = self.cfg.mods_dir(&name);
        let versions_dir = PathBuf::from(&root).join("versions").join(&name);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let entries = mods::list(&mods_dir);
            // 计算 SHA1，一次性向 Modrinth 反查 project_id（用于图标与「已安装」标记）
            let mut hashes = Vec::new();
            let mut by_hash = HashMap::new();
            for e in &entries {
                if let Some(h) = mods::jar_sha1(&e.path) {
                    hashes.push(h.clone());
                    by_hash.insert(h, e.path.clone());
                }
            }
            let projects = modrinth::projects_for_hashes(&hashes);
            let mut installed = std::collections::HashSet::new();
            let mut path_to_project: HashMap<PathBuf, String> = HashMap::new();
            for (hash, pid) in &projects {
                installed.insert(pid.clone());
                if let Some(path) = by_hash.get(hash) {
                    path_to_project.insert(path.clone(), pid.clone());
                }
            }
            let mut rows = Vec::new();
            for e in entries {
                let pid = path_to_project.get(&e.path).cloned().unwrap_or_default();
                rows.push(ModRow {
                    file_name: e.file_name,
                    path: e.path,
                    enabled: e.enabled,
                    size: e.size,
                    project_id: pid,
                    icon: None,
                });
            }
            let compat = mods::check_compat(&versions_dir, &name, &mods_dir);
            crate::app::emit(&tx, Event::Mods(versions_dir, rows, compat, installed));

            // 图标（走本地缓存，缺失才下载）
            let icon_root = PathBuf::from(&root);
            for (hash, pid) in projects {
                if let Some(path) = by_hash.get(&hash) {
                    if let Some(bytes) = mods::icon_bytes(&icon_root, path, &pid) {
                        crate::app::emit(&tx, Event::Icon(format!("mod:{pid}"), bytes));
                    }
                }
            }
        });
    }

    /// 扫描存档（后台线程）。
    pub fn load_worlds(&mut self) {
        let name = self.inst.name.clone();
        if name.is_empty() {
            return;
        }
        let saves = self.cfg.game_dir(&name).join("saves");
        let tx = self.tx.clone();
        self.inst.worlds_loaded = false;
        std::thread::spawn(move || {
            let list = crate::services::worlds::list(&saves);
            crate::app::emit(&tx, Event::Worlds(list));
        });
    }

    /// 实例完整性检查（后台线程）。
    pub fn check_integrity(&mut self) {
        let name = self.inst.name.clone();
        if name.is_empty() || self.inst.integrity_busy {
            return;
        }
        let root = PathBuf::from(&self.cfg.minecraft_root);
        let source = self.cfg.download_source_index;
        let tx = self.tx.clone();
        self.inst.integrity_busy = true;
        self.inst.integrity = None;
        self.log(format!("开始检查实例 {name} 的完整性..."));
        std::thread::spawn(move || {
            let report = crate::services::integrity::check(&root, &name, source);
            crate::app::emit(&tx, Event::Integrity(report));
        });
    }

    /// 修复完整性检查发现的问题。
    pub fn repair_integrity(&mut self) {
        let Some(report) = self.inst.integrity.clone() else {
            return;
        };
        if report.missing.is_empty() || self.inst.integrity_busy {
            return;
        }
        let source = self.cfg.download_source_index;
        let threads = self.cfg.threads();
        let tx = self.tx.clone();
        let progress: crate::services::download::ProgressFn = {
            let tx = tx.clone();
            Arc::new(move |done, total, text: &str| {
                crate::app::emit(&tx, Event::Progress(done, total, text.to_owned()));
            })
        };
        let log: crate::services::download::LogFn = {
            let tx = tx.clone();
            Arc::new(move |message: &str, level: LogLevel| {
                crate::app::emit(
                    &tx,
                    Event::Log(LogLine::new(
                        message.to_owned(),
                        "@.launcher.integrity",
                        level,
                        false,
                    )),
                );
            })
        };
        self.inst.integrity_busy = true;
        self.busy = true;
        std::thread::spawn(move || {
            let _task = crate::services::progress::begin("修复实例缺失文件");
            crate::services::progress::stage(0.0, 1.0, "准备修复...");
            let failures = crate::services::integrity::repair(
                &report,
                source,
                threads,
                Arc::new(std::sync::atomic::AtomicBool::new(false)),
                progress,
                log,
            );
            let total = report.missing.len();
            let result = if failures.is_empty() {
                Ok(total)
            } else {
                Err(format!("{} / {total} 个文件失败", failures.len()))
            };
            crate::app::emit(&tx, Event::IntegrityRepaired(result));
        });
    }

    /// 模组更新检查。
    pub fn check_mod_updates(&mut self) {
        let name = self.inst.name.clone();
        if name.is_empty() || self.inst.updates_busy {
            return;
        }
        let mods_dir = self.cfg.mods_dir(&name);
        let (mc, loader) = system::resource_target(&self.cfg.minecraft_root, &name);
        let tx = self.tx.clone();
        self.inst.updates_busy = true;
        self.busy = true;
        self.docker.progress = 0.0;
        self.docker.progress_indeterminate = true;
        self.docker.status = "正在检查模组更新...".to_owned();
        self.log("正在检查模组更新（Modrinth 版本比对）...");
        std::thread::spawn(move || {
            let _task = crate::services::progress::begin("检查模组更新");
            let result = crate::services::updates::check(&mods_dir, &mc, loader);
            crate::app::emit(&tx, Event::ModUpdates(result));
        });
    }

    /// 应用单个模组更新。
    pub fn apply_mod_update(&mut self, update: crate::services::updates::ModUpdate) {
        if self.inst.updates_busy {
            return;
        }
        let mods_dir = self.cfg.mods_dir(&self.inst.name);
        let tx = self.tx.clone();
        self.inst.updates_busy = true;
        self.busy = true;
        self.log(format!(
            "更新模组 {}：{} → {}",
            update.file_name, update.current_version, update.latest_version
        ));
        std::thread::spawn(move || {
            let _task = crate::services::progress::begin(&format!("更新模组 {}", update.file_name));
            crate::services::progress::stage(0.0, 1.0, "准备下载...");
            let result = crate::services::updates::apply(&update, &mods_dir)
                .map(|p| format!("已更新：{}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
            crate::app::emit(&tx, Event::ModUpdated(result));
        });
    }

    /// 依次应用所有可更新模组（串行下载，避免相互覆盖）。
    pub fn apply_all_updates(&mut self) {
        if self.inst.updates_busy || self.inst.updates.is_empty() {
            return;
        }
        let mods_dir = self.cfg.mods_dir(&self.inst.name);
        let list = self.inst.updates.clone();
        let tx = self.tx.clone();
        self.inst.updates_busy = true;
        self.busy = true;
        self.log(format!("开始批量更新 {} 个模组...", list.len()));
        std::thread::spawn(move || {
            let _task = crate::services::progress::begin(&format!("批量更新 {} 个模组", list.len()));
            let total = list.len().max(1);
            let mut ok = 0usize;
            let mut failures = Vec::new();
            for (i, update) in list.iter().enumerate() {
                crate::services::progress::stage(
                    i as f32 / total as f32,
                    (i + 1) as f32 / total as f32,
                    &format!("更新 {}", update.file_name),
                );
                match crate::services::updates::apply(update, &mods_dir) {
                    Ok(_) => ok += 1,
                    Err(e) => failures.push(format!("{}: {e}", update.file_name)),
                }
            }
            let result = if failures.is_empty() {
                Ok(format!("已更新 {ok} 个模组"))
            } else {
                Err(format!(
                    "成功 {ok} 个，失败 {} 个（{}）",
                    failures.len(),
                    failures.first().cloned().unwrap_or_default()
                ))
            };
            crate::app::emit(&tx, Event::ModUpdated(result));
        });
    }

    /// 诊断最近的崩溃/日志。
    pub fn analyze_crash(&mut self) {
        let name = self.inst.name.clone();
        if name.is_empty() {
            return;
        }
        let game_dir = self.cfg.game_dir(&name);
        let tx = self.tx.clone();
        self.log("正在分析最近的崩溃报告与日志...");
        std::thread::spawn(move || {
            let analysis = crate::services::crash::analyze(&game_dir);
            crate::app::emit(&tx, Event::Crash(analysis));
        });
    }

    /// 下载并安装 Java 运行时（Adoptium Temurin）。
    pub fn install_java(&mut self, feature: i32) {
        if self.java_dl_busy {
            return;
        }
        let tx = self.tx.clone();
        self.java_dl_busy = true;
        self.busy = true;
        self.java_dl_status = format!("正在查询 Java {feature} 构建...");
        self.log(format!("开始获取 Java {feature} 运行时（Adoptium Temurin）..."));
        let progress: crate::services::download::ProgressFn = {
            let tx = tx.clone();
            Arc::new(move |done, total, text: &str| {
                crate::app::emit(&tx, Event::Progress(done, total, text.to_owned()));
            })
        };
        let log: crate::services::download::LogFn = {
            let tx = tx.clone();
            Arc::new(move |message: &str, level| {
                crate::app::emit(
                    &tx,
                    Event::Log(LogLine::new(
                        message.to_owned(),
                        "@.launcher.java",
                        level,
                        false,
                    )),
                );
            })
        };
        std::thread::spawn(move || {
            let _task = crate::services::progress::begin(&format!("安装 Java {feature}"));
            crate::services::progress::stage(0.0, 0.05, "查询 Adoptium 构建...");
            let result = (|| -> Result<(String, String), String> {
                let release = crate::services::java_dl::query_latest(feature)?;
                let exe = crate::services::java_dl::install(
                    &release,
                    Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    progress,
                    log,
                )?;
                let version = crate::services::java::query_version(&exe.to_string_lossy());
                Ok((exe.to_string_lossy().into_owned(), version))
            })();
            crate::app::emit(&tx, Event::JavaInstalled(result));
        });
    }

    /// 导入 .mrpack 整合包（后台线程）。
    pub fn import_modpack(&mut self, path: std::path::PathBuf) {
        if self.docker.installing {
            self.toast("已有安装任务在进行");
            return;
        }
        let cfg = self.cfg.clone();
        let java = cfg
            .selected_java_path
            .clone()
            .unwrap_or_else(|| "java".to_owned());
        let tx = self.tx.clone();
        self.docker.installing = true;
        self.busy = true;
        self.docker.progress = 0.0;
        self.docker.status = format!("正在导入整合包：{}", path.display());
        self.log(format!("开始导入整合包：{}", path.display()));
        let progress: crate::services::download::ProgressFn = {
            let tx = tx.clone();
            Arc::new(move |done, total, text: &str| {
                crate::app::emit(&tx, Event::Progress(done, total, text.to_owned()));
            })
        };
        let log: crate::services::download::LogFn = {
            let tx = tx.clone();
            Arc::new(move |message: &str, level| {
                crate::app::emit(
                    &tx,
                    Event::Log(LogLine::new(
                        message.to_owned(),
                        "@.launcher.modpack",
                        level,
                        false,
                    )),
                );
            })
        };
        std::thread::spawn(move || {
            let _task = crate::services::progress::begin(&format!(
                "导入整合包 {}",
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string())
            ));
            crate::services::progress::stage(0.0, 1.0, "准备导入整合包...");
            let root = PathBuf::from(&cfg.minecraft_root);
            let result = crate::services::modpack::import(
                &path,
                &root,
                cfg.download_source_index,
                cfg.threads(),
                Arc::new(std::sync::atomic::AtomicBool::new(false)),
                &java,
                None,
                progress,
                log,
            )
            .map(|outcome| {
                (
                    outcome.instance.clone(),
                    format!(
                        "整合包已导入：{}（{} 个文件，{} 个覆盖文件）",
                        outcome.instance, outcome.files, outcome.overrides
                    ),
                )
            });
            crate::app::emit(&tx, Event::PackImported(result));
        });
    }

    /// 导出当前实例为 .mrpack。
    pub fn export_modpack(&mut self) {
        let instance = self.inst.name.clone();
        if instance.is_empty() {
            return;
        }
        let root = PathBuf::from(&self.cfg.minecraft_root);
        let out_dir = self.cfg.game_dir(&instance);
        let tx = self.tx.clone();
        self.busy = true;
        self.log(format!("正在导出整合包：{instance}"));
        let log: crate::services::download::LogFn = {
            let tx = tx.clone();
            Arc::new(move |message: &str, level| {
                crate::app::emit(
                    &tx,
                    Event::Log(LogLine::new(
                        message.to_owned(),
                        "@.launcher.modpack",
                        level,
                        false,
                    )),
                );
            })
        };
        std::thread::spawn(move || {
            let result = crate::services::modpack::export(&root, &instance, &out_dir, &log)
                .map(|p| format!("已导出：{}", p.display()));
            crate::app::emit(&tx, Event::PackExported(result));
        });
    }

    /// 读取资源包与光影列表。
    pub fn load_instance_resources(&mut self) {
        let name = self.inst.name.clone();
        if name.is_empty() {
            return;
        }
        let game_dir = self.cfg.game_dir(&name);
        let packs = crate::services::mods::list_resources(&game_dir.join("resourcepacks"), &[".zip"]);
        let shaders =
            crate::services::mods::list_resources(&game_dir.join("shaderpacks"), &[".zip"]);
        self.inst.resourcepacks = packs;
        self.inst.shaderpacks = shaders;
    }

    /// 复制实例（含存档与模组，跳过日志/natives/备份）。
    pub fn duplicate_instance(&mut self, name: String) {
        let versions_root = PathBuf::from(&self.cfg.minecraft_root).join("versions");
        let mut target = format!("{name}-copy");
        let mut n = 2;
        while versions_root.join(&target).exists() && n < 100 {
            target = format!("{name}-copy{n}");
            n += 1;
        }
        match crate::services::system::duplicate_version(&versions_root, &name, &target, true) {
            Ok(()) => {
                self.toast(format!("已复制为 {target}"));
                self.log(format!("实例 {name} 已复制为 {target}"));
                self.select_version(Some(target));
                self.refresh_versions();
            }
            Err(e) => {
                self.log_error(format!("复制实例失败：{e}"));
                self.toast("复制实例失败，详见日志");
            }
        }
    }

    /// 删除实例目录。
    pub fn delete_instance(&mut self, name: String) {
        let versions_root = PathBuf::from(&self.cfg.minecraft_root).join("versions");
        let tx = self.tx.clone();
        self.log(format!("删除实例：{name}"));
        std::thread::spawn(move || {
            let result = crate::services::system::delete_version(&versions_root, &name)
                .map(|_| name);
            crate::app::emit(&tx, Event::InstanceDeleted(result));
        });
    }

    /// 预览当前实例的启动命令（复用与真正启动一致的参数构建）。
    pub fn preview_launch_command(&mut self) {
        let Some(instance) = self.selected_version.clone() else {
            self.toast("请先选择一个实例");
            return;
        };
        let Some(account) = self.cfg.selected_account().cloned() else {
            self.toast("请先选择一个账户");
            return;
        };
        let java = self
            .cfg
            .selected_java_path
            .clone()
            .unwrap_or_else(|| "java".to_owned());
        let req = crate::services::launch::LaunchRequest {
            cfg: self.cfg.clone(),
            instance_cfg: self.inst.cfg.clone(),
            account,
            instance,
            java,
        };
        let mut lines = Vec::new();
        match crate::services::launch::build(req, &mut lines) {
            Ok(plan) => {
                let mut text = String::new();
                text.push_str(&plan.java);
                text.push('\n');
                for arg in &plan.args {
                    text.push_str("  ");
                    text.push_str(arg);
                    text.push('\n');
                }
                for l in lines {
                    if l.level == crate::services::log::LogLevel::Error {
                        self.log_line(l);
                    }
                }
                self.dialog = Dialog::LaunchPreview(text);
            }
            Err(e) => {
                self.toast(format!("无法构建启动命令：{e}"));
                self.log_error(format!("预览启动命令失败：{e}"));
            }
        }
    }

    /// 检查启动器是否有新版本（GitHub Release）。
    pub fn check_update(&mut self) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.log("正在检查启动器更新...");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = crate::services::update::check();
            crate::app::emit(&tx, Event::UpdateChecked(result));
        });
    }

    /// 按保留天数清理日志文件。
    pub fn purge_old_logs(&self) {
        let days = self.cfg.log_retention_days;
        if days <= 0 {
            return;
        }
        let now = std::time::SystemTime::now();
        for dir in [
            crate::services::config::log_dir(),
            crate::services::config::base_dir(),
        ] {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let path = e.path();
                let is_log = path
                    .extension()
                    .map(|x| x == "log" || x == "old")
                    .unwrap_or(false)
                    || path
                        .file_name()
                        .map(|n| n.to_string_lossy().ends_with(".log.old"))
                        .unwrap_or(false);
                if !is_log {
                    continue;
                }
                let Ok(meta) = e.metadata() else { continue };
                let Ok(modified) = meta.modified() else {
                    continue;
                };
                let age = now
                    .duration_since(modified)
                    .map(|d| d.as_secs() / 86_400)
                    .unwrap_or(0);
                if age > days as u64 {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
    }

    /// 按实例推荐版本，从已扫描/已下载的 Java 里自动选一个。
    pub fn auto_pick_java(&mut self, instance: &str) {
        if !self.cfg.auto_select_java || self.java_list.is_empty() {
            return;
        }
        let (min, max, rec) = crate::services::java::java_range(&self.cfg.minecraft_root, instance);
        let current_major = self
            .cfg
            .selected_java_path
            .as_ref()
            .and_then(|p| self.java_list.iter().find(|j| &j.path == p))
            .map(|j| crate::services::java::major_version(&j.version))
            .unwrap_or(0);
        if current_major >= min && current_major <= max {
            return;
        }
        // 优先推荐版本，其次落在区间内的最新版本
        let mut best: Option<(String, String)> = None;
        let mut best_score = i32::MIN;
        for j in &self.java_list {
            let major = crate::services::java::major_version(&j.version);
            if major < min || major > max {
                continue;
            }
            let score = if major == rec { 1000 } else { major };
            if score > best_score {
                best_score = score;
                best = Some((j.path.clone(), j.version.clone()));
            }
        }
        if let Some((path, version)) = best {
            self.cfg.selected_java_path = Some(path.clone());
            self.java_input = path;
            self.mark_dirty();
            self.log(format!(
                "已按实例 {instance} 自动选择 Java {version}（推荐 {rec}）"
            ));
        }
    }

    /// 下载源测速：并行拉取版本清单，记录耗时。
    pub fn run_speed_test(&mut self) {
        if self.speed_testing {
            return;
        }
        self.speed_testing = true;
        self.speed_results = vec![None; 3];
        let tx = self.tx.clone();
        self.log("开始下载源测速（版本清单）...");
        std::thread::spawn(move || {
            let mut results: Vec<Option<u128>> = vec![None; 3];
            let mut handles = Vec::new();
            for source in 0..3i32 {
                handles.push(std::thread::spawn(move || {
                    let url = crate::services::http::manifest_url(source);
                    let start = std::time::Instant::now();
                    let ok = crate::services::http::get_string(url).is_ok();
                    (source as usize, if ok { Some(start.elapsed().as_millis()) } else { None })
                }));
            }
            for h in handles {
                if let Ok((idx, ms)) = h.join() {
                    results[idx] = ms;
                }
            }
            crate::app::emit(&tx, Event::SpeedTest(results));
        });
    }

    /// Modrinth 接口测速：并行请求官方与 MCIM 的搜索接口（limit=1）。
    pub fn run_modrinth_speed_test(&mut self) {
        if self.modrinth_speed_testing {
            return;
        }
        self.modrinth_speed_testing = true;
        self.modrinth_speed_results = vec![None; 2];
        let tx = self.tx.clone();
        self.log("开始 Modrinth 接口测速...");
        std::thread::spawn(move || {
            let urls = [
                "https://api.modrinth.com/v2/search?query=sodium&limit=1",
                "https://mod.mcimirror.top/modrinth/v2/search?query=sodium&limit=1",
            ];
            let mut results: Vec<Option<u128>> = vec![None; 2];
            let mut handles = Vec::new();
            for (i, url) in urls.iter().enumerate() {
                let url = *url;
                handles.push(std::thread::spawn(move || {
                    let start = std::time::Instant::now();
                    // 测速只等 5 秒：慢源尽快标记为不可用，不拖住界面
                    let ok = crate::services::http::get_json_with_timeout(
                        url,
                        std::time::Duration::from_secs(5),
                    )
                    .is_ok();
                    (i, if ok { Some(start.elapsed().as_millis()) } else { None })
                }));
            }
            for h in handles {
                if let Ok((i, ms)) = h.join() {
                    results[i] = ms;
                }
            }
            crate::app::emit(&tx, Event::ModrinthSpeedTest(results));
        });
    }

    pub fn select_version(&mut self, name: Option<String>) {
        // 已安装标记和旧行里的文件路径都属于上一个目标。
        self.browser.installed.clear();
        self.inst.mods.clear();
        self.inst.compat = CompatReport::default();
        if self.dl_tab != DlTab::Modpack {
            self.browser.invalidate_search();
        }
        self.selected_version = name.clone();
        self.cfg.selected_game_version = name.clone();
        self.cfg_dirty = true;
        if let Some(name) = name {
            self.inst.name = name.clone();
            self.inst.cfg = config::load_instance_config(&self.cfg.minecraft_root, &name);
            self.refresh_mods();
            self.load_instance_resources();
            self.auto_pick_java(&name);
            if let Some(java) = &self.cfg.selected_java_path {
                let ver = self
                    .java_list
                    .iter()
                    .find(|j| &j.path == java)
                    .map(|j| j.version.clone())
                    .unwrap_or_else(|| java::query_version(java));
                if let Some(line) =
                    crate::services::launch::java_hint(&self.cfg.minecraft_root, &name, &ver)
                {
                    self.log_line(line);
                }
            }
        }
    }

    pub fn selected_account_name(&self) -> String {
        self.cfg
            .selected_account()
            .map(|a| a.username.clone())
            .unwrap_or_else(|| "未登录账号".to_owned())
    }

    pub fn ensure_icon(&mut self, ctx: &egui::Context, key: &str, bytes: &[u8]) {
        if self.textures.contains_key(key) {
            return;
        }
        if let Some(tex) = load_texture_from_bytes(ctx, key, bytes) {
            self.textures.insert(key.to_owned(), tex);
        }
    }

    pub fn texture(&self, key: &str) -> Option<&TextureHandle> {
        self.textures.get(key)
    }

    // ---------------- 皮肤头像 ----------------

    /// 账户皮肤头部贴图（没有则退回字母头像）。
    pub fn skin_head(&self, uuid: &str) -> Option<&TextureHandle> {
        self.skin_heads.get(uuid)
    }

    /// 用皮肤 PNG 字节生成头部贴图。
    pub fn set_skin_head(&mut self, ctx: &egui::Context, uuid: &str, bytes: &[u8]) -> bool {
        match crate::services::skin::head_from_png(bytes, 64) {
            Ok(head) => {
                let img = egui::ColorImage::from_rgba_unmultiplied(
                    [head.size as usize, head.size as usize],
                    &head.rgba,
                );
                let tex = ctx.load_texture(
                    format!("skin:{uuid}"),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                self.skin_heads.insert(uuid.to_owned(), tex);
                true
            }
            Err(e) => {
                self.log_error(format!("皮肤解析失败：{e}"));
                false
            }
        }
    }

    /// 启动时加载本地皮肤（离线）与皮肤站缓存（外置），并在后台刷新外置账户皮肤。
    pub fn bootstrap_skins(&mut self, ctx: &egui::Context) {
        let accounts = self.cfg.accounts.clone();
        let base = config::base_dir();
        for a in accounts {
            if a.is_offline() {
                if let Some(path) = &a.skin_path {
                    match std::fs::read(path) {
                        Ok(bytes) => {
                            self.set_skin_head(ctx, &a.uuid, &bytes);
                        }
                        Err(e) => self.log_error(format!("读取皮肤失败 {path}：{e}")),
                    }
                }
            } else {
                if let Ok(bytes) =
                    std::fs::read(crate::services::skin::cache_path(&base, &a.uuid))
                {
                    self.set_skin_head(ctx, &a.uuid, &bytes);
                }
                if a.is_msa() {
                    self.spawn_msa_skin_fetch(&a.uuid);
                } else if let Some(server) = a.yggdrasil_server_url.clone() {
                    self.spawn_skin_fetch(a.uuid.clone(), server);
                }
            }
        }
    }

    /// 把离线皮肤落到指定实例（LocalSkin + CustomSkinLoader），后台执行。
    pub fn spawn_offline_skin_apply(&self, username: String, instance: String, bytes: Vec<u8>) {
        let cfg = self.cfg.clone();
        let tx = self.tx.clone();
        let cache_root = config::base_dir().join("cache");
        std::thread::spawn(move || {
            use crate::services::log::{LogLevel, LogLine};
            let mc = crate::services::version::guess_base_version(&instance)
                .unwrap_or_else(|| instance.clone());
            let loader = crate::services::system::loader_of_instance(&cfg.minecraft_root, &instance);
            let game_dir = cfg.game_dir(&instance);
            let mods_dir = cfg.mods_dir(&instance);
            let tx_log = tx.clone();
            let mut log = move |m: String| {
                crate::app::emit(
                    &tx_log,
                    Event::Log(LogLine::new(m, "@.launcher.Skin", LogLevel::Info, false)),
                );
            };
            match crate::services::skin::apply_offline_skin(
                &game_dir,
                &mods_dir,
                &mc,
                loader,
                &username,
                &bytes,
                &cache_root,
                &mut log,
            ) {
                Ok(()) => crate::app::emit(
                    &tx,
                    Event::Log(LogLine::new(
                        format!("离线皮肤已应用到实例 {instance}（CustomSkinLoader 本地皮肤）"),
                        "@.launcher.Skin",
                        LogLevel::Info,
                        false,
                    )),
                ),
                Err(e) => crate::app::emit(
                    &tx,
                    Event::Log(LogLine::new(
                        format!("离线皮肤未写入游戏：{e}"),
                        "@.launcher.Skin",
                        LogLevel::Warn,
                        false,
                    )),
                ),
            }
        });
    }

    /// 启动正版（Microsoft）登录：本地回环 + PKCE。
    pub fn start_msa_login(&mut self) {
        use crate::services::msa;
        if self.account_busy {
            self.toast("请先完成或取消当前登录");
            return;
        }
        let listener = match std::net::TcpListener::bind("127.0.0.1:0") {
            Ok(l) => l,
            Err(e) => {
                self.dialog = Dialog::MicrosoftLogin(MsLoginState {
                    waiting: false,
                    error: format!("无法监听本地回环端口：{e}"),
                    url: String::new(),
                });
                return;
            }
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let (verifier, challenge) = msa::pkce_pair();
        let state = msa::random_state();
        let url = msa::authorize_url(port, &challenge, &state);
        let cancel = Arc::new(AtomicBool::new(false));
        self.msa_cancel = cancel.clone();
        self.account_busy = true;
        self.dialog = Dialog::MicrosoftLogin(MsLoginState {
            waiting: true,
            error: String::new(),
            url: url.clone(),
        });
        self.log(format!("正版登录授权链接：{url}"));
        if !crate::services::system::open_url(&url) {
            self.log("未能自动打开浏览器，请复制授权链接到浏览器中打开");
        } else {
            self.log("已打开 Microsoft 登录页，等待浏览器回调...");
        }
        let tx = self.tx.clone();
        let base = config::base_dir();
        std::thread::spawn(move || {
            let run = || -> Result<(msa::LoginOutcome, msa::MsToken), String> {
                let code =
                    msa::wait_for_callback(&listener, &state, &cancel, msa::CALLBACK_TIMEOUT)?;
                let ms = msa::exchange_code(&code, &verifier, port)?;
                let outcome = msa::complete_login(&ms.access_token)?;
                Ok((outcome, ms))
            };
            match run() {
                Ok((outcome, ms)) => {
                    // 正版皮肤：写缓存 + 生成头像
                    if let Some(url) = outcome.profile.skin_url.clone() {
                        if let Ok(bytes) = crate::services::http::get_bytes(&url) {
                            if crate::services::skin::write_cache(
                                &base,
                                &outcome.profile.uuid,
                                &bytes,
                            )
                            .is_some()
                            {
                                crate::app::emit(
                                    &tx,
                                    Event::SkinBytes(outcome.profile.uuid.clone(), bytes),
                                );
                            }
                        }
                    }
                    crate::app::emit(
                        &tx,
                        Event::MsaLoginOk {
                            username: outcome.profile.name.clone(),
                            uuid: outcome.profile.uuid.clone(),
                            access_token: outcome.mc_access_token.clone(),
                            refresh_token: ms.refresh_token.clone(),
                            expires_at: outcome.expires_at,
                        },
                    );
                }
                Err(e) => crate::app::emit(&tx, Event::MsaLoginFailed(e)),
            }
        });
    }

    /// 后台刷新正版账户皮肤（令牌过期时先静默续期再取档案）。
    pub fn spawn_msa_skin_fetch(&self, uuid: &str) {
        use crate::services::{http, msa, skin};
        let Some(account) = self.cfg.accounts.iter().find(|a| a.uuid == uuid).cloned() else {
            return;
        };
        let tx = self.tx.clone();
        let base = config::base_dir();
        std::thread::spawn(move || {
            let fetch = |token: &str| -> Result<Option<Vec<u8>>, String> {
                match msa::profile(token)? {
                    Some(p) => match p.skin_url {
                        Some(url) => Ok(Some(http::get_bytes(&url)?)),
                        None => Ok(None),
                    },
                    None => Ok(None),
                }
            };
            let mut result = fetch(&account.access_token);
            if result.is_err() && !account.refresh_token.is_empty() {
                if let Ok((token, expires_at, refresh)) =
                    msa::refresh_minecraft(&account.refresh_token)
                {
                    crate::app::emit(
                        &tx,
                        Event::MsaTokenUpdated {
                            uuid: account.uuid.clone(),
                            access_token: token.clone(),
                            refresh_token: refresh,
                            expires_at,
                        },
                    );
                    result = fetch(&token);
                }
            }
            if let Ok(Some(png)) = result {
                if skin::write_cache(&base, &account.uuid, &png).is_some() {
                    crate::app::emit(&tx, Event::SkinBytes(account.uuid.clone(), png));
                }
            }
        });
    }

    /// 后台拉取皮肤站皮肤（成功则写缓存并回传 UI 线程）。
    pub fn spawn_skin_fetch(&self, uuid: String, server: String) {
        if server.trim().is_empty() || uuid.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        let base = config::base_dir();
        std::thread::spawn(move || {
            if let Ok(bytes) = crate::services::auth::fetch_skin(&server, &uuid) {
                let _ = crate::services::skin::write_cache(&base, &uuid, &bytes);
                crate::app::emit(&tx, Event::SkinBytes(uuid, bytes));
            }
        });
    }

    // ---------------- 事件处理 ----------------

    fn drain_events(&mut self, ctx: &egui::Context) {
        let mut repaint = false;
        while let Ok(event) = self.rx.try_recv() {
            repaint = true;
            match event {
                Event::Log(line) => {
                    crate::services::log::append_main_log(std::slice::from_ref(&line));
                    self.logs.push(line);
                    self.scroll_logs_to_bottom = true;
                }
                Event::Versions(root, list) => {
                    if root != self.cfg.minecraft_root {
                        continue;
                    }
                    self.versions = list;
                    let keep = self
                        .selected_version
                        .clone()
                        .filter(|v| self.versions.contains(v));
                    let next = keep.or_else(|| self.versions.first().cloned());
                    if next != self.selected_version || self.inst.name.is_empty() {
                        self.select_version(next);
                    }
                    self.log(format!("版本列表刷新完成，共 {} 个实例", self.versions.len()));
                }
                Event::Java(root, list) => {
                    if root != self.cfg.minecraft_root {
                        continue;
                    }
                    self.log(format!("检测到 {} 个 Java 运行时", list.len()));
                    for j in &list {
                        self.log(format!(" - JDK ({}): {}", j.version, j.path));
                    }
                    self.java_list = list;
                    if self.cfg.selected_java_path.is_none() {
                        if let Some(first) = self.java_list.first() {
                            self.cfg.selected_java_path = Some(first.path.clone());
                            self.java_input = first.path.clone();
                            self.cfg_dirty = true;
                        }
                    }
                }
                Event::Manifest(result) => match result {
                    Ok(list) => {
                        self.log(format!("版本清单加载完成，共 {} 个正式版", list.len()));
                        self.docker.mc = list;
                    }
                    Err(e) => {
                        self.docker.status = format!("版本清单获取失败：{e}");
                        self.docker.status_error = true;
                        self.log_error(format!("版本清单获取失败：{e}"));
                    }
                },
                Event::LoaderVersions(list) => {
                    self.docker.loader_versions = list.iter().map(|v| v.version.clone()).collect();
                    self.docker.loader_builds = list.iter().map(|v| v.build).collect();
                    self.docker.loader_installers = list.iter().map(|v| v.installer.clone()).collect();
                    self.docker.loader_selected = self.docker.loader_versions.first().cloned();
                    if self.docker.loader_versions.is_empty() {
                        self.docker.status = "未找到适合该游戏版本的加载器版本".to_owned();
                        self.docker.status_error = true;
                    }
                }
                Event::Progress(done, total, text) => {
                    self.busy = true;
                    crate::services::progress::event(done, total, &text);
                    let pct = if total == 0 {
                        0.0
                    } else {
                        done as f32 / total as f32 * 100.0
                    };
                    self.docker.progress = pct;
                    self.docker.status = if total > 1 {
                        format!("[{done}/{total}] {text}")
                    } else {
                        text
                    };
                }
                Event::Install(installed, result) => {
                    self.busy = false;
                    self.docker.installing = false;
                    match result {
                        Ok(msg) => {
                            self.docker.status = msg.clone();
                            self.docker.status_error = false;
                            self.log(msg.clone());
                            self.toast(msg);
                            self.docker.progress = 100.0;
                            if let Some(name) = installed {
                                self.select_version(Some(name));
                            }
                            self.refresh_versions();
                        }
                        Err(e) => {
                            self.docker.status = e.clone();
                            self.docker.status_error = true;
                            self.log_error(format!("安装失败：{e}"));
                            self.toast("安装失败，详见日志");
                        }
                    }
                }
                Event::Search(id, result) => {
                    if !self.browser.finish_search(id) {
                        continue;
                    }
                    match result {
                        Ok((hits, total)) => {
                            self.browser.total = Some(total);
                            self.browser.pages = ((total as f32) / 20.0).ceil().max(1.0) as i32;
                            self.browser.hits = hits
                                .into_iter()
                                .map(|hit| BrowseHit {
                                    icon: if hit.icon_url.is_empty() {
                                        None
                                    } else {
                                        Some(hit.icon_url.clone())
                                    },
                                    hit,
                                })
                                .collect();
                            let noun = match self.dl_tab {
                                DlTab::Modpack => "整合包",
                                _ => match self.browser.kind {
                                    1 => "资源包",
                                    2 => "光影",
                                    _ => "模组",
                                },
                            };
                            self.browser.status = format!(
                                "共 {total} 个{noun}，第 {}/{} 页",
                                self.browser.page, self.browser.pages
                            );
                            // 逐个拉取图标
                            let hits: Vec<(String, String)> = self
                                .browser
                                .hits
                                .iter()
                                .map(|h| (h.hit.project_id.clone(), h.hit.icon_url.clone()))
                                .filter(|(_, url)| !url.is_empty())
                                .collect();
                            let tx = self.tx.clone();
                            std::thread::spawn(move || {
                                for (pid, url) in hits {
                                    let urls =
                                        crate::services::modrinth::cdn_candidates(&url);
                                    if let Ok(bytes) =
                                        crate::services::http::get_bytes_first(&urls)
                                    {
                                        crate::app::emit(&tx, Event::Icon(pid, bytes));
                                    }
                                }
                            });
                        }
                        Err(e) => {
                            self.browser.status = format!("搜索失败：{e}");
                            self.log_error(format!("Modrinth 搜索失败：{e}"));
                        }
                    }
                }
                Event::ModGroups(project_id, groups) => {
                    if self.mod_detail.is_some() {
                        if let Some(detail) = &mut self.mod_detail {
                            if detail.project_id == project_id {
                                detail.expanded = groups
                                    .iter()
                                    .map(|g| g.game_version == detail.current_mc())
                                    .collect();
                                detail.groups = groups;
                                detail.loading = false;
                            }
                        }
                    }
                }
                Event::ModInstalled(result) => {
                    self.busy = false;
                    self.docker.status.clear();
                    self.docker.progress = 0.0;
                    if let Some(detail) = &mut self.mod_detail {
                        detail.installing = false;
                        detail.status = match &result {
                            Ok(msg) => format!("安装成功：{msg}"),
                            Err(e) => format!("安装失败：{e}"),
                        };
                    }
                    match result {
                        Ok(msg) => {
                            self.log(msg.clone());
                            self.toast(msg);
                            self.refresh_mods();
                        }
                        Err(e) => {
                            self.log_error(e.clone());
                            self.toast("模组安装失败，详见日志");
                        }
                    }
                }
                Event::Icon(key, bytes) => {
                    self.pending_icons.push((key, bytes));
                }
                Event::SkinBytes(uuid, bytes) => {
                    self.set_skin_head(ctx, &uuid, &bytes);
                }
                Event::MsaLoginOk {
                    username,
                    uuid,
                    access_token,
                    refresh_token,
                    expires_at,
                } => {
                    self.account_busy = false;
                    let account = crate::services::config::AccountModel {
                        username: username.clone(),
                        uuid: uuid.clone(),
                        access_token,
                        account_type: "正版账户".to_owned(),
                        yggdrasil_server_url: None,
                        skin_path: None,
                        refresh_token,
                        token_expires_at: expires_at,
                    };
                    self.cfg.accounts.retain(|a| a.uuid != uuid);
                    self.cfg.accounts.push(account);
                    self.cfg.selected_account_uuid = Some(uuid.clone());
                    self.mark_dirty();
                    self.dialog = Dialog::None;
                    self.log_line(LogLine::new(
                        format!("正版登录成功：{username} ({uuid})"),
                        "@.launcher.Account",
                        LogLevel::Info,
                        false,
                    ));
                    self.toast(format!("已添加正版账户 {username}"));
                }
                Event::MsaLoginFailed(message) => {
                    self.account_busy = false;
                    if message.contains("已取消") {
                        self.log("正版登录已取消");
                        repaint = true;
                        continue;
                    }
                    if let Dialog::MicrosoftLogin(state) = &mut self.dialog {
                        state.waiting = false;
                        state.error = message.clone();
                    } else {
                        self.toast(format!("正版登录失败：{message}"));
                    }
                    self.log_error(format!("正版登录失败：{message}"));
                }
                Event::MsaTokenUpdated {
                    uuid,
                    access_token,
                    refresh_token,
                    expires_at,
                } => {
                    if let Some(account) = self.cfg.accounts.iter_mut().find(|a| a.uuid == uuid) {
                        account.access_token = access_token;
                        account.refresh_token = refresh_token;
                        account.token_expires_at = expires_at;
                        self.mark_dirty();
                        self.log("正版令牌已自动续期");
                    }
                }
                Event::Mods(versions_dir, rows, compat, installed) => {
                    let current = PathBuf::from(&self.cfg.minecraft_root)
                        .join("versions")
                        .join(&self.inst.name);
                    if versions_dir != current {
                        continue;
                    }
                    self.inst.mods = rows;
                    self.inst.compat = compat;
                    self.browser.installed = installed;
                    // 为本地模组补图标
                    let root = PathBuf::from(&self.cfg.minecraft_root);
                    let entries: Vec<(String, PathBuf, String)> = self
                        .inst
                        .mods
                        .iter()
                        .filter(|m| m.icon.is_none())
                        .map(|m| (m.file_name.clone(), m.path.clone(), m.project_id.clone()))
                        .collect();
                    if !entries.is_empty() {
                        let tx = self.tx.clone();
                        std::thread::spawn(move || {
                            let mut hashes = Vec::new();
                            let mut by_hash = HashMap::new();
                            for (_, path, _) in &entries {
                                if let Some(h) = mods::jar_sha1(path) {
                                    hashes.push(h.clone());
                                    by_hash.insert(h, path.clone());
                                }
                            }
                            let projects = modrinth::projects_for_hashes(&hashes);
                            for (hash, pid) in projects {
                                if let Some(path) = by_hash.get(&hash) {
                                    if let Some(bytes) = mods::icon_bytes(&root, path, &pid) {
                                        crate::app::emit(&tx, Event::Icon(format!("mod:{pid}"), bytes));
                                    }
                                }
                            }
                        });
                    }
                }
                Event::GameExit(code) => {
                    self.launching = false;
                    self.game = None;
                    self.run_started = None;
                    if self.cfg.game_launch_behavior_index == 1 {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    if code == 0 {
                        self.log("游戏进程已退出，退出代码: 0");
                    } else {
                        self.toast("游戏异常退出，正在生成诊断...");
                        self.analyze_crash();
                        self.log_line(LogLine::new(
                            format!("游戏进程已退出，退出代码: {code}"),
                            "@.launcher.ProcessBuilder",
                            LogLevel::Error,
                            false,
                        ));
                    }
                }
                Event::Worlds(list) => {
                    // 存档图标随列表一起解码为纹理
                    for w in &list {
                        if let Some(icon) = &w.icon {
                            self.ensure_icon(ctx, &format!("world:{}", w.folder), icon);
                        }
                    }
                    self.log(format!("存档扫描完成：{} 个世界", list.len()));
                    self.inst.worlds = list;
                    self.inst.worlds_loaded = true;
                }
                Event::Integrity(report) => {
                    self.inst.integrity_busy = false;
                    if report.is_ok() {
                        self.log(format!(
                            "完整性检查通过：已核对 {} 个文件",
                            report.checked
                        ));
                        self.toast("完整性检查通过");
                    } else {
                        self.log(format!(
                            "完整性检查发现 {} 个缺失文件",
                            report.missing.len()
                        ));
                        for note in &report.notes {
                            self.log_line(LogLine::new(
                                note.clone(),
                                "@.launcher.integrity",
                                LogLevel::Warn,
                                false,
                            ));
                        }
                    }
                    self.inst.integrity = Some(report);
                }
                Event::IntegrityRepaired(result) => {
                    self.busy = false;
                    self.inst.integrity_busy = false;
                    match result {
                        Ok(n) => {
                            self.toast(format!("已修复 {n} 个文件"));
                            self.log(format!("完整性修复完成：写入 {n} 个文件"));
                        }
                        Err(e) => {
                            self.log_error(format!("完整性修复失败：{e}"));
                            self.toast("修复失败，详见日志");
                        }
                    }
                }
                Event::ModUpdates(result) => {
                    self.inst.updates_busy = false;
                    self.inst.updates_checked = true;
                    self.busy = false;
                    self.docker.progress_indeterminate = false;
                    match result {
                        Ok(report) => {
                            let skipped = report.skipped_not_on_modrinth;
                            self.inst.updates_skipped = skipped;
                            let skip_note = if skipped > 0 {
                                format!("，已跳过 {skipped} 个未收录于 Modrinth 的模组")
                            } else {
                                String::new()
                            };
                            if report.updates.is_empty() {
                                if report.total == 0 {
                                    self.toast("该实例没有模组");
                                    self.log("模组更新检查完成：mods 目录为空");
                                } else {
                                    self.toast(format!("没有可更新的模组{skip_note}"));
                                    self.log(format!(
                                        "模组更新检查完成：没有可更新的模组（共 {} 个，Modrinth 匹配 {} 个{skip_note}）",
                                        report.total, report.matched
                                    ));
                                }
                            } else {
                                self.toast(format!(
                                    "发现 {} 个可更新的模组{skip_note}",
                                    report.updates.len()
                                ));
                                self.log(format!(
                                    "模组更新检查完成：{} 个可更新（共 {} 个，Modrinth 匹配 {} 个{skip_note}）",
                                    report.updates.len(),
                                    report.total,
                                    report.matched
                                ));
                            }
                            self.inst.updates = report.updates;
                        }
                        Err(e) => {
                            self.inst.updates_skipped = 0;
                            self.log_error(format!("检查模组更新失败：{e}"));
                            self.toast("检查更新失败（网络或 API 限流）");
                        }
                    }
                }
                Event::ModUpdated(result) => {
                    self.busy = false;
                    self.inst.updates_busy = false;
                    match result {
                        Ok(msg) => {
                            self.toast(msg.clone());
                            self.log(msg);
                            self.refresh_mods();
                            // 更新后重新检查，刷新剩余可更新项
                            self.check_mod_updates();
                        }
                        Err(e) => {
                            self.log_error(format!("更新模组失败：{e}"));
                            self.toast("更新失败，详见日志");
                        }
                    }
                }
                Event::Crash(analysis) => {
                    self.inst.crash_checked = true;
                    if let Some(a) = &analysis {
                        self.log(format!(
                            "崩溃诊断：{} 条命中（来源 {}）",
                            a.findings.len(),
                            a.source
                        ));
                    }
                    self.inst.crash = analysis;
                }
                Event::JavaInstalled(result) => {
                    self.busy = false;
                    self.java_dl_busy = false;
                    match result {
                        Ok((exe, version)) => {
                            self.java_dl_status = format!("已安装 Java {version}");
                            self.toast(format!("Java {version} 已就绪"));
                            self.log(format!("Java 运行时安装完成：{exe}（{version}）"));
                            self.cfg.selected_java_path = Some(exe);
                            self.mark_dirty();
                            self.refresh_java();
                        }
                        Err(e) => {
                            self.java_dl_status = format!("安装失败：{e}");
                            self.log_error(format!("Java 下载失败：{e}"));
                            self.toast("Java 下载失败，详见日志");
                        }
                    }
                }
                Event::PackImported(result) => {
                    self.busy = false;
                    self.docker.installing = false;
                    self.docker.progress = 0.0;
                    self.docker.status.clear();
                    self.dialog = Dialog::None;
                    match result {
                        Ok((instance, msg)) => {
                            self.toast(msg.clone());
                            self.log(msg);
                            self.select_version(Some(instance));
                            self.refresh_versions();
                            self.page = Page::Instance;
                        }
                        Err(e) => {
                            self.log_error(format!("整合包导入失败：{e}"));
                            self.toast("整合包导入失败，详见日志");
                        }
                    }
                }
                Event::PackExported(result) => {
                    self.busy = false;
                    self.docker.status.clear();
                    self.docker.progress = 0.0;
                    match result {
                        Ok(msg) => {
                            self.toast(msg.clone());
                            self.log(msg);
                        }
                        Err(e) => {
                            self.log_error(format!("导出整合包失败：{e}"));
                            self.toast("导出失败，详见日志");
                        }
                    }
                }
                Event::Resources(packs, shaders) => {
                    self.inst.resourcepacks = packs;
                    self.inst.shaderpacks = shaders;
                }
                Event::InstanceDeleted(result) => {
                    match result {
                        Ok(name) => {
                            self.toast(format!("实例 {name} 已删除"));
                            self.log(format!("实例已删除：{name}"));
                            self.select_version(None);
                            self.inst.name.clear();
                            self.inst.mods.clear();
                            self.inst.worlds.clear();
                            self.refresh_versions();
                        }
                        Err(e) => {
                            self.log_error(format!("删除实例失败：{e}"));
                            self.toast("删除实例失败，详见日志");
                        }
                    }
                }
                Event::SpeedTest(results) => {
                    self.speed_testing = false;
                    self.speed_results = results;
                    let best = self
                        .speed_results
                        .iter()
                        .enumerate()
                        .filter_map(|(i, v)| v.map(|ms| (i, ms)))
                        .min_by_key(|(_, ms)| *ms);
                    match best {
                        Some((i, ms)) => {
                            let name = match i {
                                0 => "BMCLAPI",
                                1 => "MCBBS",
                                _ => "Mojang 官方",
                            };
                            self.toast(format!("测速完成：{name} 最快（{ms} ms）"));
                            self.log(format!("下载源测速完成，最快：{name}（{ms} ms）"));
                        }
                        None => self.toast("测速失败，请检查网络"),
                    }
                }
                Event::ModrinthSpeedTest(results) => {
                    self.modrinth_speed_testing = false;
                    self.modrinth_speed_results = results;
                    let best = self
                        .modrinth_speed_results
                        .iter()
                        .enumerate()
                        .filter_map(|(i, v)| v.map(|ms| (i, ms)))
                        .min_by_key(|(_, ms)| *ms);
                    match best {
                        Some((i, ms)) => {
                            let name = if i == 0 { "Modrinth 官方" } else { "MCIM 镜像" };
                            self.toast(format!("Modrinth 测速完成：{name} 最快（{ms} ms）"));
                            self.log(format!("Modrinth 测速完成，最快：{name}（{ms} ms）"));
                        }
                        None => self.toast("Modrinth 测速失败，请检查网络"),
                    }
                }
                Event::UpdateChecked(result) => {
                    self.update_checking = false;
                    self.update_checked = true;
                    match result {
                        Ok(Some(info)) => {
                            self.log(format!(
                                "发现新版本 v{}（当前 v{}）",
                                info.version,
                                env!("CARGO_PKG_VERSION")
                            ));
                            self.toast(format!("发现新版本 v{}", info.version));
                            self.update_info = Some(info);
                        }
                        Ok(None) => {
                            self.log("启动器已是最新版本");
                            self.update_info = None;
                        }
                        Err(e) => {
                            self.log_error(format!("检查启动器更新失败：{e}"));
                        }
                    }
                }
                Event::Toast(msg) => self.toast(msg),
                Event::LoginOk(username, uuid, token, server) => {
                    self.account_busy = false;
                    let account = crate::services::config::AccountModel {
                        username: username.clone(),
                        uuid: uuid.clone(),
                        access_token: token,
                        account_type: "LittleSkin".to_owned(),
                        yggdrasil_server_url: Some(server),
                        skin_path: None,
                        refresh_token: String::new(),
                        token_expires_at: 0,
                    };
                    self.cfg.accounts.retain(|a| a.uuid != uuid);
                    self.cfg.accounts.push(account);
                    self.cfg.selected_account_uuid = Some(uuid.clone());
                    self.mark_dirty();
                    self.dialog = Dialog::None;
                    self.toast(format!("已添加账户 {username}"));
                    if let Some(acc) = self.cfg.accounts.iter().find(|a| a.uuid == uuid) {
                        let server = acc
                            .yggdrasil_server_url
                            .clone()
                            .unwrap_or_else(|| crate::services::auth::LITTLESKIN_API.to_owned());
                        self.spawn_skin_fetch(uuid.clone(), server);
                    }
                }
                Event::LoginFailed(message) => {
                    self.account_busy = false;
                    if let Dialog::Login(form) = &mut self.dialog {
                        form.busy = false;
                        form.error = message.clone();
                    }
                    self.log_error(format!("外置登录失败：{message}"));
                }
                Event::Launched(child, pid) => {
                    self.launching = true;
                    self.game = Some(crate::services::launch::RunningGame { child, pid });
                    self.run_started = Some(ctx.input(|i| i.time));
                    self.page = Page::Home;
                    self.log_line(LogLine::new(
                        format!("游戏进程已启动，PID = {pid}"),
                        "@.launcher.ProcessBuilder",
                        LogLevel::Info,
                        false,
                    ));
                }
            }
        }

        for (key, bytes) in std::mem::take(&mut self.pending_icons) {
            self.ensure_icon(ctx, &key, &bytes);
        }

        let dragging = ctx.input(|i| i.pointer.any_down());
        if self.cfg_dirty && !dragging {
            self.save_cfg();
        }
        if self.inst_dirty && !dragging {
            self.inst_dirty = false;
            let root = self.cfg.minecraft_root.clone();
            let name = self.inst.name.clone();
            crate::services::config::save_instance_config(&root, &name, &self.inst.cfg);
        }
        if repaint {
            ctx.request_repaint();
        }
    }

    /// 收集窗口内任意位置的鼠标左键按下（点击光效）与按住移动（拖尾）。
    fn collect_clicks(&mut self, ctx: &egui::Context) {
        if !self.cfg.click_effect || self.cfg.reduce_motion {
            return;
        }
        let time = ctx.input(|i| i.time);
        let scale = crate::fx::ui_scale(ctx.content_rect().height());
        // 指针移动即累计拖尾采样点（按紧左键时更亮，对应上游的 swipe）
        if let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) {
            let pressed = ctx.input(|i| i.pointer.primary_down());
            self.fx.trail_push(time, pos, scale, pressed);
        }
        let mut points: Vec<Pos2> = Vec::new();
        ctx.input(|i| {
            for event in &i.events {
                if let egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } = event
                {
                    points.push(*pos);
                }
            }
        });
        if std::env::var("SMCL_DEBUG_FX").is_ok() && !points.is_empty() {
            eprintln!("[fx] clicks={} at {:?}", points.len(), points);
        }
        for (i, pos) in points.into_iter().enumerate() {
            let seed = (time * 1000.0) as u32 ^ (pos.x as u32).wrapping_mul(73856093)
                ^ (pos.y as u32).wrapping_mul(19349663)
                ^ i as u32;
            self.fx.spawn(pos, time, seed);
        }
    }

    /// 拖拽文件到窗口：.mrpack 导入整合包，.jar 放入 mods，.zip 放入资源包。
    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });

        // 悬停提示：整个窗口覆盖一层半透明提示
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            let screen = ctx.content_rect();
            let painter =
                ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("drop_hint")));
            painter.rect_filled(screen, egui::CornerRadius::ZERO, alpha(NAVY, 0.25));
            let box_rect = Rect::from_center_size(screen.center(), Vec2::new(420.0, 120.0));
            painter.rect(
                box_rect,
                egui::CornerRadius::same(R_MD),
                alpha(Color32::WHITE, 0.95),
                Stroke::new(2.0, CYAN),
                egui::StrokeKind::Inside,
            );
            painter.text(
                box_rect.center() - Vec2::new(0.0, 16.0),
                egui::Align2::CENTER_CENTER,
                "松开以安装",
                font(F_TITLE),
                NAVY,
            );
            painter.text(
                box_rect.center() + Vec2::new(0.0, 18.0),
                egui::Align2::CENTER_CENTER,
                ".mrpack 导入整合包　·　.jar 放入 mods　·　.zip 放入 resourcepacks",
                font(F_CAPTION),
                MUTED,
            );
            ctx.request_repaint();
        }

        if dropped.is_empty() {
            return;
        }
        let instance = self.selected_version.clone().unwrap_or_default();
        for path in dropped {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            match ext.as_str() {
                "mrpack" => {
                    self.log(format!("拖入整合包：{}", path.display()));
                    self.import_modpack(path);
                }
                "jar" => {
                    if instance.is_empty() {
                        self.toast("请先选择一个实例再拖入模组");
                        continue;
                    }
                    let dir = self.cfg.mods_dir(&instance);
                    let _ = std::fs::create_dir_all(&dir);
                    let target = dir.join(path.file_name().unwrap_or_default());
                    match std::fs::copy(&path, &target) {
                        Ok(_) => {
                            self.toast(format!(
                                "已安装模组：{}",
                                target.file_name().unwrap_or_default().to_string_lossy()
                            ));
                            self.log(format!("拖拽安装模组 → {}", target.display()));
                            self.refresh_mods();
                        }
                        Err(e) => {
                            self.toast(format!("复制模组失败：{e}"));
                            self.log_error(format!("拖拽安装失败：{e}"));
                        }
                    }
                }
                "zip" => {
                    if instance.is_empty() {
                        self.toast("请先选择一个实例再拖入资源包");
                        continue;
                    }
                    let dir = self.cfg.game_dir(&instance).join("resourcepacks");
                    let _ = std::fs::create_dir_all(&dir);
                    let target = dir.join(path.file_name().unwrap_or_default());
                    match std::fs::copy(&path, &target) {
                        Ok(_) => {
                            self.toast(format!(
                                "已放入资源包：{}",
                                target.file_name().unwrap_or_default().to_string_lossy()
                            ));
                            self.log(format!("拖拽安装资源包 → {}", target.display()));
                            self.load_instance_resources();
                        }
                        Err(e) => {
                            self.toast(format!("复制资源包失败：{e}"));
                            self.log_error(format!("拖拽安装失败：{e}"));
                        }
                    }
                }
                _ => self.toast("只支持 .mrpack、.jar、.zip"),
            }
        }
    }

    // ---------------- 顶栏 ----------------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new()
            .fill(PAPER)
            .inner_margin(egui::Margin {
                left: 24,
                right: 24,
                top: 10,
                bottom: 8,
            });
        egui::Panel::top("smcl_topbar")
            .frame(frame)
            .exact_size(76.0)
            .show(ui, |ui| {
                let rect = ui.max_rect();
                paint::top_bar_triangles(ui.painter(), rect.expand2(Vec2::new(24.0, 12.0)));
                // 顶栏底部细阴影线
                ui.painter().line_segment(
                    [rect.left_bottom(), rect.right_bottom()],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x2d, 0x4c, 0x72, 0x14)),
                );
                // 全局任务进度：顶栏底边的细进度线，任意页面都可见
                if self.busy || self.docker.installing {
                    let track = Rect::from_min_max(
                        Pos2::new(rect.left(), rect.bottom() - 3.0),
                        Pos2::new(rect.right(), rect.bottom()),
                    );
                    let p = ui.painter();
                    p.rect_filled(track, egui::CornerRadius::ZERO, Color32::from_rgb(0xcf, 0xe2, 0xee));
                    if self.docker.progress_indeterminate {
                        let t = ui.input(|i| i.time) as f32;
                        let seg = (track.width() * 0.18).max(80.0);
                        let travel = track.width() + seg;
                        let x = ((t * 0.55) % 1.0) * travel - seg;
                        let left = (track.left() + x).max(track.left());
                        let right = (track.left() + x + seg).min(track.right());
                        if right > left {
                            p.rect_filled(
                                Rect::from_min_max(Pos2::new(left, track.top()), Pos2::new(right, track.bottom())),
                                egui::CornerRadius::ZERO,
                                CYAN,
                            );
                        }
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                    } else {
                        let w = track.width() * (self.docker.progress / 100.0).clamp(0.0, 1.0);
                        if w > 0.5 {
                            p.rect_filled(
                                Rect::from_min_size(track.left_top(), Vec2::new(w, track.height())),
                                egui::CornerRadius::ZERO,
                                CYAN,
                            );
                        }
                    }
                }
                ui.horizontal(|ui| {
                    // 品牌标志（全程序唯一）
                    if let Some(logo) = &self.logo {
                        let h = 38.0;
                        let w = h * (logo.resolution()[0] as f32 / logo.resolution()[1] as f32);
                        ui.add(egui::Image::new((logo.id(), Vec2::new(w, h))));
                    } else {
                        widgets::galley(ui, "SMCL", 22.0, NAVY, true, f32::INFINITY);
                    }
                    ui.add_space(12.0);
                    // 分隔线
                    let (sep, _) = ui.allocate_exact_size(Vec2::new(1.0, 34.0), Sense::hover());
                    ui.painter().rect_filled(sep, egui::CornerRadius::ZERO, LINE);
                    ui.add_space(12.0);
                    // 当前栏目标题（子页面只换标题，不重复品牌标志）
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        let title = self.page.title();
                        let r = widgets::galley(ui, title, F_HEAD, NAVY, true, 200.0);
                        ui.painter().line_segment(
                            [
                                Pos2::new(r.left(), r.bottom() + 5.0),
                                Pos2::new(r.left() + r.width() * 0.62, r.bottom() + 5.0),
                            ],
                            Stroke::new(3.0, alpha(YELLOW_LINE, 0.94)),
                        );
                        widgets::galley(
                            ui,
                            "Schale Minecraft Launcher",
                            F_CAPTION,
                            MUTED_SOFT,
                            false,
                            f32::INFINITY,
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let account = self.cfg.selected_account().cloned();
                        let (name, kind) = match &account {
                            Some(a) => (a.username.clone(), a.kind_label().to_owned()),
                            None => ("未登录账号".to_owned(), "点击添加账户".to_owned()),
                        };
                        let face = account
                            .as_ref()
                            .and_then(|a| self.skin_heads.get(&a.uuid))
                            .cloned();
                        if widgets::account_chip(ui, &name, &kind, face.as_ref()) {
                            self.page = Page::Accounts;
                        }
                        ui.add_space(4.0);
                        widgets::badge(
                            ui,
                            &format!("v{}", env!("CARGO_PKG_VERSION")),
                            CHIP_BG,
                            MUTED,
                        );
                    });
                });
            });
    }

    // ---------------- 底部导航 ----------------

    fn bottom_nav(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new().fill(Color32::from_white_alpha(235));
        egui::Panel::bottom("smcl_nav")
            .frame(frame)
            .exact_size(76.0)
            .show(ui, |ui| {
                let rect = ui.max_rect();
                // 顶部青色细线
                ui.painter().line_segment(
                    [rect.left_top(), Pos2::new(rect.right(), rect.top())],
                    Stroke::new(2.0, alpha(CYAN, 0.85)),
                );
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    let items = [
                        (Page::Home, widgets::NavIcon::Home),
                        (Page::Download, widgets::NavIcon::Download),
                        (Page::Instance, widgets::NavIcon::Instance),
                        (Page::Settings, widgets::NavIcon::Settings),
                    ];
                    let total_w = rect.width() - 250.0;
                    let each = (total_w / 4.0).clamp(96.0, 170.0);
                    for (page, icon) in items {
                        let active = self.page == page;
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(each, 66.0), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let p = ui.painter();
                        if resp.hovered() {
                            p.rect_filled(
                                r.shrink2(Vec2::new(8.0, 6.0)),
                                egui::CornerRadius::same(8),
                                alpha(CYAN, 0.10),
                            );
                        }
                        let icon_rect = Rect::from_center_size(
                            Pos2::new(r.center().x, r.top() + 24.0),
                            Vec2::splat(30.0),
                        );
                        widgets::nav_icon(p, icon_rect, icon, active);
                        p.text(
                            Pos2::new(r.center().x, r.bottom() - 12.0),
                            Align2::CENTER_CENTER,
                            page.title(),
                            font(if active { 13.5 } else { 12.5 }),
                            if active { NAVY } else { MUTED },
                        );
                        if active {
                            let y = r.bottom() - 3.0;
                            p.line_segment(
                                [
                                    Pos2::new(r.center().x - 18.0, y),
                                    Pos2::new(r.center().x + 18.0, y),
                                ],
                                Stroke::new(3.5, YELLOW_LINE),
                            );
                        }
                        if resp.clicked() {
                            self.page = page;
                            if page == Page::Instance {
                                self.ensure_instance_loaded();
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(20.0);
                        let r = ui.allocate_exact_size(Vec2::new(78.0, 18.0), Sense::hover()).0;
                        paint::motif_quartet(ui.painter(), r);
                        ui.add_space(8.0);
                        let time = chrono::Local::now().format("%H:%M").to_string();
                        widgets::galley(ui, &time, 11.5, MUTED_SOFT, false, f32::INFINITY);
                    });
                });
            });
    }

    // ---------------- 主内容 ----------------

    fn central(&mut self, root: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::TRANSPARENT))
            .show(root, |ui| {
                let rect = ui.max_rect();
                let time = ui.ctx().input(|i| i.time);
                paint::background(ui.painter(), rect, time, self.cfg.reduce_motion);

                ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(22.0, 14.0))), |ui| {
                    match self.page {
                        Page::Home => crate::pages::home::ui(self, ui),
                        Page::Download => crate::pages::download::ui(self, ui),
                        Page::Instance => crate::pages::instance::ui(self, ui),
                        Page::Settings => crate::pages::settings::ui(self, ui),
                        Page::Accounts => crate::pages::accounts::ui(self, ui),
                    }
                });
            });
    }

    // ---------------- 提示 ----------------

    fn show_toast(&mut self, ctx: &egui::Context) {
        let Some((text, born)) = self.toast.clone() else {
            return;
        };
        if born == 0.0 {
            self.toast = Some((text.clone(), ctx.input(|i| i.time)));
            ctx.request_repaint();
            return;
        }
        let now = ctx.input(|i| i.time);
        let age = now - born;
        if age > 3.2 {
            self.toast = None;
            return;
        }
        let alpha_f = if age > 2.6 {
            ((3.2 - age) / 0.6).clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        let screen = ctx.content_rect();
        let galley = ctx.fonts_mut(|f| {
            f.layout(
                text.clone(),
                font(F_SMALL),
                alpha(Color32::WHITE, alpha_f),
                screen.width() * 0.6,
            )
        });
        let w = galley.size().x + 64.0;
        let h = galley.size().y + 22.0;
        let rect = Rect::from_min_size(
            Pos2::new(screen.center().x - w * 0.5, screen.bottom() - h - 96.0),
            Vec2::new(w, h),
        );
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            Id::new("toast"),
        ));
        painter.rect(
            rect,
            egui::CornerRadius::same(3),
            alpha(NAVY, alpha_f),
            Stroke::NONE,
            egui::StrokeKind::Inside,
        );
        painter.rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(5.0, rect.height())),
            egui::CornerRadius::ZERO,
            alpha(CYAN, alpha_f),
        );
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left() + 12.0, rect.center().y - 9.0),
                Vec2::splat(18.0),
            ),
            egui::CornerRadius::same(9),
            alpha(CYAN, alpha_f),
        );
        widgets::glyph(
            &painter,
            Rect::from_min_size(
                Pos2::new(rect.left() + 12.0, rect.center().y - 9.0),
                Vec2::splat(18.0),
            ),
            widgets::Icon::Check,
            alpha(NAVY, alpha_f),
        );
        painter.galley(
            rect.min + Vec2::new(44.0, (h - galley.size().y) * 0.5),
            galley,
            alpha(Color32::WHITE, alpha_f),
        );
        ctx.request_repaint();
    }
}

pub fn load_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    load_texture_from_bytes(ctx, name, bytes)
}

pub fn load_texture_from_bytes(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
) -> Option<TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(name, color, egui::TextureOptions::LINEAR))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        crate::theme::REDUCE_MOTION.store(self.cfg.reduce_motion, std::sync::atomic::Ordering::Relaxed);

        if !self.size_checked {
            self.size_checked = true;
            if let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) {
                let cur = ctx.input(|i| i.content_rect().size());
                if cur.x > monitor.x || cur.y > monitor.y {
                    let target = Vec2::new(
                        cur.x.min((monitor.x - 40.0).max(940.0)),
                        cur.y.min((monitor.y - 80.0).max(600.0)),
                    );
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
                    self.log(format!(
                        "记住的窗口尺寸 {:.0}×{:.0} 超出当前显示器，已调整为 {:.0}×{:.0}",
                        cur.x, cur.y, target.x, target.y
                    ));
                }
            }
        }

        // 记住窗口尺寸（去抖：仅尺寸变化且指针已抬起时写入）
        let screen = ctx.input(|i| i.content_rect().size());
        if (screen.x - self.cfg.window_width).abs() > 2.0
            || (screen.y - self.cfg.window_height).abs() > 2.0
        {
            self.cfg.window_width = screen.x;
            self.cfg.window_height = screen.y;
            self.mark_dirty();
        }

        // 快捷键
        let (f5, ctrl_l, ctrl_1_4) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::F5),
                i.modifiers.command && i.key_pressed(egui::Key::L),
                (1..=4).find(|n| i.modifiers.command && i.key_pressed(digit_key(*n))),
            )
        });
        if f5 {
            self.refresh_versions();
            self.toast("已刷新版本与 Java");
            self.refresh_java();
        }
        if ctrl_l {
            self.start_launch(ctx);
        }
        if let Some(n) = ctrl_1_4 {
            self.page = match n {
                1 => Page::Home,
                2 => Page::Download,
                3 => Page::Instance,
                _ => Page::Settings,
            };
            if self.page == Page::Instance {
                self.ensure_instance_loaded();
            }
        }

        self.drain_events(ctx);
        // 全局任务进度优先：任何后台下载/安装都会在这里刷新状态条
        if let Some(snap) = crate::services::progress::snapshot() {
            self.busy = true;
            self.docker.progress = (snap.fraction * 100.0).clamp(0.0, 100.0);
            self.docker.progress_indeterminate = snap.indeterminate;
            self.docker.status = if snap.detail.is_empty() {
                snap.title.clone()
            } else if snap.title.is_empty() {
                snap.detail.clone()
            } else {
                format!("{} · {}", snap.title, snap.detail)
            };
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        } else {
            self.docker.progress_indeterminate = false;
        }
        self.handle_drops(ctx);
        self.collect_clicks(ctx);
        self.top_bar(ui);
        self.bottom_nav(ui);
        self.central(ui);

        // 弹窗（在页面之上）
        crate::pages::dialogs::ui(self, ctx);

        if self.launching {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        // 背景几何呼吸需要持续重绘（约 12fps；窗口失焦或关闭动态效果时停止）
        if !self.cfg.reduce_motion && ctx.input(|i| i.focused) {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }

        // 点击光效（Tooltip 图层，覆盖所有弹窗，不拦截输入）
        if self.cfg.click_effect && !self.cfg.reduce_motion {
            let time = ctx.input(|i| i.time);
            let screen_h = ctx.content_rect().height();
            self.fx.tick(time);
            self.fx.draw(ctx, time, screen_h);
            if self.fx.is_alive(time) {
                ctx.request_repaint();
            }
        }

        self.show_toast(ctx);
    }
}

impl App {
    /// 供页面使用：共享的「安装状态条」
    pub fn progress_bar(&mut self, ui: &mut egui::Ui) {
        if self.docker.installing || self.busy {
            ui.add_space(6.0);
            widgets::progress_ex(
                ui,
                self.docker.progress,
                6.0,
                self.docker.progress_indeterminate,
            );
            ui.add_space(4.0);
            let color = if self.docker.status_error {
                DANGER_TEXT
            } else {
                MUTED
            };
            widgets::galley(
                ui,
                &self.docker.status,
                F_CAPTION,
                color,
                false,
                ui.available_width(),
            );
        } else if !self.docker.status.is_empty() {
            ui.add_space(4.0);
            let color = if self.docker.status_error {
                DANGER_TEXT
            } else {
                MUTED
            };
            widgets::galley(
                ui,
                &self.docker.status,
                F_CAPTION,
                color,
                false,
                ui.available_width(),
            );
        }
    }
}

fn digit_key(n: usize) -> egui::Key {
    match n {
        1 => egui::Key::Num1,
        2 => egui::Key::Num2,
        3 => egui::Key::Num3,
        _ => egui::Key::Num4,
    }
}

/// 单文件分片数：按并发设置放大，上限 16 路。
/// 实测 Modrinth CDN 限单连接约 25 KB/s，多路并行可达 120–250 KB/s。
pub fn chunk_count_for_threads(threads: usize) -> usize {
    (threads * 2).clamp(2, 16)
}

#[cfg(test)]
mod browser_tests {
    use super::Browser;

    #[test]
    fn changing_instance_discards_previous_search_even_if_it_finishes_late() {
        let mut browser = Browser::default();
        browser.query = "sodium".to_owned();
        browser.sort = 1;
        let previous = browser.begin_search(3);
        browser.invalidate_search();
        assert!(!browser.loading && !browser.auto_started);
        assert_eq!((browser.page, browser.pages, browser.total), (1, 1, None));
        assert_eq!(browser.query, "sodium");
        assert_eq!(browser.sort, 1);
        let current = browser.begin_search(1);
        assert!(!browser.finish_search(previous));
        assert!(browser.loading);
        assert!(browser.finish_search(current));
        assert!(!browser.loading);
    }
}
