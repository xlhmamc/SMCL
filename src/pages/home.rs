//! 主页：入口卡（启动）、启动项配置、控制台日志。

use eframe::egui::{
    self, Align, Color32, FontId, Layout, Pos2, Rect, ScrollArea, Sense, Stroke, TextFormat, Ui,
    UiBuilder, Vec2, text::LayoutJob,
};

use crate::app::{App, Page};
use crate::services::{java, launch, system};
use crate::theme::*;
use crate::widgets::{self, Btn, BtnKind};

pub fn ui(app: &mut App, ui: &mut Ui) {
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("home_scroll")
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let cols = widgets::columns_rects(ui, 336.0, 18.0);
            if cols.stacked {
                widgets::column(ui, cols.full, |ui| {
                    hero(app, ui);
                    ui.add_space(12.0);
                    log_panel(app, ui);
                    ui.add_space(12.0);
                    launcher_config(app, ui);
                });
            } else {
                widgets::column(ui, cols.left, |ui| {
                    hero(app, ui);
                    ui.add_space(12.0);
                    log_panel(app, ui);
                });
                widgets::column(ui, cols.right, |ui| {
                    launcher_config(app, ui);
                });
                ui.allocate_rect(cols.full, Sense::hover());
            }
            ui.add_space(10.0);
        });
}

fn hero(app: &mut App, ui: &mut Ui) {
    let instance = app
        .selected_version
        .clone()
        .unwrap_or_else(|| "尚未选择版本".to_owned());
    let account = app.selected_account_name();
    let java_path = app.cfg.selected_java_path.clone().unwrap_or_default();
    let java_ver = app
        .java_list
        .iter()
        .find(|j| j.path == java_path)
        .map(|j| j.version.clone())
        .unwrap_or_else(|| {
            if java_path.is_empty() {
                "未选择".to_owned()
            } else {
                java::query_version(&java_path)
            }
        });
    let memory = if app.inst.cfg.use_custom_settings {
        app.inst.cfg.custom_memory
    } else {
        app.cfg.memory_mb() as i32
    };

    let card_w = ui.available_width();
    // 窄窗口下把「启动」按钮放到文字块下方，避免压住实例名与摘要
    let narrow = card_w < 660.0;
    let hero_h = if narrow { 212.0 } else { 186.0 };
    let card = widgets::slanted_card(ui, hero_h, 30.0, |ui| {
        ui.horizontal(|ui| {
            widgets::badge(ui, "当前实例", NAVY, Color32::WHITE);
            ui.add_space(6.0);
            let isolated = if app.cfg.isolated() {
                "版本隔离"
            } else {
                "共享目录"
            };
            widgets::badge(
                ui,
                isolated,
                Color32::from_rgb(0xd6, 0xef, 0xfc),
                INK,
            );
        });
        ui.add_space(8.0);
        let text_w = if narrow {
            (card_w - 70.0).max(180.0)
        } else {
            (card_w - 250.0).max(200.0)
        };
        widgets::galley(ui, &instance, 28.0, NAVY, true, text_w);
        ui.add_space(6.0);
        widgets::galley(
            ui,
            &format!("账户 {account}　·　Java {java_ver}　·　-Xmx{memory}m"),
            12.5,
            MUTED,
            false,
            text_w,
        );
    });
    let card_rect = card.rect;

    // 启动按钮：卡片右下角，30° 黄色确认
    let (btn_w, btn_h, btn_dy) = if narrow {
        (190.0, 50.0, 146.0)
    } else {
        (206.0, 54.0, 118.0)
    };
    let btn_rect = Rect::from_min_size(
        Pos2::new(card_rect.right() - btn_w - 44.0, card_rect.top() + btn_dy),
        Vec2::new(btn_w, btn_h),
    );
    ui.scope_builder(
        UiBuilder::new().max_rect(btn_rect).layout(Layout::left_to_right(Align::Center)),
        |ui| {
            let label = if app.launching { "运行中..." } else { "启 动" };
            if widgets::button(
                ui,
                Btn::new(label, BtnKind::Accent)
                    .h(btn_h)
                    .w(btn_w)
                    .angle(30.0)
                    .font_size(if narrow { 18.0 } else { 20.0 }),
            ) {
                app.start_launch(ui.ctx());
            }
        },
    );
}

fn launcher_config(app: &mut App, ui: &mut Ui) {
    widgets::panel(ui, |ui| {
        widgets::section_title(ui, "启动项配置");
        ui.add_space(10.0);

        // 游戏版本
        widgets::galley(ui, "游戏版本", F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
        ui.horizontal(|ui| {
            let versions = app.versions.clone();
            let mut current = app
                .selected_version
                .clone()
                .unwrap_or_default();
            let width = ui.available_width() - 68.0;
            let changed = widgets::combo(
                ui,
                "home_version",
                &mut current,
                &versions,
                |v| v.clone(),
                width,
            );
            if changed && !current.is_empty() && Some(&current) != app.selected_version.as_ref() {
                app.select_version(Some(current.clone()));
            }
            if widgets::button(ui, Btn::new("刷新", BtnKind::Secondary).h(32.0).w(56.0).small()) {
                app.log("正在刷新版本列表...");
                app.refresh_versions();
            }
        });
        ui.add_space(10.0);

        // Java
        widgets::galley(ui, "Java 运行时", F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
        ui.horizontal(|ui| {
            let javas = app.java_list.clone();
            let labels: Vec<String> = javas
                .iter()
                .map(|j| format!("Java {}", j.version))
                .collect();
            let current = labels
                .iter()
                .position(|l| {
                    app.cfg
                        .selected_java_path
                        .as_ref()
                        .map(|p| {
                            javas
                                .iter()
                                .find(|j| &j.path == p)
                                .map(|j| l == &format!("Java {}", j.version))
                                .unwrap_or(false)
                        })
                        .unwrap_or(false)
                })
                .unwrap_or(usize::MAX);
            let width = ui.available_width() - 68.0;
            if !labels.is_empty() {
                let indices: Vec<usize> = (0..labels.len()).collect();
                let mut idx = if current == usize::MAX { 0 } else { current };
                if widgets::combo(ui, "home_java", &mut idx, &indices, |i| {
                    labels.get(*i).cloned().unwrap_or_default()
                }, width)
                {
                    if let Some(j) = javas.get(idx) {
                        app.cfg.selected_java_path = Some(j.path.clone());
                        app.java_input = j.path.clone();
                        app.mark_dirty();
                    }
                }
            } else {
                widgets::galley(ui, "未检测到 Java", F_SMALL, DANGER_TEXT, true, width);
            }
            if widgets::button(ui, Btn::new("刷新", BtnKind::Secondary).h(32.0).w(56.0).small()) {
                app.log("正在重新扫描 Java 运行时...");
                app.refresh_java();
            }
        });
        ui.add_space(6.0);
        let mut input = app
            .cfg
            .selected_java_path
            .clone()
            .unwrap_or_default();
        let resp = widgets::field(ui, "手动指定路径", &mut input, "/usr/lib/jvm/.../bin/java");        if resp.changed() {
            app.cfg.selected_java_path = if input.trim().is_empty() {
                None
            } else {
                Some(input.trim().to_owned())
            };
            app.mark_dirty();
        }

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("当前游戏设置", BtnKind::Primary).h(40.0).w(150.0)) {
                app.page = Page::Instance;
                app.ensure_instance_loaded();
            }
            if widgets::button(ui, Btn::new("账户管理", BtnKind::Secondary).h(40.0).w(110.0)) {
                app.page = Page::Accounts;
            }
        });

        ui.add_space(10.0);
        let root = app.cfg.minecraft_root.clone();
        if widgets::clickable_text(ui, &format!("游戏目录：{root}"), MUTED) {
            system::open_path(std::path::Path::new(&root));
        }
    });
}

fn log_panel(app: &mut App, ui: &mut Ui) {
    widgets::panel(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::galley(ui, "控制台", F_HEAD, NAVY, true, f32::INFINITY);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, Btn::new("清空", BtnKind::Ghost).h(30.0).small()) {
                    app.logs.clear();
                }
                if widgets::button(ui, Btn::new("日志目录", BtnKind::Ghost).h(30.0).small()) {
                    system::open_path(&crate::services::config::log_dir());
                }
                let mut simple = app.simple_log;
                if widgets::checkbox(ui, &mut simple, "仅游戏日志") {
                    app.simple_log = simple;
                    app.cfg.is_simplified_log_enabled = simple;
                    app.mark_dirty();
                }
            });
        });
        ui.add_space(8.0);

        let console = egui::Frame::new()
            .fill(Color32::from_rgb(0xf3, 0xf8, 0xfc))
            .stroke(Stroke::new(1.0, LINE_SOFT))
            .corner_radius(egui::CornerRadius::same(R_SM))
            .inner_margin(Vec2::new(10.0, 8.0));
        console.show(ui, |ui| {
            ui.set_min_height(268.0);
            ui.set_max_height(268.0);
            let mut job = LayoutJob::default();
            let lines = app
                .logs
                .iter()
                .rev()
                .take(400)
                .rev()
                .filter(|l| !app.simple_log || l.is_mc)
                .cloned()
                .collect::<Vec<_>>();
            let font_id = FontId::new(F_MONO, egui::FontFamily::Monospace);
            for line in &lines {
                job.append(
                    &line.formatted(),
                    0.0,
                    TextFormat {
                        font_id: font_id.clone(),
                        color: line.level.color(line.is_mc),
                        ..Default::default()
                    },
                );
                job.append(
                    "\n",
                    0.0,
                    TextFormat {
                        font_id: font_id.clone(),
                        color: Color32::TRANSPARENT,
                        ..Default::default()
                    },
                );
            }
            if lines.is_empty() {
                job.append(
                    "尚无日志。",
                    0.0,
                    TextFormat {
                        font_id: font_id.clone(),
                        color: MUTED_SOFT,
                        ..Default::default()
                    },
                );
            }
            job.wrap.max_width = (ui.available_width() - 6.0).max(120.0);
            job.wrap.break_anywhere = true;
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .id_salt("console_scroll")
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let (rect, _) =
                        ui.allocate_exact_size(galley.size(), Sense::hover());
                    ui.painter().galley(rect.left_top(), galley, INK);
                });
        });
    });
}

/// 启动：构建参数 → 启动进程 → 等待退出（全部在后台线程）。
impl App {
    pub fn start_launch(&mut self, ctx: &egui::Context) {
        if self.launching {
            self.toast("游戏已在运行");
            return;
        }
        let Some(instance) = self.selected_version.clone() else {
            self.log_error("未选择游戏版本，启动取消");
            return;
        };
        let Some(account) = self.cfg.selected_account().cloned() else {
            self.log_error("未选择游戏账号，请先在【账户】页添加离线账户");
            self.toast("请先选择游戏账号");
            return;
        };
        let Some(java_path) = self.cfg.selected_java_path.clone() else {
            self.log_error("未选择 Java 运行时，请前往设置或主页选择");
            return;
        };
        if !std::path::Path::new(&java_path).is_file() {
            self.log_error(format!("Java 路径无效：{java_path}"));
            return;
        }

        // Fabric 兼容性预检查（不阻塞启动，仅提示）
        let report = self.inst.compat.clone();
        if report.is_fabric && !report.compatible() {
            for issue in &report.issues {
                let loader = report.loader_version.clone().unwrap_or_default();
                self.log_error(format!(
                    "模组 '{}' ({}) 需要 Fabric Loader {}，当前实例为 {loader}",
                    issue.mod_name, issue.container_mod_id, issue.constraint
                ));
            }
            self.log_error("已阻止启动：请重新安装该 Fabric 实例或升级 Fabric Loader");
            self.toast("Fabric 模组与 Loader 不兼容");
            return;
        }

        if self.cfg.auto_open_console {
            self.page = Page::Home;
        }

        let req = launch::LaunchRequest {
            cfg: self.cfg.clone(),
            instance_cfg: self.inst.cfg.clone(),
            account,
            instance,
            java: java_path,
        };
        let tx = self.tx.clone();
        let behavior = self.cfg.game_launch_behavior_index;
        self.log("===== 开始构建启动参数 =====");

        std::thread::spawn(move || {
            let mut lines = Vec::new();
            match launch::build(req, &mut lines) {
                Ok(plan) => {
                    for l in lines {
                        crate::app::emit(&tx, crate::app::Event::Log(l));
                    }
                    let sink = {
                        let tx = tx.clone();
                        std::sync::Arc::new(move |line: crate::services::log::LogLine| {
                            crate::app::emit(&tx, crate::app::Event::Log(line));
                        })
                            as std::sync::Arc<
                                dyn Fn(crate::services::log::LogLine) + Send + Sync,
                            >
                    };
                    match launch::spawn(plan, sink) {
                        Ok(running) => {
                            crate::app::emit(&tx, crate::app::Event::Launched(running.pid));
                            loop {
                                let mut child = match running.child.lock() {
                                    Ok(c) => c,
                                    Err(_) => break,
                                };
                                match child.try_wait() {
                                    Ok(Some(status)) => {
                                        crate::app::emit(&tx, crate::app::Event::GameExit(
                                            status.code().unwrap_or(-1),
                                        ));
                                        break;
                                    }
                                    Ok(None) => {
                                        drop(child);
                                        std::thread::sleep(std::time::Duration::from_millis(220));
                                    }
                                    Err(_) => break,
                                }
                            }
                        }
                        Err(e) => {
                            crate::app::emit(&tx, crate::app::Event::Log(
                                crate::services::log::LogLine::error(e),
                            ));
                            crate::app::emit(&tx, crate::app::Event::GameExit(-1));
                        }
                    }
                }
                Err(e) => {
                    for l in lines {
                        crate::app::emit(&tx, crate::app::Event::Log(l));
                    }
                    crate::app::emit(&tx, crate::app::Event::Log(
                        crate::services::log::LogLine::error(format!("启动失败：{e}")),
                    ));
                    crate::app::emit(&tx, crate::app::Event::GameExit(-1));
                }
            }
        });

        if behavior == 1 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        } else if behavior == 2 {
            std::thread::sleep(std::time::Duration::from_millis(600));
            std::process::exit(0);
        }
    }
}
