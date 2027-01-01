//! 弹窗：目录选择、实例重命名、外置登录、确认操作、模组详情。
//!
//! 统一使用 `widgets::modal` 外壳：暗遮罩 + 标题带（左三角/居中标题/黄线/藏青叉）
//! + 独立滚动的内容区 + 固定 footer。

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Color32, Layout, Rect, ScrollArea, Sense, Vec2};

use crate::app::{App, ConfirmAction, Dialog, LoginForm};
use crate::pages::{accounts, download as download_page};
use crate::services::{mods, system};
use crate::theme::*;
use crate::widgets::{self, Btn, BtnKind, Icon, ModalResult, ModalSpec};

pub fn ui(app: &mut App, ctx: &egui::Context) {
    if app.mod_detail.is_some() {
        mod_detail(app, ctx);
        return;
    }

    let dialog = std::mem::replace(&mut app.dialog, Dialog::None);
    match dialog {
        Dialog::None => {}
        Dialog::Folder(path) => folder(app, ctx, path, false),
        Dialog::AddGameRoot(path) => folder(app, ctx, path, true),
        Dialog::SkinFile { uuid, dir, selected } => skin_file(app, ctx, &uuid, &dir, &selected),
        Dialog::RenameInstance(name) => rename_instance(app, ctx, name),
        Dialog::Login(form) => login(app, ctx, form),
        Dialog::MicrosoftLogin(state) => microsoft_login(app, ctx, state),
        Dialog::Confirm {
            title,
            text,
            action,
        } => confirm(app, ctx, title, text, action),
        Dialog::ImportPack {
            dir,
            path,
            error,
            busy,
        } => import_pack(app, ctx, dir, path, error, busy),
        Dialog::LaunchPreview(command) => launch_preview(app, ctx, command),
        Dialog::ModDetail => {}
    }
}

/// 选择离线皮肤 PNG：与目录选择器同款，额外列出当前目录的 .png 文件。
fn skin_file(app: &mut App, ctx: &egui::Context, uuid: &str, dir: &str, selected: &str) {
    let mut current = PathBuf::from(dir);
    if !current.is_dir() {
        current = app
            .cfg
            .accounts
            .iter()
            .find(|a| a.uuid == uuid)
            .and_then(|a| a.skin_path.clone())
            .and_then(|p| PathBuf::from(p).parent().map(Path::to_path_buf))
            .unwrap_or_else(|| {
                std::env::var("HOME")
                    .or_else(|_| std::env::var("USERPROFILE"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| PathBuf::from("."))
            });
    }
    let mut navigate: Option<PathBuf> = None;
    let mut pick: Option<PathBuf> = None;
    let mut chosen = selected.to_owned();
    let mut accepted = false;
    let mut cancelled = false;

    let (result, _) = widgets::modal(
        ctx,
        ModalSpec {
            id: "dlg_skin_file",
            title: "选择皮肤（PNG）",
            width: 640.0,
            max_height: 540.0,
            height: 470.0,
        },
        |ui| {
            widgets::galley(
                ui,
                &current.display().to_string(),
                F_SMALL,
                INK,
                true,
                ui.available_width(),
            );
            ui.add_space(6.0);
            let mut dirs: Vec<PathBuf> = Vec::new();
            let mut files: Vec<PathBuf> = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&current) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        dirs.push(p);
                    } else if p
                        .extension()
                        .map(|x| x.eq_ignore_ascii_case("png"))
                        .unwrap_or(false)
                    {
                        files.push(p);
                    }
                }
            }
            dirs.sort();
            files.sort();
            ScrollArea::vertical()
                .id_salt("skin_file_scroll")
                .max_height(320.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if let Some(parent) = current.parent() {
                        if widgets::button(ui, Btn::new(".. 上级目录", BtnKind::Ghost).h(32.0)) {
                            navigate = Some(parent.to_path_buf());
                        }
                    }
                    for d in &dirs {
                        let label = format!(
                            "▶  {}",
                            d.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        );
                        if widgets::button(
                            ui,
                            Btn::new(&label, BtnKind::White).h(34.0).w(ui.available_width() - 8.0),
                        ) {
                            navigate = Some(d.clone());
                        }
                        ui.add_space(2.0);
                    }
                    for f in &files {
                        let name = f
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let is_sel = chosen == f.display().to_string();
                        let label = format!("{}  {}", if is_sel { "◆" } else { "◇" }, name);
                        if widgets::button(
                            ui,
                            Btn::new(&label, if is_sel { BtnKind::Secondary } else { BtnKind::White })
                                .h(34.0)
                                .w(ui.available_width() - 8.0),
                        ) {
                            pick = Some(f.clone());
                        }
                        ui.add_space(2.0);
                    }
                    if dirs.is_empty() && files.is_empty() {
                        widgets::galley(ui, "此目录下没有子目录或 PNG 文件", F_CAPTION, MUTED, false, 400.0);
                    }
                });
        },
        |ui| {
            let can_use = !chosen.is_empty();
            if widgets::button(
                ui,
                Btn::new("使用此皮肤", BtnKind::Accent).h(40.0).enabled(can_use),
            ) {
                accepted = true;
            }
            if widgets::button(ui, Btn::new("取消", BtnKind::Secondary).h(40.0)) {
                cancelled = true;
            }
        },
    );
    if let Some(p) = pick {
        chosen = p.display().to_string();
    }
    if matches!(result, ModalResult::Closed) {
        return;
    }
    if let Some(next) = navigate {
        app.dialog = Dialog::SkinFile {
            uuid: uuid.to_owned(),
            dir: next.display().to_string(),
            selected: chosen,
        };
        return;
    }
    if accepted && !chosen.is_empty() {
        accounts::set_offline_skin(app, ctx, uuid, Path::new(&chosen));
        return;
    }
    if !cancelled {
        app.dialog = Dialog::SkinFile {
            uuid: uuid.to_owned(),
            dir: current.display().to_string(),
            selected: chosen,
        };
    }
}

fn folder(app: &mut App, ctx: &egui::Context, path: String, add_root: bool) {
    let mut current = PathBuf::from(&path);
    if current.as_os_str().is_empty() {
        current = PathBuf::from(&app.cfg.minecraft_root);
    }
    let mut navigate: Option<PathBuf> = None;
    let mut accepted = false;
    let mut cancelled = false;

    let (result, _) = widgets::modal(
        ctx,
        ModalSpec {
            id: "dlg_folder",
            title: if add_root { "添加游戏根目录" } else { "选择游戏根目录" },
            width: 620.0,
            max_height: 520.0,
            height: 470.0,
        },
        |ui| {
            widgets::galley(
                ui,
                &current.display().to_string(),
                F_SMALL,
                INK,
                true,
                ui.available_width(),
            );
            ui.add_space(6.0);
            let mut entries: Vec<PathBuf> = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&current) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        entries.push(p);
                    }
                }
            }
            entries.sort();
            ScrollArea::vertical()
                .id_salt("folder_scroll")
                .max_height(320.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if let Some(parent) = current.parent() {
                        if widgets::button(ui, Btn::new(".. 上级目录", BtnKind::Ghost).h(32.0)) {
                            navigate = Some(parent.to_path_buf());
                        }
                    }
                    for dir in entries {
                        let label = format!(
                            "{}  {}",
                            if dir.join("versions").is_dir() {
                                "◆"
                            } else {
                                "▶"
                            },
                            dir.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        );
                        if widgets::button(ui, Btn::new(&label, BtnKind::White).h(34.0).w(ui.available_width() - 8.0)) {
                            navigate = Some(dir);
                        }
                        ui.add_space(2.0);
                    }
                });
        },
        |ui| {
            if widgets::button(
                ui,
                Btn::new(
                    if add_root { "添加并切换" } else { "使用此目录" },
                    BtnKind::Accent,
                )
                .h(40.0),
            ) {
                accepted = true;
            }
            if widgets::button(ui, Btn::new("取消", BtnKind::Secondary).h(40.0)) {
                cancelled = true;
            }
        },
    );
    if matches!(result, ModalResult::Closed) {
        return;
    }

    if let Some(next) = navigate {
        app.dialog = if add_root {
            Dialog::AddGameRoot(next.display().to_string())
        } else {
            Dialog::Folder(next.display().to_string())
        };
        return;
    }
    if accepted {
        let chosen = current.display().to_string();
        if add_root && app.cfg.has_game_root(&chosen) {
            app.toast("该游戏根目录已经添加");
        } else {
            app.switch_game_root(chosen.clone());
            app.toast(if add_root {
                "已添加并切换游戏根目录"
            } else {
                "游戏根目录已切换"
            });
        }
        return;
    }
    if !cancelled {
        app.dialog = if add_root {
            Dialog::AddGameRoot(current.display().to_string())
        } else {
            Dialog::Folder(current.display().to_string())
        };
    }
}

fn rename_instance(app: &mut App, ctx: &egui::Context, old: String) {
    // 复用 acct.editing 保存重命名草稿（键值固定为 "__rename__"）。
    // 草稿必须跨帧保留：每一帧都不能把输入框重置回旧名称，否则打字会被吞掉。
    let mut input = match app.acct.editing.take() {
        Some((key, value)) if key == "__rename__" => value,
        _ => old.clone(),
    };
    let mut accept = false;
    let mut cancel = false;

    let (modal_result, _) = widgets::modal(
        ctx,
        ModalSpec {
            id: "dlg_rename",
            title: "重命名实例",
            width: 520.0,
            max_height: 360.0,
            height: 300.0,
        },
        |ui| {
            widgets::galley(
                ui,
                &format!("当前实例：{old}"),
                F_SMALL,
                INK,
                true,
                ui.available_width(),
            );
            ui.add_space(8.0);
            widgets::field(ui, "新实例名称", &mut input, "例如 MyPack");
            widgets::hint_wrapped(
                ui,
                "版本目录、版本 JSON 与内部 id 会一起改名；名称不能与基础版本相同。",
            );
        },
        |ui| {
            if widgets::button(ui, Btn::new("确认重命名", BtnKind::Accent).h(40.0)) {
                accept = true;
            }
            if widgets::button(ui, Btn::new("取消", BtnKind::Secondary).h(40.0)) {
                cancel = true;
            }
        },
    );

    if cancel || matches!(modal_result, ModalResult::Closed) {
        app.acct.editing = None;
        return;
    }
    if accept {
        let new_name = input.trim().to_owned();
        if new_name.is_empty() || new_name == old {
            app.toast("请输入不同的实例名称");
            app.acct.editing = Some(("__rename__".to_owned(), input));
            app.dialog = Dialog::RenameInstance(old);
            return;
        }
        if let Err(e) = system::validate_name(&new_name, &old, system::LoaderKind::Vanilla) {
            app.toast(e);
            app.acct.editing = Some(("__rename__".to_owned(), input));
            app.dialog = Dialog::RenameInstance(old);
            return;
        }
        let versions_root = PathBuf::from(&app.cfg.minecraft_root).join("versions");
        match system::rename_version_dir(&versions_root, &old, &new_name) {
            Ok(()) => {
                app.acct.editing = None;
                app.log(format!("实例已重命名：{old} → {new_name}"));
                app.toast("实例重命名完成");
                app.refresh_versions();
                app.select_version(Some(new_name));
            }
            Err(e) => {
                app.toast(format!("重命名失败：{e}"));
                app.log_error(format!("重命名失败：{e}"));
                app.acct.editing = Some(("__rename__".to_owned(), input));
                app.dialog = Dialog::RenameInstance(old);
            }
        }
        return;
    }
    // 仍在输入：保存草稿并保持弹窗
    app.acct.editing = Some(("__rename__".to_owned(), input));
    app.dialog = Dialog::RenameInstance(old);
}

fn login(app: &mut App, ctx: &egui::Context, form: LoginForm) {
    let mut username = form.username.clone();
    let mut password = form.password.clone();
    let mut submit = false;
    let mut cancel = false;
    let busy = form.busy;
    let error = form.error.clone();

    let (modal_result, _) = widgets::modal(
        ctx,
        ModalSpec {
            id: "dlg_login",
            title: "LittleSkin 外置登录",
            width: 520.0,
            max_height: 420.0,
            height: 380.0,
        },
        |ui| {
            widgets::hint_wrapped(
                ui,
                "使用 LittleSkin 皮肤站账户登录，可获得外置皮肤与 Yggdrasil 认证令牌。密码仅用于本次登录请求。",
            );
            ui.add_space(8.0);
            let r1 = widgets::field(ui, "邮箱 / 用户名", &mut username, "you@example.com");
            let r2 = widgets::field_password(ui, "密码", &mut password, "请输入密码");
            let _ = (r1, r2);
            widgets::error_text(ui, &error);
            if busy {
                widgets::galley(
                    ui,
                    "正在登录...",
                    F_SMALL,
                    MUTED,
                    false,
                    ui.available_width(),
                );
            }
        },
        |ui| {
            if widgets::button(
                ui,
                Btn::new(if busy { "登录中..." } else { "登录" }, BtnKind::Accent)
                    .h(40.0)
                    .enabled(!busy),
            ) {
                submit = true;
            }
            if widgets::button(ui, Btn::new("取消", BtnKind::Secondary).h(40.0)) {
                cancel = true;
            }
        },
    );

    if cancel || matches!(modal_result, ModalResult::Closed) {
        return;
    }
    if submit {
        accounts::login(app, username.clone(), password.clone());
        // 保留弹窗并进入 busy 态，等待 LoginOk/LoginFailed 事件
        if let Dialog::Login(_) = app.dialog {
        } else {
            app.dialog = Dialog::Login(LoginForm {
                username,
                password,
                error: String::new(),
                busy: true,
            });
        }
        return;
    }
    app.dialog = Dialog::Login(LoginForm {
        username,
        password,
        error,
        busy,
    });
}

/// 正版（Microsoft）登录弹窗：等待浏览器回跳 / 失败提示。
fn microsoft_login(app: &mut App, ctx: &egui::Context, state: crate::app::MsLoginState) {
    let mut retry = false;
    let mut reopen = false;
    let mut cancel = false;
    let waiting = state.waiting;
    let url = state.url.clone();

    let (modal_result, _) = widgets::modal(
        ctx,
        ModalSpec {
            id: "dlg_ms_login",
            title: "正版账户登录（Microsoft）",
            width: 560.0,
            max_height: 480.0,
            height: 420.0,
        },
        |ui| {
            if waiting {
                widgets::hint_wrapped(
                    ui,
                    "已在浏览器中打开 Microsoft 登录页。请用要绑定的 Microsoft 账户登录并同意权限，\
                     完成后本窗口会自动关闭；登录页提示「登录成功」后即可回到启动器。",
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    widgets::galley(ui, "正在等待浏览器回调…", F_SMALL, INK, true, 300.0);
                });
                ui.add_space(6.0);
                widgets::hint_wrapped(ui, "浏览器没有打开？复制下面的链接到浏览器中访问：");
                let mut copy_url = url.clone();
                widgets::field(ui, "", &mut copy_url, "授权链接");
                ui.add_space(4.0);
                if widgets::button(ui, Btn::new("复制链接", BtnKind::Secondary).h(32.0).small()) {
                    ui.ctx().copy_text(url.clone());
                    app.toast("已复制授权链接");
                }
                ui.add_space(8.0);
                widgets::note(
                    ui,
                    "只请求 XboxLive.signin 与 offline_access（用于续期）；令牌保存在本机 config.json，\
                     不会上传到任何第三方。",
                );
            } else {
                widgets::error_text(ui, &state.error);
                ui.add_space(8.0);
                widgets::hint_wrapped(
                    ui,
                    "常见原因：账户未创建 Xbox 档案、未购买 Minecraft Java 版、网络无法访问 Microsoft 服务；\
                     若提示「不在第三方应用白名单」，需要为 Azure 客户端 ID 向 Mojang 提交白名单申请\
                     （aka.ms/mce-reviewappid）。",
                );
            }
        },
        |ui| {
            if waiting {
                if widgets::button(ui, Btn::new("重新打开浏览器", BtnKind::Secondary).h(40.0)) {
                    reopen = true;
                }
            } else if widgets::button(ui, Btn::new("重试", BtnKind::Accent).h(40.0)) {
                retry = true;
            }
            if widgets::button(ui, Btn::new("取消", BtnKind::Secondary).h(40.0)) {
                cancel = true;
            }
        },
    );

    if cancel || matches!(modal_result, ModalResult::Closed) {
        // 通知后台线程停止等待回调
        app.msa_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        app.account_busy = false;
        return;
    }
    if reopen {
        system::open_url(&url);
    }
    if retry {
        app.start_msa_login();
        return;
    }
    app.dialog = Dialog::MicrosoftLogin(crate::app::MsLoginState {
        waiting,
        error: state.error.clone(),
        url,
    });
}

fn confirm(app: &mut App, ctx: &egui::Context, title: String, text: String, action: ConfirmAction) {
    let mut accept = false;
    let mut cancel = false;
    let (modal_result, _) = widgets::modal(
        ctx,
        ModalSpec {
            id: "dlg_confirm",
            title: &title,
            width: 460.0,
            max_height: 300.0,
            height: 250.0,
        },
        |ui| {
            widgets::galley(ui, &text, F_BODY, INK, false, ui.available_width());
        },
        |ui| {
            if widgets::button(ui, Btn::new("确认", BtnKind::Accent).h(40.0)) {
                accept = true;
            }
            if widgets::button(ui, Btn::new("取消", BtnKind::Secondary).h(40.0)) {
                cancel = true;
            }
        },
    );
    if cancel || matches!(modal_result, ModalResult::Closed) {
        app.confirm_action = None;
        return;
    }
    if accept {
        match action {
            ConfirmAction::DeleteAccount(uuid) => {
                app.cfg.accounts.retain(|a| a.uuid != uuid);
                app.skin_heads.remove(&uuid);
                if app.cfg.selected_account_uuid.as_deref() == Some(uuid.as_str()) {
                    app.cfg.selected_account_uuid =
                        app.cfg.accounts.first().map(|a| a.uuid.clone());
                }
                app.mark_dirty();
                app.log("账户已删除");
                app.toast("账户已删除");
            }
            ConfirmAction::DeleteInstance(name) => {
                app.delete_instance(name);
                app.confirm_action = None;
                return;
            }
            ConfirmAction::DeleteWorld(path) => {
                let dir = crate::services::worlds::WorldInfo {
                    dir: path.clone(),
                    folder: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    name: String::new(),
                    game_mode: String::new(),
                    version: String::new(),
                    last_played: None,
                    size: 0,
                    icon: None,
                    locked: false,
                };
                match crate::services::worlds::delete(&dir) {
                    Ok(()) => {
                        app.log("存档已删除");
                        app.toast("存档已删除");
                        app.load_worlds();
                    }
                    Err(e) => {
                        app.toast(format!("删除失败：{e}"));
                        app.log_error(format!("删除存档失败：{e}"));
                    }
                }
            }
            ConfirmAction::DeleteMod(path) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match mods::delete(&path) {
                    Ok(()) => {
                        app.log(format!("已删除模组 {name}"));
                        app.toast("模组已删除");
                        app.refresh_mods();
                    }
                    Err(e) => {
                        app.toast(format!("删除失败：{e}"));
                        app.log_error(format!("删除模组失败：{e}"));
                    }
                }
            }
        }
        app.confirm_action = None;
        return;
    }
    app.dialog = Dialog::Confirm {
        title,
        text,
        action,
    };
}

fn mod_detail(app: &mut App, ctx: &egui::Context) {
    let mut close = false;
    let mut install = false;
    let mut toggle_group: Option<usize> = None;
    let mut select_version: Option<usize> = None;

    let Some(detail) = &app.mod_detail else {
        return;
    };
    let title = detail.title.clone();
    let description = detail.description.clone();
    let icon_key = detail.project_id.clone();
    let groups = detail.groups.clone();
    let expanded = detail.expanded.clone();
    let selected_id = detail.selected.as_ref().map(|v| v.id.clone());
    let loading = detail.loading;
    let installing = detail.installing;
    let status = if installing && !app.docker.status.is_empty() {
        app.docker.status.clone()
    } else {
        detail.status.clone()
    };

    let (modal_result, _) = widgets::modal(
        ctx,
        ModalSpec {
            id: "dlg_mod_detail",
            title: &title,
            width: 900.0,
            max_height: 640.0,
            height: 600.0,
        },
        |ui| {
            ui.horizontal_top(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                ui.painter().rect(
                    r,
                    egui::CornerRadius::same(7),
                    Color32::from_rgb(0xe6, 0xf0, 0xf7),
                    egui::Stroke::NONE,
                    egui::StrokeKind::Inside,
                );
                if let Some(tex) = app.texture(&icon_key) {
                    ui.painter().image(
                        tex.id(),
                        r.shrink(2.0),
                        Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    widgets::galley(ui, &description, F_SMALL, MUTED, false, 720.0);
                    widgets::galley(
                        ui,
                        "依赖项（required）会自动安装；本地已有的前置会跳过。",
                        F_CAPTION,
                        MUTED_SOFT,
                        false,
                        720.0,
                    );
                });
            });
            ui.add_space(10.0);

            if installing {
                let label = if app.docker.status.is_empty() {
                    status.as_str()
                } else {
                    app.docker.status.as_str()
                };
                widgets::progress_labelled_ex(
                    ui,
                    app.docker.progress,
                    label,
                    app.docker.progress_indeterminate,
                );
                ui.add_space(8.0);
            }

            if loading {
                widgets::galley(
                    ui,
                    "正在获取版本列表...",
                    F_SMALL,
                    MUTED,
                    false,
                    ui.available_width(),
                );
                return;
            }
            if groups.is_empty() {
                widgets::note(ui, "没有可用的版本列表（可能是网络问题或项目已下架）。");
                return;
            }

            ScrollArea::vertical()
                .id_salt("mod_groups")
                .max_height(360.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (gi, group) in groups.iter().enumerate() {
                        let open = expanded.get(gi).copied().unwrap_or(false);
                        let header = format!(
                            "{} Minecraft {}（{} 个版本）",
                            if open { "▼" } else { "▶" },
                            group.game_version,
                            group.versions.len()
                        );
                        if widgets::button(
                            ui,
                            Btn::new(&header, if open { BtnKind::Primary } else { BtnKind::Secondary })
                                .h(32.0)
                                .w(ui.available_width() - 8.0),
                        ) {
                            toggle_group = Some(gi);
                        }
                        if open {
                            ui.add_space(4.0);
                            for (vi, version) in group.versions.iter().enumerate() {
                                let selected = selected_id.as_deref() == Some(version.id.as_str());
                                let label = format!(
                                    "{}  ·  {}  ·  {}",
                                    version.version_number,
                                    version.version_type,
                                    version.date_published.split('T').next().unwrap_or("")
                                );
                                let (resp, _) = widgets::list_row(ui, 38.0, selected, |ui| {
                                    widgets::galley(
                                        ui,
                                        &version.name.clone(),
                                        F_SMALL,
                                        if selected { NAVY } else { INK },
                                        selected,
                                        300.0,
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        widgets::galley(ui, &label, F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
                                    });
                                });
                                if resp.clicked() {
                                    select_version = Some(gi * 1000 + vi);
                                }
                                ui.add_space(3.0);
                            }
                        }
                        ui.add_space(4.0);
                    }
                });
            if !status.is_empty() && !installing {
                ui.add_space(6.0);
                widgets::galley(ui, &status, F_CAPTION, MUTED, false, ui.available_width());
            }
        },
        |ui| {
            let has_selection = selected_id.is_some();
            if widgets::button(
                ui,
                Btn::new(
                    if installing {
                        "安装中..."
                    } else {
                        if app.dl_tab == crate::app::DlTab::Modpack {
                            "安装整合包"
                        } else {
                            match app.browser.kind {
                                1 => "安装到资源包",
                                2 => "安装到光影",
                                _ => "安装到实例",
                            }
                        }
                    },
                    BtnKind::Accent,
                )
                .h(40.0)
                .w(150.0)
                .enabled(has_selection && !installing),
            ) {
                install = true;
            }
            if widgets::button(ui, Btn::new("关闭", BtnKind::Secondary).h(40.0)) {
                close = true;
            }
        },
    );

    if let Some(idx) = toggle_group {
        if let Some(detail) = &mut app.mod_detail {
            if let Some(v) = detail.expanded.get_mut(idx) {
                *v = !*v;
            }
        }
    }
    if let Some(code) = select_version {
        let (gi, vi) = (code / 1000, code % 1000);
        if let Some(detail) = &mut app.mod_detail {
            if let Some(group) = detail.groups.get(gi) {
                if let Some(version) = group.versions.get(vi) {
                    detail.selected = Some(version.clone());
                }
            }
        }
    }
    if install {
        download_page::install_selected_mod(app);
    }
    if (close || matches!(modal_result, ModalResult::Closed)) && !installing {
        app.mod_detail = None;
    }
}

/// 导入整合包：列出目录中的 .mrpack，也允许手动输入路径。
fn import_pack(
    app: &mut App,
    ctx: &egui::Context,
    mut dir: String,
    mut path: String,
    error: String,
    busy: bool,
) {
    let mut cancel = false;
    let mut accept = false;
    let mut navigate: Option<String> = None;
    if dir.trim().is_empty() {
        dir = crate::services::config::base_dir().display().to_string();
    }
    let current = PathBuf::from(&dir);
    let packs = crate::services::modpack::list_local_packs(&current);
    // body 与 footer 两个闭包会同时借用，用共享可变容器存放输入框草稿
    let draft = std::rc::Rc::new(std::cell::RefCell::new(path.clone()));

    let (modal_result, _) = widgets::modal(
        ctx,
        ModalSpec {
            id: "dlg_import_pack",
            title: "导入整合包",
            width: 680.0,
            max_height: 560.0,
            height: 500.0,
        },
        |ui| {
            widgets::hint_wrapped(
                ui,
                "支持 Modrinth 格式（.mrpack）：会先安装对应 Minecraft 版本与加载器，再下载清单文件并展开 overrides。",
            );
            if busy {
                ui.add_space(8.0);
                let label = if app.docker.status.is_empty() {
                    "正在导入整合包...".to_owned()
                } else {
                    app.docker.status.clone()
                };
                widgets::progress_labelled_ex(
                    ui,
                    app.docker.progress,
                    &label,
                    app.docker.progress_indeterminate,
                );
            }
            ui.add_space(8.0);
            {
                let mut guard = draft.borrow_mut();
                let resp = widgets::field(ui, "整合包路径", &mut guard, "/path/to/pack.mrpack");
                let _ = resp;
            }
            widgets::galley(
                ui,
                &format!("浏览目录：{dir}"),
                F_CAPTION,
                MUTED_SOFT,
                false,
                ui.available_width(),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, Btn::new("上级目录", BtnKind::Ghost).h(30.0).small()) {
                    if let Some(parent) = current.parent() {
                        navigate = Some(parent.display().to_string());
                    }
                }
                if widgets::button(ui, Btn::new("主目录", BtnKind::Ghost).h(30.0).small()) {
                    navigate = Some(
                        crate::services::config::base_dir().display().to_string(),
                    );
                }
                if widgets::button(ui, Btn::new("示例内置目录", BtnKind::Ghost).h(30.0).small()) {
                    navigate = Some(
                        crate::services::config::base_dir()
                            .join("modpacks")
                            .display()
                            .to_string(),
                    );
                }
            });
            ui.add_space(6.0);
            ScrollArea::vertical()
                .id_salt("import_pack_list")
                .max_height(if busy { 120.0 } else { 240.0 })
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if packs.is_empty() {
                        widgets::note(ui, "该目录没有 .mrpack 文件；可手动输入完整路径。");
                    }
                    for p in &packs {
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let meta = crate::services::modpack::describe(p).unwrap_or_default();
                        let selected = *draft.borrow() == p.display().to_string();
                        let (resp, _) = widgets::list_row(ui, 48.0, selected, |ui| {
                            ui.vertical(|ui| {
                                widgets::galley(ui, &name, F_SMALL + 0.5, NAVY, true, 420.0);
                                if !meta.is_empty() {
                                    widgets::galley(ui, &meta, F_CAPTION, MUTED_SOFT, false, 520.0);
                                }
                            });
                        });
                        if resp.clicked() {
                            *draft.borrow_mut() = p.display().to_string();
                        }
                        ui.add_space(3.0);
                    }
                });
            widgets::error_text(ui, &error);
        },
        |ui| {
            if widgets::button(
                ui,
                Btn::new("开始导入", BtnKind::Accent)
                    .h(40.0)
                    .enabled(!busy && !draft.borrow().trim().is_empty()),
            ) {
                accept = true;
            }
            if widgets::button(ui, Btn::new("取消", BtnKind::Secondary).h(40.0)) {
                cancel = true;
            }
        },
    );

    path = draft.borrow().clone();
    if matches!(modal_result, ModalResult::Closed) && !busy {
        return;
    }
    if let Some(next) = navigate {
        app.dialog = Dialog::ImportPack {
            dir: next,
            path,
            error,
            busy,
        };
        return;
    }
    if cancel && !busy {
        return;
    }
    if accept {
        let p = PathBuf::from(path.trim());
        match crate::services::modpack::describe(&p) {
            Ok(_) => {
                app.import_modpack(p);
                app.dialog = Dialog::ImportPack {
                    dir,
                    path,
                    error: String::new(),
                    busy: true,
                };
                return;
            }
            Err(e) => {
                app.dialog = Dialog::ImportPack {
                    dir,
                    path,
                    error: e,
                    busy: false,
                };
                return;
            }
        }
    }
    app.dialog = Dialog::ImportPack {
        dir,
        path,
        error,
        busy,
    };
}

/// 启动命令预览：只读等宽文本 + 复制。
fn launch_preview(app: &mut App, ctx: &egui::Context, command: String) {
    let mut close = false;
    let mut copy = false;
    let (modal_result, _) = widgets::modal(
        ctx,
        ModalSpec {
            id: "dlg_launch_preview",
            title: "启动命令预览",
            width: 860.0,
            max_height: 560.0,
            height: 480.0,
        },
        |ui| {
            widgets::hint_wrapped(
                ui,
                "这是本次启动将执行的完整命令（含 JVM 参数、classpath 与游戏参数），可用于排查或写进脚本。",
            );
            ui.add_space(8.0);
            let frame = egui::Frame::new()
                .fill(Color32::from_rgb(0xf3, 0xf8, 0xfc))
                .stroke(egui::Stroke::new(1.0, LINE_SOFT))
                .corner_radius(egui::CornerRadius::same(R_SM))
                .inner_margin(Vec2::new(10.0, 8.0));
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::vertical()
                    .id_salt("preview_scroll")
                    .max_height(330.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        widgets::galley(
                            ui,
                            &command,
                            F_MONO,
                            Color32::from_rgb(0x45, 0x53, 0x62),
                            false,
                            ui.available_width(),
                        );
                    });
            });
        },
        |ui| {
            if widgets::button(
                ui,
                Btn::new("复制命令", BtnKind::Accent).h(40.0).icon(Icon::Copy),
            ) {
                copy = true;
            }
            if widgets::button(ui, Btn::new("关闭", BtnKind::Secondary).h(40.0)) {
                close = true;
            }
        },
    );
    if copy {
        ctx.copy_text(command.clone());
        app.toast("命令已复制到剪贴板");
    }
    if close || matches!(modal_result, ModalResult::Closed) {
        return;
    }
    app.dialog = Dialog::LaunchPreview(command);
}
