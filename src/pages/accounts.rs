//! 账户页：离线账户管理 + 外置（LittleSkin）登录入口。正版 Microsoft 登录暂未接入。

use eframe::egui::{Align, Color32, Layout, ScrollArea, Ui};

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
                "离线账户可直接启动游戏；LittleSkin 提供外置皮肤与皮肤站认证。正版（Microsoft）登录暂未接入。",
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

    widgets::panel(ui, |ui| {
        ui.set_min_height(240.0);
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
            widgets::button(
                ui,
                Btn::new("+ 正版账户（暂未支持）", BtnKind::White)
                    .h(40.0)
                    .w(186.0)
                    .enabled(false),
            );
        });
        ui.add_space(10.0);

        let accounts = app.cfg.accounts.clone();
        if accounts.is_empty() {
            widgets::note(ui, "还没有账户。点击「+ 离线账户」即可用任意名称启动游戏。");
            return;
        }

        ScrollArea::vertical()
            .id_salt("accounts")
            .max_height(430.0)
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

                    let (resp, _) = widgets::list_row(ui, 64.0, selected, |ui| {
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

                        let offline = account.is_offline();
                        let badge_fill = if offline {
                            Color32::from_rgb(0xea, 0xf4, 0xff)
                        } else {
                            Color32::from_rgb(0xd6, 0xef, 0xfc)
                        };
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                widgets::galley(ui, &account.username, F_BODY, NAVY, true, 260.0);
                                widgets::badge(ui, &account.account_type, badge_fill, INK);
                            });
                            widgets::galley(
                                ui,
                                &if offline {
                                    format!("UUID {}", short_uuid(&account.uuid))
                                } else {
                                    format!(
                                        "{}　·　UUID {}",
                                        account
                                            .yggdrasil_server_url
                                            .clone()
                                            .unwrap_or_else(|| "外置登录".to_owned()),
                                        short_uuid(&account.uuid)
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
    if let Some(account) = app.cfg.accounts.iter_mut().find(|a| a.uuid == uuid) {
        account.username = name.clone();
        if account.is_offline() {
            let new_uuid = config::generate_offline_uuid(&name);
            if app.cfg.selected_account_uuid.as_deref() == Some(account.uuid.as_str()) {
                app.cfg.selected_account_uuid = Some(new_uuid.clone());
            }
            account.uuid = new_uuid;
        }
        app.log(format!("账户已重命名为 {name}"));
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
