//! 设置页：浅蓝分类侧栏 + 白色选项组（BA 参考结构）。

use eframe::egui::{self, Align, Color32, Layout, Rect, ScrollArea, Sense, Ui, Vec2};

use crate::app::{App, Dialog};
use crate::services::{system, AppInfo};
use crate::theme::*;
use crate::widgets::{self, Btn, BtnKind, Icon};

pub fn ui(app: &mut App, ui: &mut Ui) {
    let rail_w = 176.0_f32;
    let (outer, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ui.available_height().max(460.0)),
        Sense::hover(),
    );

    // 浅蓝侧栏 + 白色面板（.ba-options 结构）
    let p = ui.painter();
    p.rect(
        outer,
        egui::CornerRadius::same(3),
        Color32::WHITE,
        egui::Stroke::new(1.0, Color32::from_rgb(0xa9, 0xc3, 0xd2)),
        egui::StrokeKind::Inside,
    );
    let rail = Rect::from_min_size(outer.min, Vec2::new(rail_w, outer.height()));
    p.rect_filled(rail, egui::CornerRadius::ZERO, OPTIONS_RAIL);
    p.line_segment(
        [rail.right_top(), rail.right_bottom()],
        egui::Stroke::new(1.0, Color32::from_rgb(0x8c, 0xbd, 0xcd)),
    );

    // 侧栏项
    let mut y = outer.top();
    for (i, label) in ["全局游戏设置", "启动器设置"].iter().enumerate() {
        let item_rect = Rect::from_min_size(
            egui::Pos2::new(rail.left(), y),
            Vec2::new(rail.width(), 74.0),
        );
        let resp = ui.interact(
            item_rect,
            egui::Id::new(("settings_rail", i)),
            Sense::click(),
        );
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = app.settings_tab == i;
        if selected {
            ui.painter()
                .rect_filled(item_rect, egui::CornerRadius::ZERO, Color32::WHITE);
        } else if resp.hovered() {
            ui.painter().rect_filled(
                item_rect,
                egui::CornerRadius::ZERO,
                Color32::from_white_alpha(110),
            );
        }
        ui.painter().line_segment(
            [
                egui::Pos2::new(item_rect.left() + 10.0, item_rect.bottom()),
                egui::Pos2::new(item_rect.right() - 10.0, item_rect.bottom()),
            ],
            egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x8c, 0xbd, 0xcd, 0x66)),
        );
        ui.painter().text(
            item_rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            font(if selected { F_HEAD } else { F_SMALL + 2.0 }),
            if selected { INK } else { RAIL_TEXT },
        );
        if resp.clicked() {
            app.settings_tab = i;
        }
        y += 74.0;
    }
    // 侧栏底部四个小图案
    let motif_rect = Rect::from_min_size(
        egui::Pos2::new(rail.left() + 14.0, outer.bottom() - 24.0),
        Vec2::new(76.0, 16.0),
    );
    crate::paint::motif_quartet(ui.painter(), motif_rect);

    // 内容区
    let pane = Rect::from_min_max(
        egui::Pos2::new(rail.right() + 10.0, outer.top() + 10.0),
        egui::Pos2::new(outer.right() - 10.0, outer.bottom() - 10.0),
    );
    ui.painter().rect_filled(
        pane,
        egui::CornerRadius::same(2),
        Color32::from_rgb(0xee, 0xee, 0xee),
    );

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(pane.shrink(8.0))
            .layout(Layout::top_down(Align::LEFT)),
        |ui| {
            ui.set_width(pane.width() - 16.0);
            ScrollArea::vertical()
                .id_salt("settings_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if app.settings_tab == 0 {
                        global_game(app, ui);
                    } else {
                        launcher(app, ui);
                    }
                });
        },
    );
}

/// 白色选项组（组标题前窄青竖线 + 虚线分隔）。
fn group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame::new()
        .fill(Color32::WHITE)
        .inner_margin(Vec2::new(16.0, 14.0));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(3.0, 17.0), Sense::hover());
            ui.painter()
                .rect_filled(r, egui::CornerRadius::same(2), Color32::from_rgb(0x75, 0xd1, 0xe6));
            ui.add_space(6.0);
            widgets::galley(ui, title, F_HEAD, INK, false, f32::INFINITY);
        });
        ui.add_space(6.0);
        // 虚线
        let y = ui.cursor().top();
        let rect = Rect::from_min_size(
            egui::Pos2::new(ui.max_rect().left(), y),
            Vec2::new(ui.available_width(), 1.0),
        );
        dashed_line(ui.painter(), rect, Color32::from_rgb(0xd5, 0xdb, 0xde));
        ui.add_space(8.0);
        add(ui);
    });
    ui.add_space(8.0);
}

fn dashed_line(painter: &egui::Painter, rect: Rect, color: Color32) {
    let mut x = rect.left();
    while x < rect.right() {
        let end = (x + 5.0).min(rect.right());
        painter.line_segment(
            [egui::Pos2::new(x, rect.top()), egui::Pos2::new(end, rect.top())],
            egui::Stroke::new(1.0, color),
        );
        x += 9.0;
    }
}

fn global_game(app: &mut App, ui: &mut Ui) {
    group(ui, "版本隔离", |ui| {
        widgets::hint_wrapped(
            ui,
            "启用后每个版本拥有独立的 mods、存档与配置；关闭则全部共用 .minecraft 根目录。",
        );
        ui.add_space(4.0);
        let current = app.cfg.version_isolation_index == 0;
        if widgets::radio(ui, current, "是（推荐：各版本独立 mods 与存档）", 420.0) && !current {
            app.cfg.version_isolation_index = 0;
            app.mark_dirty();
        }
        if widgets::radio(ui, !current, "否（共享同一个 .minecraft 根目录）", 420.0) && current {
            app.cfg.version_isolation_index = 1;
            app.mark_dirty();
        }
    });

    group(ui, "实例列表", |ui| {
        let mut hide = app.cfg.hide_inherited_vanilla;
        if widgets::checkbox(ui, &mut hide, "隐藏被加载器依赖的原版实例") {
            app.cfg.hide_inherited_vanilla = hide;
            app.mark_dirty();
            app.refresh_versions();
        }
        widgets::hint_wrapped(ui, "例如装了 Fabric 之后不再显示其依赖的原版目录，列表更清爽。");
    });

    group(ui, "游戏根目录", |ui| {
        let mut root = app.cfg.minecraft_root.clone();
        let resp = widgets::field(ui, "路径", &mut root, ".minecraft");
        if resp.changed() {
            app.cfg.minecraft_root = root.clone();
            app.mark_dirty();
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("浏览...", BtnKind::Secondary).h(34.0)) {
                app.dialog = Dialog::Folder(app.cfg.minecraft_root.clone());
            }
            if widgets::button(ui, Btn::new("打开目录", BtnKind::Ghost).h(34.0)) {
                system::open_path(std::path::Path::new(&app.cfg.minecraft_root));
            }
            if widgets::button(ui, Btn::new("重新扫描", BtnKind::Primary).h(34.0)) {
                app.refresh_versions();
                app.refresh_java();
                app.toast("已重新扫描游戏版本与 Java");
            }
        });
    });

    group(ui, "内存与 JVM", |ui| {
        let mut mem = app.cfg.memory_mb() as i32;
        let before = mem;
        widgets::slider_row(ui, "最大分配内存", &mut mem, 512, 32768, " M");
        if mem != before {
            app.cfg.max_memory = mem.to_string();
            app.mark_dirty();
        }
        widgets::hint_wrapped(ui, "建议留出 2GB 以上给系统；该值会被实例独立设置覆盖。");
        ui.add_space(6.0);
        let mut jvm = app.cfg.jvm_args.clone();
        let resp = widgets::field(
            ui,
            "全局 JVM 参数",
            &mut jvm,
            "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions",
        );
        if resp.changed() {
            app.cfg.jvm_args = jvm;
            app.mark_dirty();
        }
    });
}

fn launcher(app: &mut App, ui: &mut Ui) {
    group(ui, "下载", |ui| {
        widgets::hint_wrapped(
            ui,
            "中国大陆用户建议使用 BMCLAPI；官方源在部分网络下会较慢。",
        );
        ui.add_space(4.0);
        let sources = [
            "BMCLAPI（推荐中国大陆用户）",
            "MCBBS 镜像源（备用，多已失效）",
            "Mojang 官方源",
        ];
        for (i, label) in sources.iter().enumerate() {
            let selected = app.cfg.download_source_index as usize == i;
            if widgets::radio(ui, selected, label, 460.0) && !selected {
                app.cfg.download_source_index = i as i32;
                app.mark_dirty();
                app.docker.mc.clear();
                app.load_manifest();
            }
        }
        ui.add_space(6.0);
        let mut threads = app.cfg.max_download_threads;
        let before = threads;
        widgets::slider_row(ui, "最大并发下载数", &mut threads, 1, 32, "");
        if threads != before {
            app.cfg.max_download_threads = threads;
            app.mark_dirty();
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(
                ui,
                Btn::new(if app.speed_testing { "测速中..." } else { "下载源测速" }, BtnKind::Secondary)
                    .h(32.0)
                    .small()
                    .icon(Icon::Refresh)
                    .enabled(!app.speed_testing),
            ) {
                app.run_speed_test();
            }
            let names = ["BMCLAPI", "MCBBS", "官方"];
            for (i, name) in names.iter().enumerate() {
                let text = match app.speed_results.get(i).and_then(|v| *v) {
                    Some(ms) if ms < 900 => format!("{name} {ms} ms"),
                    Some(ms) if ms < 2500 => format!("{name} {ms} ms（一般）"),
                    Some(ms) => format!("{name} {ms} ms（慢）"),
                    None => format!("{name} —"),
                };
                let tone = match app.speed_results.get(i).and_then(|v| *v) {
                    Some(ms) if ms < 900 => OK_TEXT,
                    Some(_) => Color32::from_rgb(0xa4, 0x76, 0x1a),
                    None => MUTED_SOFT,
                };
                widgets::badge(ui, &text, CHIP_BG, tone);
                if app.speed_results.get(i).and_then(|v| *v).is_some()
                    && widgets::clickable_text(ui, "用这个", Color32::from_rgb(0x16, 0x8d, 0xc3))
                {
                    app.cfg.download_source_index = i as i32;
                    app.mark_dirty();
                    app.docker.mc.clear();
                    app.load_manifest();
                    app.toast(format!("下载源已切换为 {name}"));
                }
            }
        });
        widgets::hint_wrapped(ui, "测速会分别请求三个源的版本清单并比较耗时，结果仅反映当前网络。");
    });

    group(ui, "启动行为", |ui| {
        let behaviors = ["保持启动器窗口开启", "游戏启动后自动隐藏启动器", "游戏启动后完全退出启动器"];
        for (i, label) in behaviors.iter().enumerate() {
            let selected = app.cfg.game_launch_behavior_index as usize == i;
            if widgets::radio(ui, selected, label, 460.0) && !selected {
                app.cfg.game_launch_behavior_index = i as i32;
                app.mark_dirty();
            }
        }
        ui.add_space(6.0);
        let mut auto_console = app.cfg.auto_open_console;
        if widgets::checkbox(ui, &mut auto_console, "启动游戏时回到主页控制台") {
            app.cfg.auto_open_console = auto_console;
            app.mark_dirty();
        }
        let mut simple = app.cfg.is_simplified_log_enabled;
        if widgets::checkbox(ui, &mut simple, "精简日志（仅显示游戏输出）") {
            app.cfg.is_simplified_log_enabled = simple;
            app.simple_log = simple;
            app.mark_dirty();
        }
    });

    group(ui, "界面与动效", |ui| {
        let mut reduce = app.cfg.reduce_motion;
        if widgets::checkbox(ui, &mut reduce, "减少动态效果（关闭背景呼吸、弹窗入场与点击光效）") {
            app.cfg.reduce_motion = reduce;
            app.mark_dirty();
        }
        widgets::hint_wrapped(
            ui,
            "背景几何层的透明度在 0.2 ~ 0.5 之间往返（1.25 秒单程），只影响背景，不影响正文。",
        );
        let mut auto_update = app.cfg.auto_check_updates;
        if widgets::checkbox(ui, &mut auto_update, "启动时预取版本清单（下载页列表）") {
            app.cfg.auto_check_updates = auto_update;
            app.mark_dirty();
        }
    });

    group(ui, "关于", |ui| {
        ui.horizontal(|ui| {
            widgets::badge(ui, "版本", NAVY, Color32::WHITE);
            ui.add_space(6.0);
            widgets::galley(
                ui,
                AppInfo::VERSION,
                F_BODY,
                INK,
                true,
                f32::INFINITY,
            );
        });
        ui.add_space(6.0);
        widgets::galley(
            ui,
            "Schale Minecraft Launcher · Rust + egui 重写版 · GPL-3.0",
            F_SMALL,
            MUTED,
            false,
            ui.available_width(),
        );
        widgets::galley(
            ui,
            &format!(
                "配置：{}　·　日志：{}",
                crate::services::config::config_path().display(),
                crate::services::config::service_log_path().display()
            ),
            F_CAPTION,
            MUTED_SOFT,
            false,
            ui.available_width(),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("打开项目主页", BtnKind::Primary).h(38.0)) {
                system::open_url(AppInfo::REPOSITORY);
            }
            if widgets::button(ui, Btn::new("打开配置目录", BtnKind::Secondary).h(38.0)) {
                system::open_path(&crate::services::config::base_dir());
            }
            if widgets::button(ui, Btn::new("反馈日志", BtnKind::Ghost).h(38.0)) {
                app.toast("日志文件：smcl-latest.log 与 logs/forge-install.log");
            }
        });
    });
}
