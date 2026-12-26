//! 账户页：离线账户、LittleSkin 外置登录与正版（Microsoft）登录。

use eframe::egui::{self, Align, Color32, Layout, ScrollArea, Sense, Ui, Vec2};

use crate::app::{App, ConfirmAction, Dialog, Event, LoginForm};
use crate::services::config::{self, AccountModel};
use crate::theme::*;
use crate::widgets::{self, Btn, BtnKind};

pub fn ui(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            widgets::galley(ui, "账户管理", 24.0, NAVY, true, 400.0);
            widgets::galley(
                ui,
                "离线账户可直接启动游戏并可换本地皮肤；LittleSkin 提供外置皮肤与皮肤站认证；正版账户走 Microsoft OAuth 登录（浏览器授权，令牌只存本机）。头像一律取皮肤头部。",
                F_CAPTION,
                MUTED_SOFT,
                false,
                620.0,
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::button(ui, Btn::new("返回主页", BtnKind::Secondary).h(38.0)) {
                app.page = crate::app::Page::Home;
            }
        });
    });
    ui.add_space(12.0);

    let panel_h = ui.available_height().max(300.0);
    widgets::panel_fill(ui, panel_h, |ui| {
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("+ 离线账户", BtnKind::Primary).h(40.0).w(132.0)) {
                let mut index = 1;
                let name = loop {
                    let candidate = format!("Steve_{}", 100 + index);
                    if !app.cfg.accounts.iter().any(|a| a.username == candidate) {
                        break candidate;
                    }
                    index += 1;
                };
                let account = AccountModel::offline(&name);
                app.log(format!("创建离线账户：{name}"));
                app.cfg.selected_account_uuid = Some(account.uuid.clone());
                app.cfg.accounts.push(account);
                app.mark_dirty();
            }
            if widgets::button(ui, Btn::new("+ LittleSkin", BtnKind::Secondary).h(40.0).w(140.0)) {
                app.dialog = Dialog::Login(LoginForm {
                    username: String::new(),
                    password: String::new(),
                    error: String::new(),
                    busy: false,
                });
            }
            if widgets::button(
                ui,
                Btn::new("+ 正版账户（Microsoft）", BtnKind::Secondary).h(40.0).w(196.0),
            ) {
                app.start_msa_login();
            }
        });
        ui.add_space(8.0);
        widgets::note(
            ui,
            "离线皮肤选 64×64 / 64×32 的 PNG，头像立即变皮肤头部；进游戏靠 CustomSkinLoader 本地皮肤，\
             需要 Fabric / Quilt / Forge / NeoForge 实例（启动时缺失会自动装）。",
        );
        ui.add_space(8.0);

        let accounts = app.cfg.accounts.clone();
        if accounts.is_empty() {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                ui.painter().rect(
                    tile,
                    egui::CornerRadius::same(14),
                    Color32::from_rgb(0xea, 0xf4, 0xff),
                    egui::Stroke::new(1.0, LINE),
                    egui::StrokeKind::Inside,
                );
                widgets::glyph(
                    ui.painter(),
                    tile.shrink(15.0),
                    widgets::Icon::Plus,
                    crate::theme::ICON_BLUE,
                );
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    widgets::galley(ui, "还没有账户", F_HEAD, NAVY, true, 300.0);
                    widgets::galley(
                        ui,
                        "离线账户用任意名称即可启动；LittleSkin 可提供外置皮肤与 Yggdrasil 认证。",
                        F_SMALL,
                        MUTED,
                        false,
                        520.0,
                    );
                });
            });
            ui.add_space(14.0);
            widgets::note(
                ui,
                "离线 UUID 按 MD5(\"OfflinePlayer:\"+名称) 生成并强制 v3 位，与主流服务端离线验证一致。",
            );
            return;
        }

        let list_h = ui.available_height().max(180.0);
        ScrollArea::vertical()
            .id_salt("accounts")
            .max_height(list_h)
            .min_scrolled_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for account in accounts {
                    let selected = app.cfg.selected_account_uuid.as_deref() == Some(account.uuid.as_str());
                    let editing = app
                        .acct
                        .editing
                        .as_ref()
                        .map(|(uuid, _)| uuid == &account.uuid)
                        .unwrap_or(false);

                    let (resp, _) = widgets::list_row(ui, 68.0, selected, |ui| {
                        // 选中圆环
                        if widgets::radio(ui, selected, "", 34.0) && !selected {
                            app.cfg.selected_account_uuid = Some(account.uuid.clone());
                            app.mark_dirty();
                        }
                        ui.add_space(2.0);
                        // 名字 / 编辑
                        if editing {
                            let mut name = app
                                .acct
                                .editing
                                .as_ref()
                                .map(|(_, n)| n.clone())
                                .unwrap_or_default();
                            let resp = widgets::field(ui, "", &mut name, "账户名称");
                            if let Some((_, n)) = app.acct.editing.as_mut() {
                                *n = name;
                            }
                            if widgets::button(ui, Btn::new("保存", BtnKind::Primary).h(32.0).small()) {
                                commit_edit(app, &account.uuid);
                            }
                            if widgets::button(ui, Btn::new("取消", BtnKind::Ghost).h(32.0).small()) {
                                app.acct.editing = None;
                            }
                            let _ = resp;
                            return;
                        }

                        let face = app.skin_heads.get(&account.uuid).cloned();
                        widgets::avatar_with(ui, &account.username, 38.0, face.as_ref());
                        ui.add_space(10.0);
                        let offline = account.is_offline();
                        let badge_fill = if offline {
                            Color32::from_rgb(0xea, 0xf4, 0xff)
                        } else {
                            Color32::from_rgb(0xd6, 0xef, 0xfc)
                        };
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                widgets::galley(ui, &account.username, F_BODY, NAVY, true, 240.0);
                                widgets::badge(ui, account.kind_label(), badge_fill, INK);
                                if selected {
                                    widgets::badge(ui, "当前", CYAN, NAVY);
                                }
                            });
                            let skin_note = match &account.skin_path {
                                Some(p) if offline => format!(
                                    "　·　皮肤 {}",
                                    std::path::Path::new(p)
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| p.clone())
                                ),
                                _ => String::new(),
                            };
                            let skin_tag = if !app.skin_heads.contains_key(&account.uuid) {
                                ""
                            } else if account.is_msa() {
                                "　·　正版皮肤"
                            } else {
                                "　·　皮肤站皮肤"
                            };
                            widgets::galley(
                                ui,
                                &if offline {
                                    format!("UUID {}{}", short_uuid(&account.uuid), skin_note)
                                } else if account.is_msa() {
                                    format!("UUID {}{}", short_uuid(&account.uuid), skin_tag)
                                } else {
                                    format!(
                                        "{}　·　UUID {}{}",
                                        account
                                            .yggdrasil_server_url
                                            .clone()
                                            .unwrap_or_else(|| "外置登录".to_owned()),
                                        short_uuid(&account.uuid),
                                        skin_tag
                                    )
                                },
                                F_CAPTION,
                                MUTED_SOFT,
                                false,
                                380.0,
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(
                                ui,
                                Btn::new("删除", BtnKind::White).h(30.0).small(),
                            ) {
                                app.confirm_action = Some(ConfirmAction::DeleteAccount(
                                    account.uuid.clone(),
                                ));
                                app.dialog = Dialog::Confirm {
                                    title: "删除账户".to_owned(),
                                    text: format!("确定删除账户「{}」吗？", account.username),
                                    action: ConfirmAction::DeleteAccount(account.uuid.clone()),
                                };
                            }
                            if widgets::button(
                                ui,
                                Btn::new("重命名", BtnKind::Secondary).h(30.0).small(),
                            ) {
                                app.acct.editing =
                                    Some((account.uuid.clone(), account.username.clone()));
                            }
                            if offline {
                                if widgets::button(
                                    ui,
                                    Btn::new("皮肤", BtnKind::Secondary).h(30.0).small(),
                                ) {
                                    let dir = account
                                        .skin_path
                                        .as_ref()
                                        .and_then(|p| {
                                            std::path::Path::new(p)
                                                .parent()
                                                .map(|d| d.display().to_string())
                                        })
                                        .unwrap_or_default();
                                    app.dialog = Dialog::SkinFile {
                                        uuid: account.uuid.clone(),
                                        dir,
                                        selected: account.skin_path.clone().unwrap_or_default(),
                                    };
                                }
                            } else if widgets::button(
                                ui,
                                Btn::new("刷新皮肤", BtnKind::Secondary).h(30.0).small(),
                            ) {
                                if account.is_msa() {
                                    app.spawn_msa_skin_fetch(&account.uuid);
                                    app.toast("正在从 Mojang 刷新正版皮肤...");
                                } else if let Some(server) = account.yggdrasil_server_url.clone() {
                                    app.spawn_skin_fetch(account.uuid.clone(), server);
                                    app.toast("正在从皮肤站刷新皮肤...");
                                }
                            }
                        });
                    });
                    if resp.clicked() {
                        app.cfg.selected_account_uuid = Some(account.uuid.clone());
                        app.mark_dirty();
                    }
                    ui.add_space(4.0);
                }
            });
    });
}

/// 为离线账户设置皮肤：校验 → 记入 SkinPath → 更新头像 → 写入当前实例。
pub fn set_offline_skin(app: &mut App, ctx: &egui::Context, uuid: &str, path: &std::path::Path) {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            app.toast(format!("读取皮肤失败：{e}"));
            return;
        }
    };
    if bytes.len() > 4 * 1024 * 1024 {
        app.toast("皮肤文件过大（> 4 MB）");
        return;
    }
    match crate::services::skin::validate(&bytes) {
        Ok((w, h)) => {
            app.log(format!("离线皮肤：{}（{w}×{h}）", path.display()));
        }
        Err(e) => {
            app.toast(format!("皮肤无效：{e}"));
            return;
        }
    }
    let mut username = String::new();
    if let Some(acc) = app.cfg.accounts.iter_mut().find(|a| a.uuid == uuid) {
        acc.skin_path = Some(path.display().to_string());
        username = acc.username.clone();
    }
    app.mark_dirty();
    app.set_skin_head(ctx, uuid, &bytes);
    app.toast("皮肤已更新");
    if let Some(instance) = app.selected_version.clone() {
        app.spawn_offline_skin_apply(username, instance, bytes);
    }
}

fn short_uuid(uuid: &str) -> String {
    if uuid.len() > 12 {
        format!("{}…", &uuid[..12])
    } else {
        uuid.to_owned()
    }
}

pub fn commit_edit(app: &mut App, uuid: &str) {
    let Some((_, name)) = app.acct.editing.clone() else {
        return;
    };
    let name = name.trim().to_owned();
    if name.is_empty() {
        app.toast("账户名称不能为空");
        return;
    }
    let mut moved_head: Option<(String, egui::TextureHandle)> = None;
    if let Some(account) = app.cfg.accounts.iter_mut().find(|a| a.uuid == uuid) {
        account.username = name.clone();
        if account.is_offline() {
            let new_uuid = config::generate_offline_uuid(&name);
            if app.cfg.selected_account_uuid.as_deref() == Some(account.uuid.as_str()) {
                app.cfg.selected_account_uuid = Some(new_uuid.clone());
            }
            account.uuid = new_uuid.clone();
            // 头像贴图按 UUID 索引，改名后 UUID 变了要一起搬
            if let Some(tex) = app.skin_heads.remove(uuid) {
                moved_head = Some((new_uuid, tex));
            }
        }
        app.log(format!("账户已重命名为 {name}"));
    }
    if let Some((new_uuid, tex)) = moved_head {
        app.skin_heads.insert(new_uuid, tex);
    }
    app.acct.editing = None;
    app.mark_dirty();
}

/// 外置登录（LittleSkin）
pub fn login(app: &mut App, username: String, password: String) {
    if username.trim().is_empty() || password.is_empty() {
        if let Dialog::Login(form) = &mut app.dialog {
            form.error = "请输入邮箱与密码".to_owned();
        }
        return;
    }
    if let Dialog::Login(form) = &mut app.dialog {
        form.busy = true;
        form.error.clear();
    }
    let tx = app.tx.clone();
    let mut app_busy = ();
    let _ = &mut app_busy;
    app.account_busy = true;
    std::thread::spawn(move || {
        let result = crate::services::auth::authenticate(
            crate::services::auth::LITTLESKIN_API,
            username.trim(),
            &password,
        );
        match result {
            Ok(auth) => {
                crate::app::emit(&tx, Event::Toast(format!("LittleSkin 登录成功：{}", auth.username)));
                crate::app::emit(&tx, Event::Log(crate::services::log::LogLine::new(
                    format!("LittleSkin 登录成功：{} ({})", auth.username, auth.uuid),
                    "Launcher.Account",
                    crate::services::log::LogLevel::Info,
                    false,
                )));
                crate::app::emit(&tx, Event::LoginOk(
                    auth.username,
                    auth.uuid,
                    auth.access_token,
                    crate::services::auth::LITTLESKIN_API.to_owned(),
                ));
            }
            Err(e) => {
                crate::app::emit(&tx, Event::LoginFailed(e));
            }
        }
    });
}
