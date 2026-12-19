//! 主页：入口卡（启动/运行计时）、启动项配置、启动检查、控制台日志。

use eframe::egui::{
    self, Align, Color32, FontId, Layout, Pos2, Rect, ScrollArea, Sense, Stroke, TextFormat, Ui,
    UiBuilder, Vec2, text::LayoutJob,
};

use crate::app::{App, Page};
use crate::services::{java, launch, system};
use crate::theme::*;
use crate::widgets::{self, Btn, BtnKind, Icon};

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
                    launcher_config(app, ui);
                    ui.add_space(12.0);
                    checklist(app, ui);
                    ui.add_space(12.0);
                    log_panel(app, ui);
                });
            } else {
                widgets::column(ui, cols.left, |ui| {
                    hero(app, ui);
                    ui.add_space(12.0);
                    log_panel(app, ui);
                });
                widgets::column(ui, cols.right, |ui| {
                    launcher_config(app, ui);
                    ui.add_space(12.0);
                    checklist(app, ui);
                });
                ui.allocate_rect(cols.full, Sense::hover());
            }
            ui.add_space(10.0);
        });
}

fn java_label(app: &App) -> String {
    let Some(path) = &app.cfg.selected_java_path else {
        return "未选择".to_owned();
    };
    // 只使用已缓存的扫描结果，避免在 UI 线程里同步执行 java -version
    match app.java_list.iter().find(|j| &j.path == path) {
        Some(j) => format!("Java {}", j.version),
        None => "未知版本".to_owned(),
    }
}

fn hero(app: &mut App, ui: &mut Ui) {
    let instance = app
        .selected_version
        .clone()
        .unwrap_or_else(|| "尚未选择版本".to_owned());
    let account_model = app.cfg.selected_account().cloned();
    let account = account_model
        .clone()
        .map(|a| (a.username, a.account_type))
        .unwrap_or_else(|| ("未登录账号".to_owned(), "离线/外置登录".to_owned()));
    let account_face = account_model
        .as_ref()
        .and_then(|a| app.skin_heads.get(&a.uuid))
        .cloned();
    let java = java_label(app);
    let memory = if app.inst.cfg.use_custom_settings {
        app.inst.cfg.custom_memory
    } else {
        app.cfg.memory_mb() as i32
    };
    let instances = app.versions.len();
    let mods_count = app.inst.mods.len();

    let card_w = ui.available_width();
    let narrow = card_w < 660.0;
    let hero_h = if narrow { 236.0 } else { 206.0 };

    let card = widgets::slanted_card(ui, hero_h, 30.0, |ui| {
        // 账户行：头像 + 名称 + 类型
        ui.horizontal(|ui| {
            widgets::avatar_with(ui, &account.0, 40.0, account_face.as_ref());
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                widgets::galley(ui, &account.0, F_BODY, NAVY, true, 190.0);
                widgets::galley(ui, &account.1, F_CAPTION, MUTED_SOFT, false, 190.0);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let isolated = if app.cfg.isolated() {
                    "版本隔离"
                } else {
                    "共享目录"
                };
                widgets::badge(ui, isolated, Color32::from_rgb(0xd6, 0xef, 0xfc), INK);
            });
        });
        ui.add_space(10.0);
        let text_w = if narrow {
            (card_w - 70.0).max(180.0)
        } else {
            (card_w - 250.0).max(200.0)
        };
        widgets::galley(ui, &instance, 27.0, NAVY, true, text_w);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            widgets::stat(ui, "运行时", &java);
            ui.add_space(16.0);
            widgets::stat(ui, "最大内存", &format!("-Xmx{memory}m"));
            if !narrow {
                ui.add_space(16.0);
                widgets::stat(ui, "实例 / 模组", &format!("{instances} / {mods_count}"));
            }
        });
    });
    let card_rect = card.rect;

    // 运行态：计时 + 结束进程
    if app.launching {
        let elapsed = app
            .run_started
            .map(|t| (ui.input(|i| i.time) - t).max(0.0))
            .unwrap_or(0.0);
        let text = format!("{:02}:{:02}", (elapsed as i64) / 60, (elapsed as i64) % 60);
        let badge_rect = Rect::from_min_size(
            Pos2::new(card_rect.left() + 34.0, card_rect.bottom() - 46.0),
            Vec2::new(132.0, 30.0),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(badge_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                widgets::pulse_dot(ui, Color32::from_rgb(0x2f, 0x7d, 0x32));
                widgets::galley(ui, "运行中", F_CAPTION, OK_TEXT, true, 60.0);
                widgets::galley(ui, &text, F_BODY, NAVY, true, 60.0);
            },
        );
        let stop_rect = Rect::from_min_size(
            Pos2::new(card_rect.right() - 34.0 - 150.0, card_rect.bottom() - 58.0),
            Vec2::new(150.0, 44.0),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(stop_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                if widgets::button(
                    ui,
                    Btn::new("结束进程", BtnKind::White)
                        .h(44.0)
                        .w(150.0)
                        .icon(Icon::Stop),
                ) {
                    app.stop_game(ui.ctx());
                }
            },
        );
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        return;
    }

    // 启动按钮：卡片右下角，30° 黄色确认
    let (btn_w, btn_h, btn_dy) = if narrow {
        (190.0, 50.0, 168.0)
    } else {
        (206.0, 54.0, 132.0)
    };
    let btn_rect = Rect::from_min_size(
        Pos2::new(card_rect.right() - btn_w - 44.0, card_rect.top() + btn_dy),
        Vec2::new(btn_w, btn_h),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(btn_rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            if widgets::button(
                ui,
                Btn::new("启 动", BtnKind::Accent)
                    .h(btn_h)
                    .w(btn_w)
                    .angle(30.0)
                    .icon(Icon::Play)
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

        widgets::galley(ui, "游戏版本", F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
        ui.horizontal(|ui| {
            let versions = app.versions.clone();
            let mut current = app.selected_version.clone().unwrap_or_default();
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
            if widgets::icon_button(ui, Icon::Refresh, BtnKind::Secondary, 34.0) {
                app.log("正在刷新版本列表...");
                app.refresh_versions();
            }
        });
        ui.add_space(10.0);

        widgets::galley(ui, "Java 运行时", F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
        ui.horizontal(|ui| {
            let javas = app.java_list.clone();
            let labels: Vec<String> = javas.iter().map(|j| format!("Java {}", j.version)).collect();
            let current = app
                .cfg
                .selected_java_path
                .as_ref()
                .and_then(|p| javas.iter().position(|j| &j.path == p))
                .unwrap_or(usize::MAX);
            let width = ui.available_width() - 68.0;
            if !labels.is_empty() {
                let indices: Vec<usize> = (0..labels.len()).collect();
                let mut idx = if current == usize::MAX { 0 } else { current };
                if widgets::combo(
                    ui,
                    "home_java",
                    &mut idx,
                    &indices,
                    |i| labels.get(*i).cloned().unwrap_or_default(),
                    width,
                ) {
                    if let Some(j) = javas.get(idx) {
                        app.cfg.selected_java_path = Some(j.path.clone());
                        app.java_input = j.path.clone();
                        app.mark_dirty();
                    }
                }
            } else {
                widgets::galley(ui, "未检测到 Java", F_SMALL, DANGER_TEXT, true, width);
            }
            if widgets::icon_button(ui, Icon::Refresh, BtnKind::Secondary, 34.0) {
                app.log("正在重新扫描 Java 运行时...");
                app.refresh_java();
            }
        });
        ui.add_space(6.0);
        let mut input = app.cfg.selected_java_path.clone().unwrap_or_default();
        let resp = widgets::field(ui, "手动指定路径", &mut input, "/usr/lib/jvm/.../bin/java");
        if resp.changed() {
            app.cfg.selected_java_path = if input.trim().is_empty() {
                None
            } else {
                Some(input.trim().to_owned())
            };
            app.mark_dirty();
        }

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(
                ui,
                Btn::new("游戏设置", BtnKind::Primary).h(38.0).w(116.0),
            ) {
                app.page = Page::Instance;
                app.ensure_instance_loaded();
            }
            if widgets::button(
                ui,
                Btn::new("账户", BtnKind::Secondary)
                    .h(38.0)
                    .w(92.0)
                    .icon(Icon::Plus),
            ) {
                app.page = Page::Accounts;
            }
            if widgets::button(ui, Btn::new("目录", BtnKind::Ghost).h(38.0).w(76.0).icon(Icon::Folder)) {
                system::open_path(std::path::Path::new(&app.cfg.minecraft_root));
            }
        });
        ui.add_space(6.0);
        widgets::hint_wrapped(ui, "F5 刷新版本与 Java　·　Ctrl+L 启动　·　Ctrl+1~4 切换页面");
    });
}

/// 启动前检查清单：Java / 账号 / 实例文件 / 内存 / 模组兼容。
fn checklist(app: &mut App, ui: &mut Ui) {
    struct Item {
        ok: bool,
        warn: bool,
        text: String,
        hint: String,
        page: Option<Page>,
    }
    let mut items: Vec<Item> = Vec::new();

    // Java
    let java_major = app
        .cfg
        .selected_java_path
        .as_ref()
        .and_then(|p| app.java_list.iter().find(|j| &j.path == p))
        .map(|j| java::major_version(&j.version))
        .unwrap_or(0);
    let (min, max, _rec) = java::java_range(
        &app.cfg.minecraft_root,
        app.selected_version.as_deref().unwrap_or(""),
    );
    let java_exists = app
        .cfg
        .selected_java_path
        .as_ref()
        .map(|p| std::path::Path::new(p).is_file())
        .unwrap_or(false);
    items.push(Item {
        ok: java_exists && java_major >= min && java_major <= max,
        warn: java_exists && (java_major < min || java_major > max),
        text: if java_exists {
            format!("Java {java_major} 就绪")
        } else {
            "未选择 Java 运行时".to_owned()
        },
        hint: if java_exists && java_major < min {
            format!("需要 Java {min}+")
        } else if java_exists && java_major > max {
            format!("建议不超过 Java {max}")
        } else if !java_exists {
            "在右侧选择或手动填写路径".to_owned()
        } else {
            format!("支持区间 Java {min} ~ {max}")
        },
        page: Some(Page::Settings),
    });

    // 账号
    let account = app.cfg.selected_account().cloned();
    let has_account = account.is_some();
    let (acc_ok, acc_warn, acc_hint) = match &account {
        None => (false, false, "添加离线账户即可启动".to_owned()),
        Some(a) if a.is_msa() => {
            let now = crate::services::msa::now_ts();
            if a.refresh_token.is_empty() {
                (false, true, "正版登录已失效，请到账户页重新登录".to_owned())
            } else if a.token_expires_at > now + 300 {
                (true, false, "正版令牌有效（过期后启动前自动续期）".to_owned())
            } else {
                (true, false, "正版令牌将在启动前自动续期".to_owned())
            }
        }
        Some(a) if a.is_offline() => (true, false, "离线 UUID 按 v3 规则生成".to_owned()),
        Some(_) => (true, false, "外置登录：Yggdrasil 认证令牌".to_owned()),
    };
    items.push(Item {
        ok: acc_ok || (has_account && !acc_warn),
        warn: acc_warn,
        text: if has_account {
            format!("账户 {}", app.selected_account_name())
        } else {
            "未选择游戏账户".to_owned()
        },
        hint: acc_hint,
        page: Some(Page::Accounts),
    });

    // 实例文件
    let instance = app.selected_version.clone().unwrap_or_default();
    let json_ok = !instance.is_empty()
        && std::path::Path::new(&app.cfg.minecraft_root)
            .join("versions")
            .join(&instance)
            .join(format!("{instance}.json"))
            .is_file();
    let jar_ok = launch_jar_present(app, &instance);
    items.push(Item {
        ok: json_ok && jar_ok,
        warn: json_ok && !jar_ok,
        text: if json_ok && jar_ok {
            format!("实例 {instance} 完整")
        } else if json_ok {
            format!("实例 {instance} 缺少客户端 Jar")
        } else {
            "未选择可用实例".to_owned()
        },
        hint: if json_ok && jar_ok {
            "版本 JSON 与依赖库已就绪".to_owned()
        } else {
            "去「下载」页安装该版本".to_owned()
        },
        page: Some(Page::Download),
    });

    // 内存
    let mem = if app.inst.cfg.use_custom_settings {
        app.inst.cfg.custom_memory
    } else {
        app.cfg.memory_mb() as i32
    };
    let total = system::total_memory_gib().unwrap_or(0.0);
    let mem_ok = mem >= 1024 && (total <= 0.0 || (mem as f64 / 1024.0) < total * 0.9);
    items.push(Item {
        ok: mem_ok,
        warn: !mem_ok,
        text: format!("分配内存 {mem} MB"),
        hint: if total > 0.0 {
            format!("系统内存 {total:.1} GiB")
        } else {
            "建议留出 2 GB 给系统".to_owned()
        },
        page: Some(Page::Instance),
    });

    // 模组兼容
    if app.inst.compat.is_fabric {
        let ok = app.inst.compat.compatible();
        let loader = app.inst.compat.loader_version.clone().unwrap_or_default();
        items.push(Item {
            ok,
            warn: !ok,
            text: if ok {
                format!("Fabric Loader {loader} 兼容")
            } else {
                "存在不兼容 Fabric 模组".to_owned()
            },
            hint: if ok {
                format!("已扫描 {} 个模组", app.inst.mods.len())
            } else {
                app.inst
                    .compat
                    .issues
                    .first()
                    .map(|i| format!("{} 需要 {}", i.mod_name, i.constraint))
                    .unwrap_or_else(|| "请升级 Loader 或移除该模组".to_owned())
            },
            page: Some(Page::Instance),
        });
    }

    let ok_count = items.iter().filter(|i| i.ok).count();
    let mut goto: Option<Page> = None;
    widgets::panel(ui, |ui| {
        widgets::panel_header(ui, "启动检查", |ui| {
            widgets::badge(
                ui,
                &format!("{ok_count}/{}", items.len()),
                if ok_count == items.len() { CYAN } else { CHIP_BG },
                if ok_count == items.len() { NAVY } else { MUTED },
            );
        });
        ui.add_space(4.0);
        for item in &items {
            let (rect, resp) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), 34.0),
                Sense::click(),
            );
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                ui.painter().rect_filled(
                    rect,
                    egui::CornerRadius::same(R_SM),
                    alpha(CYAN, 0.08),
                );
            }
            let dot = Pos2::new(rect.left() + 12.0, rect.center().y);
            let color = if item.ok {
                OK_TEXT
            } else if item.warn {
                Color32::from_rgb(0xa4, 0x76, 0x1a)
            } else {
                DANGER_TEXT
            };
            ui.painter().circle_filled(dot, 4.5, color);
            if item.ok {
                ui.painter().circle_stroke(dot, 8.0, Stroke::new(1.2, alpha(color, 0.45)));
            }
            ui.painter().text(
                Pos2::new(rect.left() + 26.0, rect.center().y - 6.0),
                egui::Align2::LEFT_CENTER,
                &item.text,
                font(F_SMALL),
                INK,
            );
            ui.painter().text(
                Pos2::new(rect.left() + 26.0, rect.center().y + 8.0),
                egui::Align2::LEFT_CENTER,
                &item.hint,
                font(F_CAPTION),
                MUTED_SOFT,
            );
            if resp.clicked() {
                goto = item.page;
            }
            ui.add_space(2.0);
        }
    });
    if let Some(page) = goto {
        app.page = page;
        if page == Page::Instance {
            app.ensure_instance_loaded();
        }
    }
}

fn launch_jar_present(app: &App, instance: &str) -> bool {
    if instance.is_empty() {
        return false;
    }
    let root = std::path::Path::new(&app.cfg.minecraft_root);
    let own = root
        .join("versions")
        .join(instance)
        .join(format!("{instance}.jar"));
    if own.is_file() {
        return true;
    }
    // 继承实例：父版本的客户端 Jar 也算就绪
    system::base_version_of(&app.cfg.minecraft_root, instance)
        .map(|base| {
            root.join("versions")
                .join(&base)
                .join(format!("{base}.jar"))
                .is_file()
        })
        .unwrap_or(false)
}

fn log_panel(app: &mut App, ui: &mut Ui) {
    widgets::panel(ui, |ui| {
        // 工具栏
        let full = ui.available_width();
        ui.horizontal(|ui| {
            widgets::galley(ui, "控制台", F_HEAD, NAVY, true, 90.0);
            let filter_w = (full - 360.0).clamp(140.0, 260.0);
            if full > 520.0 {
                let mut filter = app.log_filter.clone();
                let resp = widgets::field_sized(ui, "", &mut filter, "过滤日志…", filter_w);
                if resp.changed() {
                    app.log_filter = filter;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, Icon::Trash, BtnKind::Ghost, 32.0) {
                    app.logs.clear();
                }
                if widgets::icon_button(ui, Icon::Folder, BtnKind::Ghost, 32.0) {
                    system::open_path(&crate::services::config::log_dir());
                }
                if widgets::icon_button(ui, Icon::Copy, BtnKind::Ghost, 32.0) {
                    let text = app
                        .logs
                        .iter()
                        .filter(|l| !app.simple_log || l.is_mc)
                        .map(|l| l.formatted())
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(text);
                    app.toast("日志已复制到剪贴板");
                }
                let mut simple = app.simple_log;
                if widgets::checkbox(ui, &mut simple, "仅游戏") {
                    app.simple_log = simple;
                    app.cfg.is_simplified_log_enabled = simple;
                    app.mark_dirty();
                }
                let mut follow = app.log_follow;
                if widgets::checkbox(ui, &mut follow, "跟随") {
                    app.log_follow = follow;
                }
            });
        });
        ui.add_space(8.0);

        // 日志面板（排版结果按 行数/过滤词/宽度 缓存）
        let console = egui::Frame::new()
            .fill(Color32::from_rgb(0xf3, 0xf8, 0xfc))
            .stroke(Stroke::new(1.0, LINE_SOFT))
            .corner_radius(egui::CornerRadius::same(R_SM))
            .inner_margin(Vec2::new(10.0, 8.0));
        console.show(ui, |ui| {
            ui.set_min_height(300.0);
            ui.set_max_height(300.0);
            let width = ui.available_width() - 6.0;
            let needle = app.log_filter.trim().to_lowercase();
            let cache_key_width = (width * 4.0) as i32;
            let need_rebuild = match &app.log_cache {
                Some((len, filter, simple, w, _)) => {
                    *len != app.logs.len()
                        || *filter != needle
                        || *simple != app.simple_log
                        || *w != cache_key_width
                }
                None => true,
            };
            if need_rebuild {
                let mut job = LayoutJob::default();
                job.wrap.max_width = width.max(120.0);
                job.wrap.break_anywhere = true;
                let font_id = FontId::new(F_MONO, egui::FontFamily::Monospace);
                let keep = app.cfg.log_lines.clamp(200, 10_000) as usize;
                let lines = app
                    .logs
                    .iter()
                    .rev()
                    .take(keep)
                    .rev()
                    .filter(|l| !app.simple_log || l.is_mc)
                    .filter(|l| needle.is_empty() || l.formatted().to_lowercase().contains(&needle))
                    .cloned()
                    .collect::<Vec<_>>();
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
                        if needle.is_empty() {
                            "尚无日志。"
                        } else {
                            "没有匹配的日志行。"
                        },
                        0.0,
                        TextFormat {
                            font_id: font_id.clone(),
                            color: MUTED_SOFT,
                            ..Default::default()
                        },
                    );
                }
                let galley = ui.painter().layout_job(job);
                app.log_cache = Some((
                    app.logs.len(),
                    needle.clone(),
                    app.simple_log,
                    cache_key_width,
                    galley,
                ));
            }
            let galley = app
                .log_cache
                .as_ref()
                .map(|(_, _, _, _, g)| g.clone())
                .unwrap();
            ScrollArea::vertical()
                .stick_to_bottom(app.log_follow)
                .auto_shrink([false, false])
                .id_salt("console_scroll")
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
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
            let mut req = req;
            // 正版令牌：过期或临期（5 分钟内）先静默续期
            if req.account.is_msa() {
                let now = crate::services::msa::now_ts();
                if req.account.token_expires_at == 0 || req.account.token_expires_at <= now + 300 {
                    lines.push(crate::services::log::LogLine::new(
                        "正版令牌已过期或临近过期，正在静默续期...",
                        "@.launcher.Account",
                        crate::services::log::LogLevel::Info,
                        false,
                    ));
                    if req.account.refresh_token.is_empty() {
                        for l in lines {
                            crate::app::emit(&tx, crate::app::Event::Log(l));
                        }
                        crate::app::emit(
                            &tx,
                            crate::app::Event::Log(crate::services::log::LogLine::error(
                                "正版登录已失效（没有可用的刷新令牌），请在账户页重新登录",
                            )),
                        );
                        crate::app::emit(
                            &tx,
                            crate::app::Event::Toast("正版登录已失效，请重新登录".to_owned()),
                        );
                        crate::app::emit(&tx, crate::app::Event::GameExit(-1));
                        return;
                    }
                    match crate::services::msa::refresh_minecraft(&req.account.refresh_token) {
                        Ok((token, expires_at, refresh)) => {
                            req.account.access_token = token.clone();
                            req.account.token_expires_at = expires_at;
                            req.account.refresh_token = refresh.clone();
                            crate::app::emit(
                                &tx,
                                crate::app::Event::MsaTokenUpdated {
                                    uuid: req.account.uuid.clone(),
                                    access_token: token,
                                    refresh_token: refresh,
                                    expires_at,
                                },
                            );
                            lines.push(crate::services::log::LogLine::new(
                                "正版令牌已续期",
                                "@.launcher.Account",
                                crate::services::log::LogLevel::Info,
                                false,
                            ));
                        }
                        Err(e) => {
                            for l in lines {
                                crate::app::emit(&tx, crate::app::Event::Log(l));
                            }
                            crate::app::emit(
                                &tx,
                                crate::app::Event::Log(crate::services::log::LogLine::error(
                                    format!("正版令牌续期失败：{e}，请在账户页重新登录"),
                                )),
                            );
                            crate::app::emit(
                                &tx,
                                crate::app::Event::Toast("正版令牌续期失败，请重新登录".to_owned()),
                            );
                            crate::app::emit(&tx, crate::app::Event::GameExit(-1));
                            return;
                        }
                    }
                }
            }
            // 账户皮肤：写进实例的 CustomSkinLoader 本地皮肤（离线用 SkinPath，外置用皮肤站缓存）
            let skin_src: Option<(String, Vec<u8>)> = if req.account.is_offline() {
                req.account.skin_path.clone().and_then(|p| {
                    match std::fs::read(&p) {
                        Ok(b) => Some((p, b)),
                        Err(e) => {
                            lines.push(crate::services::log::LogLine::new(
                                format!("读取离线皮肤失败 {p}：{e}"),
                                "@.launcher.Skin",
                                crate::services::log::LogLevel::Warn,
                                false,
                            ));
                            None
                        }
                    }
                })
            } else {
                let cache = crate::services::skin::cache_path(
                    &crate::services::config::base_dir(),
                    &req.account.uuid,
                );
                std::fs::read(&cache)
                    .ok()
                    .map(|b| (cache.display().to_string(), b))
            };
            if let Some((src, bytes)) = skin_src {
                let mc = crate::services::version::guess_base_version(&req.instance)
                    .unwrap_or_else(|| req.instance.clone());
                let loader = crate::services::system::loader_of_instance(
                    &req.cfg.minecraft_root,
                    &req.instance,
                );
                // 外置账户在原版实例上不打扰（皮肤站皮肤本应由 authlib-injector 提供）
                if req.account.is_offline() || loader != "vanilla" {
                    let game_dir = req.cfg.game_dir(&req.instance);
                    let mods_dir = req.cfg.mods_dir(&req.instance);
                    let cache_dir = crate::services::config::base_dir().join("cache");
                    let mut log = |m: String| {
                        lines.push(crate::services::log::LogLine::new(
                            m,
                            "@.launcher.Skin",
                            crate::services::log::LogLevel::Info,
                            false,
                        ));
                    };
                    if let Err(e) = crate::services::skin::apply_offline_skin(
                        &game_dir,
                        &mods_dir,
                        &mc,
                        loader,
                        &req.account.username,
                        &bytes,
                        &cache_dir,
                        &mut log,
                    ) {
                        lines.push(crate::services::log::LogLine::new(
                            format!("皮肤未写入游戏（{src}）：{e}"),
                            "@.launcher.Skin",
                            crate::services::log::LogLevel::Warn,
                            false,
                        ));
                    }
                }
            }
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
                            crate::app::emit(
                                &tx,
                                crate::app::Event::Launched(running.child.clone(), running.pid),
                            );
                            loop {
                                let mut child = match running.child.lock() {
                                    Ok(c) => c,
                                    Err(_) => break,
                                };
                                match child.try_wait() {
                                    Ok(Some(status)) => {
                                        crate::app::emit(
                                            &tx,
                                            crate::app::Event::GameExit(
                                                status.code().unwrap_or(-1),
                                            ),
                                        );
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
                            crate::app::emit(
                                &tx,
                                crate::app::Event::Log(
                                    crate::services::log::LogLine::error(e),
                                ),
                            );
                            crate::app::emit(&tx, crate::app::Event::GameExit(-1));
                        }
                    }
                }
                Err(e) => {
                    for l in lines {
                        crate::app::emit(&tx, crate::app::Event::Log(l));
                    }
                    crate::app::emit(
                        &tx,
                        crate::app::Event::Log(crate::services::log::LogLine::error(format!(
                            "启动失败：{e}"
                        ))),
                    );
                    crate::app::emit(&tx, crate::app::Event::GameExit(-1));
                }
            }
        });

        // 立即把「启动中」反馈给用户，进程 PID 到达后再切换为运行态
        self.launching = true;
        self.run_started = Some(ctx.input(|i| i.time));

        if behavior == 1 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        } else if behavior == 2 {
            std::thread::sleep(std::time::Duration::from_millis(600));
            std::process::exit(0);
        }
    }

    /// 结束正在运行的游戏进程（子进程被 kill 后，等待线程会发出退出事件）。
    pub fn stop_game(&mut self, _ctx: &egui::Context) {
        if self.game.is_none() {
            self.toast("进程尚未就绪，请稍候");
            return;
        }
        // 先取走结果，再打日志（避免持有 self.game 借用时调用 &mut self）
        let outcome: Result<(), String> = {
            let Some(game) = &self.game else {
                return;
            };
            match game.child.lock() {
                Ok(mut child) => match child.kill() {
                    Ok(()) => Ok(()),
                    Err(e) => Err(format!("结束进程失败：{e}")),
                },
                Err(_) => Err("无法获取游戏进程句柄".to_owned()),
            }
        };
        match outcome {
            Ok(()) => self.log_line(crate::services::log::LogLine::new(
                "已请求结束游戏进程",
                "@.launcher.ProcessBuilder",
                crate::services::log::LogLevel::Warn,
                false,
            )),
            Err(e) => self.log_error(e),
        }
    }
}
