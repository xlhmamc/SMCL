//! BA 控件套件：按钮、选择控件、输入、滑杆、列表行、分类栏、弹窗外壳、进度与提示。
//!
//! 约定：可点击按钮的填充只用青蓝 / 浅蓝 / 白 / 黄；藏青仅用于文字、描边与结构。
//! 斜角只作用于背景几何，文字与命中区域保持正立。

use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Id, Layout, Pos2, Rect, Response, RichText, TextureHandle,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, WidgetText,
};

use crate::paint;
use crate::theme::*;

// ---------------------------------------------------------------- 文本

pub fn galley(
    ui: &mut Ui,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
    wrap: f32,
) -> Rect {
    let g = ui
        .painter()
        .layout(text.to_owned(), font(size), color, wrap);
    let desired = g.size();
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter();
    if bold {
        let o = if size >= 18.0 { 0.8 } else { 0.55 };
        p.galley(rect.left_top() + Vec2::new(o, 0.0), g.clone(), color);
    }
    p.galley(rect.left_top(), g, color);
    rect
}

/// 单行高度（随字体/平台变化，用于自适应行高）。
pub fn line_height(ui: &Ui, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap("Ag".to_owned(), font(size), INK)
        .size()
        .y
}

/// 单行文本：超宽自动截断并加省略号，绝不换行（避免把行撑高）。
pub fn ellipsized(
    ui: &mut Ui,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
    max_w: f32,
) -> Rect {
    let fitted = fit_text(ui, text, size, max_w.max(24.0));
    let g = ui
        .painter()
        .layout_no_wrap(fitted, font(size), color);
    let desired = Vec2::new(g.size().x.min(max_w.max(24.0)), g.size().y);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter();
    if bold {
        let o = if size >= 18.0 { 0.8 } else { 0.55 };
        p.galley(rect.left_top() + Vec2::new(o, 0.0), g.clone(), color);
    }
    p.galley(rect.left_top(), g, color);
    rect
}

pub fn label(ui: &mut Ui, text: &str) -> Rect {
    galley(ui, text, F_BODY, INK, false, f32::INFINITY)
}

pub fn label_bold(ui: &mut Ui, text: &str) -> Rect {
    galley(ui, text, F_BODY, INK, true, f32::INFINITY)
}

pub fn muted(ui: &mut Ui, text: &str) -> Rect {
    galley(ui, text, F_SMALL, MUTED, false, f32::INFINITY)
}

pub fn hint_wrapped(ui: &mut Ui, text: &str) {
    galley(ui, text, F_CAPTION, MUTED_SOFT, false, ui.available_width());
}

pub fn heading(ui: &mut Ui, text: &str) {
    galley(ui, text, F_TITLE, NAVY, true, f32::INFINITY);
}

/// 章节标题牌（藏青斜面 + 左青边 + 白色文字）。
pub fn section_title(ui: &mut Ui, text: &str) {
    let size = Vec2::new(ui.available_width().min(320.0), 34.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    paint::section_title(ui.painter(), rect.shrink2(Vec2::new(10.0, 0.0)), 30.0);
    ui.painter().text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font(F_HEAD),
        Color32::WHITE,
    );
}

/// 带黄色短线的标题（用于弹窗标题带与页面主标题之外的栏目标题）。
pub fn title_with_rule(ui: &mut Ui, text: &str, size: f32) {
    let r = galley(ui, text, size, NAVY, true, f32::INFINITY);
    let y = r.bottom() + 4.0;
    ui.painter().line_segment(
        [Pos2::new(r.left(), y), Pos2::new(r.left() + r.width() * 0.8, y)],
        Stroke::new(3.0, alpha(YELLOW_LINE, 0.94)),
    );
    ui.add_space(6.0);
}

// ---------------------------------------------------------------- 按钮

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    /// 主操作：青蓝
    Primary,
    /// 次操作：浅蓝
    Secondary,
    /// 白底
    White,
    /// 确认/进入：黄
    Accent,
    /// 文字按钮（无底色）
    Ghost,
    /// 描边按钮
    Outline,
}

#[derive(Clone, Copy)]
pub struct Btn<'a> {
    pub label: &'a str,
    pub kind: BtnKind,
    pub height: f32,
    pub angle: f32,
    pub width: Option<f32>,
    pub enabled: bool,
    pub font_size: f32,
    pub bold: bool,
    pub icon: Option<Icon>,
    pub busy: bool,
}

impl<'a> Btn<'a> {
    pub fn new(label: &'a str, kind: BtnKind) -> Self {
        Self {
            label,
            kind,
            height: 40.0,
            angle: 10.0,
            width: None,
            enabled: true,
            font_size: F_BODY,
            bold: true,
            icon: None,
            busy: false,
        }
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    pub fn h(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    pub fn w(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    pub fn angle(mut self, a: f32) -> Self {
        self.angle = a;
        self
    }
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size;
        self
    }
    pub fn small(mut self) -> Self {
        self.height = 32.0;
        self.font_size = F_SMALL;
        self
    }
    pub fn large(mut self) -> Self {
        self.height = 50.0;
        self.font_size = F_HEAD;
        self
    }
}

fn fill_for(kind: BtnKind, enabled: bool) -> Color32 {
    if !enabled {
        return DISABLED_FILL;
    }
    match kind {
        BtnKind::Primary => BTN_CYAN,
        BtnKind::Secondary => BTN_PALE,
        BtnKind::White => BTN_WHITE,
        BtnKind::Accent => BTN_YELLOW,
        BtnKind::Ghost | BtnKind::Outline => Color32::TRANSPARENT,
    }
}

pub fn button(ui: &mut Ui, b: Btn) -> bool {
    let text_w = ui
        .painter()
        .layout_no_wrap(b.label.to_owned(), font(b.font_size), INK)
        .size()
        .x;
    let pad = if matches!(b.kind, BtnKind::Ghost) { 10.0 } else { 26.0 };
    let icon_w = if b.icon.is_some() { b.font_size + 8.0 } else { 0.0 };
    let w = b
        .width
        .unwrap_or(text_w + pad + icon_w)
        .max(56.0);
    let size = Vec2::new(w, b.height);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = if b.enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };

    let id = resp.id;
    let pressed = resp.is_pointer_button_down_on() && b.enabled;
    let t = if reduce_motion() {
        if pressed { 1.0 } else { 0.0 }
    } else {
        ui.ctx()
            .animate_bool_with_time(id.with("press"), pressed, 0.167)
    };
    let scale = 1.0 - 0.05 * t;
    let lift = if resp.hovered() && b.enabled && reduce_motion() {
        0.0
    } else if resp.hovered() && b.enabled {
        -1.0
    } else {
        0.0
    };
    let shaped = Rect::from_center_size(rect.center() + Vec2::new(0.0, lift), size * scale);
    let painter = ui.painter();

    match b.kind {
        BtnKind::Ghost => {
            if resp.hovered() {
                paint::fill_shape(
                    painter,
                    paint::sheared_points(shaped.size(), 4.0, b.angle, shaped.center()),
                    alpha(CYAN, 0.16),
                );
            }
        }
        BtnKind::Outline => {
            paint::skew_outline(
                painter,
                shaped,
                b.angle,
                4.0,
                Stroke::new(1.4, if resp.hovered() { ICON_BLUE } else { FIELD_BORDER }),
            );
            if resp.hovered() {
                paint::fill_shape(
                    painter,
                    paint::sheared_points(shaped.size(), 4.0, b.angle, shaped.center()),
                    alpha(CYAN, 0.10),
                );
            }
        }
        _ => {
            let fill = fill_for(b.kind, b.enabled);
            paint::skew_panel(painter, shaped, b.angle, 4.0, fill);
            paint::skew_highlight(
                painter,
                shaped,
                b.angle,
                4.0,
                if b.enabled { 1.0 } else { 0.0 },
            );
            if resp.hovered() && b.enabled {
                paint::fill_shape(
                    painter,
                    paint::sheared_points(shaped.size(), 4.0, b.angle, shaped.center()),
                    Color32::from_white_alpha(28),
                );
            }
        }
    }

    let color = if b.enabled {
        match b.kind {
            BtnKind::Accent => NAVY,
            _ => INK,
        }
    } else {
        DISABLED_TEXT
    };
    // 图标 + 文字整体居中，图标不压字
    let content_w = text_w + icon_w;
    let left = rect.center().x - content_w * 0.5;
    let cy = rect.center().y + lift;
    if let Some(icon) = b.icon {
        if b.busy {
            spinner_at(
                ui.painter(),
                Pos2::new(left + b.font_size * 0.46, cy),
                b.font_size * 0.34,
                color,
            );
        } else {
            let ir = Rect::from_center_size(
                Pos2::new(left + b.font_size * 0.46, cy),
                Vec2::splat(b.font_size * 0.95),
            );
            glyph(ui.painter(), ir, icon, color);
        }
    }
    let (text_pos, anchor) = if b.icon.is_some() {
        (Pos2::new(left + icon_w, cy), Align2::LEFT_CENTER)
    } else {
        (Pos2::new(rect.center().x, cy), Align2::CENTER_CENTER)
    };
    painter.text(text_pos, anchor, b.label, font(b.font_size), color);
    if b.bold {
        painter.text(
            text_pos + Vec2::new(0.6, 0.0),
            anchor,
            b.label,
            font(b.font_size),
            color,
        );
    }

    if resp.has_focus() {
        paint::skew_outline(
            ui.painter(),
            shaped.expand(3.0),
            b.angle,
            4.0,
            Stroke::new(2.0, NAVY),
        );
    }

    resp.clicked() && b.enabled
}

// ---------------------------------------------------------------- 选择控件

/// 方形勾选框（批量/列表）。返回是否改变。
pub fn checkbox(ui: &mut Ui, checked: &mut bool, text: &str) -> bool {
    let h = 28.0;
    let text_w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font(F_SMALL), INK)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(text_w + 40.0, h), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let box_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Vec2::splat(20.0),
    );
    let p = ui.painter();
    let fill = if *checked { CYAN } else { Color32::WHITE };
    p.rect(
        box_rect,
        3.0,
        fill,
        Stroke::new(1.2, if *checked { ICON_BLUE } else { Color32::from_rgb(0xad, 0xb9, 0xbf) }),
        StrokeKind::Inside,
    );
    if *checked {
        let c = box_rect.center();
        p.line_segment(
            [c + Vec2::new(-4.5, 0.5), c + Vec2::new(-1.0, 4.0)],
            Stroke::new(2.2, INK),
        );
        p.line_segment(
            [c + Vec2::new(-1.0, 4.0), c + Vec2::new(5.0, -4.5)],
            Stroke::new(2.2, INK),
        );
    }
    p.text(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font(F_SMALL),
        INK,
    );
    if resp.clicked() {
        *checked = !*checked;
        return true;
    }
    false
}

/// 即时开关（设置项）。
pub fn switch(ui: &mut Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(50.0, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let t = if reduce_motion() {
        if *on { 1.0 } else { 0.0 }
    } else {
        ui.ctx().animate_bool_with_time(resp.id, *on, 0.16)
    };
    let p = ui.painter();
    let track = Rect::from_center_size(rect.center(), Vec2::new(46.0, 24.0));
    let fill = mix(Color32::from_rgb(0xd8, 0xe3, 0xea), CYAN, t);
    p.rect_filled(track, egui::CornerRadius::same(12), fill);
    p.rect_stroke(
        track,
        egui::CornerRadius::same(12),
        Stroke::new(1.0, alpha(ICON_BLUE, 0.45)),
        StrokeKind::Inside,
    );
    let knob_x = track.left() + 12.0 + (track.width() - 24.0) * t;
    p.circle_filled(
        Pos2::new(knob_x, track.center().y),
        9.5,
        Color32::WHITE,
    );
    p.circle_stroke(
        Pos2::new(knob_x, track.center().y),
        9.5,
        Stroke::new(1.0, alpha(NAVY, 0.25)),
    );
    if resp.clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// 圆形单选（参考 `.ba-radio`）：白环 + 选中青蓝渐变中心。
pub fn radio(ui: &mut Ui, selected: bool, text: &str, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let c = Pos2::new(rect.left() + 12.0, rect.center().y);
    let p = ui.painter();
    let r = 12.0;
    if selected {
        p.circle_filled(c, r, Color32::from_rgb(0x5a, 0xc8, 0xf0));
        p.circle_filled(c, r - 2.0, Color32::from_rgb(0x96, 0xef, 0xff));
        p.circle_filled(c, r - 5.0, Color32::WHITE);
        p.circle_stroke(c, r, Stroke::new(1.0, Color32::from_rgb(0x69, 0x9a, 0xad)));
    } else {
        p.circle_filled(c, r, Color32::WHITE);
        p.circle_stroke(
            c,
            r,
            Stroke::new(1.0, Color32::from_rgb(0xad, 0xb9, 0xbf)),
        );
    }
    p.text(
        Pos2::new(c.x + r + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font(F_SMALL),
        if selected { INK } else { MUTED_SOFT },
    );
    resp.clicked()
}

/// 设置行：左说明 + 右控件（`gap` 由 row 内部处理）。
pub fn setting_row(ui: &mut Ui, title: &str, help: &str, right: impl FnOnce(&mut Ui)) {
    let full_w = ui.available_width();
    ui.horizontal_top(|ui| {
        let right_w = 190.0_f32.min(full_w * 0.42);
        let left_w = (full_w - right_w - 16.0).max(120.0);
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                galley(ui, title, F_SMALL + 1.0, INK, true, left_w);
                if !help.is_empty() {
                    galley(ui, help, F_CAPTION, MUTED_SOFT, false, left_w);
                }
            },
        );
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, 0.0),
            Layout::top_down(Align::RIGHT),
            |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), right);
            },
        );
    });
    let y = ui.cursor().top();
    ui.painter().line_segment(
        [Pos2::new(ui.max_rect().left(), y), Pos2::new(ui.max_rect().right(), y)],
        Stroke::new(1.0, alpha(LINE, 0.9)),
    );
    ui.add_space(2.0);
}

// ---------------------------------------------------------------- 输入

pub fn field(ui: &mut Ui, label_text: &str, value: &mut String, hint: &str) -> Response {
    if !label_text.is_empty() {
        galley(ui, label_text, F_SMALL, INK, true, f32::INFINITY);
        ui.add_space(2.0);
    }
    let frame = egui::Frame::new()
        .fill(FIELD_BG)
        .stroke(Stroke::new(1.0, FIELD_BORDER))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(Vec2::new(10.0, 6.0));
    let resp = frame
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(value)
                    .frame(egui::Frame::NONE)
                    .hint_text(RichText::new(hint).color(MUTED_SOFT))
                    .text_color(INK)
                    .desired_width(f32::INFINITY)
                    .align(egui::Align2::LEFT_CENTER),
            )
        })
        .inner;
    resp
}

/// 固定宽度的输入框：宽度与高度都由调用方约束，保证同行多个输入框尺寸一致。
pub fn field_sized(
    ui: &mut Ui,
    label_text: &str,
    value: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    field_fixed(ui, label_text, value, hint, width, 58.0)
}

/// 指定宽高的输入框（height 含标签）。
pub fn field_fixed(
    ui: &mut Ui,
    label_text: &str,
    value: &mut String,
    hint: &str,
    width: f32,
    height: f32,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let mut out: Option<Response> = None;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::LEFT)),
        |ui| {
            ui.set_width(width);
            out = Some(field(ui, label_text, value, hint));
        },
    );
    out.unwrap_or_else(|| ui.allocate_response(Vec2::ZERO, Sense::hover()))
}

/// 行内竖直内容块：按给定高度在行内垂直居中（避免文本块被行高裁切）。
pub fn block<R>(ui: &mut Ui, width: f32, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let avail = ui.available_rect_before_wrap();
    let top = avail.center().y - height * 0.5;
    let rect = Rect::from_min_size(
        Pos2::new(avail.left(), top),
        Vec2::new(width.min(avail.width()), height),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::LEFT)),
        |ui| {
            ui.set_max_width(rect.width());
            add(ui)
        },
    )
    .inner
}

/// 密码输入框（掩码显示）。
pub fn field_password(ui: &mut Ui, label_text: &str, value: &mut String, hint: &str) -> Response {
    if !label_text.is_empty() {
        galley(ui, label_text, F_SMALL, INK, true, f32::INFINITY);
        ui.add_space(2.0);
    }
    let frame = egui::Frame::new()
        .fill(FIELD_BG)
        .stroke(Stroke::new(1.0, FIELD_BORDER))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(Vec2::new(10.0, 6.0));
    frame
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(value)
                    .password(true)
                    .frame(egui::Frame::NONE)
                    .hint_text(RichText::new(hint).color(MUTED_SOFT))
                    .text_color(INK)
                    .desired_width(f32::INFINITY)
                    .align(egui::Align2::LEFT_CENTER),
            )
        })
        .inner
}

pub fn field_multiline(ui: &mut Ui, label_text: &str, value: &mut String, hint: &str) {
    if !label_text.is_empty() {
        galley(ui, label_text, F_SMALL, INK, true, f32::INFINITY);
        ui.add_space(2.0);
    }
    let frame = egui::Frame::new()
        .fill(FIELD_BG)
        .stroke(Stroke::new(1.0, FIELD_BORDER))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(Vec2::new(10.0, 8.0));
    frame.show(ui, |ui| {
        ui.add(
            TextEdit::multiline(value)
                .frame(egui::Frame::NONE)
                .hint_text(RichText::new(hint).color(MUTED_SOFT))
                .text_color(INK)
                .desired_width(f32::INFINITY)
                .desired_rows(2),
        );
    });
}

/// 按像素宽度截断文本（超出加省略号），避免下拉按钮被长文本撑宽。
fn fit_text(ui: &Ui, text: &str, size: f32, max_w: f32) -> String {
    let g = ui.painter().layout_no_wrap(text.to_owned(), font(size), INK);
    if g.size().x <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let candidate: String = chars[..mid].iter().collect::<String>() + "…";
        let w = ui
            .painter()
            .layout_no_wrap(candidate, font(size), INK)
            .size()
            .x;
        if w <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
}

/// 下拉框（沿用 egui ComboBox，视觉已由全局样式 BA 化）。
pub fn combo<T: PartialEq + Clone>(
    ui: &mut Ui,
    id_salt: &str,
    current: &mut T,
    options: &[T],
    render: impl Fn(&T) -> String,
    width: f32,
) -> bool {
    let mut changed = false;
    ui.scope(|ui| {
        ui.set_width(width);
        let selected_raw = match options.iter().find(|o| *o == current) {
            Some(v) => render(v),
            None => "—".to_owned(),
        };
        let selected = fit_text(ui, &selected_raw, F_SMALL, (width - 56.0).max(40.0));
        egui::ComboBox::from_id_salt(id_salt)
            .width(width - 18.0)
            .selected_text(RichText::new(selected).size(F_SMALL).color(INK))
            .show_ui(ui, |ui| {
                ui.set_min_width(width - 24.0);
                for opt in options {
                    let label = fit_text(ui, &render(opt), F_SMALL, width - 24.0);
                    if ui
                        .selectable_label(*current == *opt, RichText::new(label).size(F_SMALL))
                        .clicked()
                    {
                        *current = opt.clone();
                        changed = true;
                    }
                }
            });
    });
    changed
}

/// 数量/数值滑杆行：浅灰轨道 + 青蓝圆滑块，保留方向键与直接输入。
pub fn slider_row(ui: &mut Ui, label_text: &str, value: &mut i32, min: i32, max: i32, unit: &str) {
    let full_w = ui.available_width();
    ui.horizontal(|ui| {
        let lw = (full_w * 0.34).clamp(90.0, 190.0);
        ui.allocate_ui_with_layout(Vec2::new(lw, 30.0), Layout::left_to_right(Align::Center), |ui| {
            galley(ui, label_text, F_SMALL, INK, true, lw);
        });
        let sw = (full_w - lw - 74.0).max(80.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(sw, 30.0), Sense::click_and_drag());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let track = Rect::from_center_size(rect.center(), Vec2::new(sw - 20.0, 5.0));
        let p = ui.painter();
        p.rect_filled(track, egui::CornerRadius::same(3), Color32::from_rgb(0xcd, 0xd5, 0xd9));
        let range = (max - min).max(1) as f32;
        // 键盘
        if resp.has_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                *value = (*value - 1).max(min);
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                *value = (*value + 1).min(max);
            }
        }
        if resp.dragged() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let nt = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
                *value = min + (nt * range).round() as i32;
            }
        }
        let t = ((*value - min) as f32 / range).clamp(0.0, 1.0);
        let knob = Pos2::new(track.left() + track.width() * t, track.center().y);
        p.circle_filled(Pos2::new(track.left(), track.center().y), 6.0, Color32::from_rgb(0xd0, 0xd7, 0xda));
        p.circle_filled(Pos2::new(track.right(), track.center().y), 6.0, Color32::from_rgb(0xd0, 0xd7, 0xda));
        p.circle_filled(knob, 9.0, Color32::from_rgb(0x36, 0xb8, 0xee));
        p.circle_stroke(knob, 9.0, Stroke::new(1.0, Color32::from_rgb(0x69, 0x9a, 0xad)));

        let text = format!("{}{}", value, unit);
        ui.allocate_ui_with_layout(Vec2::new(64.0, 30.0), Layout::right_to_left(Align::Center), |ui| {
            galley(ui, &text, F_SMALL, INK, true, f32::INFINITY);
        });
    });
}

// ---------------------------------------------------------------- 容器

/// 双列布局的矩形划分（窄窗口自动改成单列堆叠）。
pub struct Columns {
    pub left: Rect,
    pub right: Rect,
    pub full: Rect,
    pub stacked: bool,
}

pub fn columns_rects(ui: &Ui, right_w: f32, gap: f32) -> Columns {
    // 用 max_rect 计算：ScrollArea 内 available 会随内容宽度漂移，max_rect 稳定。
    let origin = ui.cursor().min;
    let full = Rect::from_min_max(
        origin,
        Pos2::new(ui.max_rect().right(), ui.max_rect().bottom()),
    );
    if full.width() < right_w + 380.0 {
        return Columns {
            left: full,
            right: Rect::NOTHING,
            full,
            stacked: true,
        };
    }
    Columns {
        left: Rect::from_min_max(
            full.min,
            Pos2::new(full.right() - right_w - gap, full.bottom()),
        ),
        right: Rect::from_min_max(Pos2::new(full.right() - right_w, full.top()), full.max),
        full,
        stacked: false,
    }
}

/// 在指定列矩形内绘制（含裁剪，避免内容溢出到相邻列）。
pub fn column<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let inner = ui
        .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.set_width(rect.width());
            add(ui)
        })
        .inner;
    inner
}

/// 平直白色内容面板（重复内容、表单、列表都走这个）。
pub fn panel(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> Response {
    panel_inner(ui, None, add)
}

/// 撑满当前页面剩余高度的白色内容面板。
///
/// 列表页不要把内容面板限制在固定像素高度，否则大窗口下会在面板下方留下大片
/// 背景空白。最小高度只约束面板，不会裁剪超出内容；列表自身仍应使用 ScrollArea。
pub fn panel_fill(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) -> Response {
    panel_inner(ui, Some(height.max(0.0)), add)
}

fn panel_inner(ui: &mut Ui, min_height: Option<f32>, add: impl FnOnce(&mut Ui)) -> Response {
    let w = ui.available_width();
    let frame = egui::Frame::new()
        .fill(PAPER)
        .stroke(Stroke::new(1.0, LINE_SOFT))
        .corner_radius(egui::CornerRadius::same(R_MD))
        .inner_margin(Vec2::new(14.0, 12.0));
    frame
        .show(ui, |ui| {
            // 内容至少占满面板宽度，避免富文本较短的面板缩成窄条。
            let inner_w = (w - 28.0).max(80.0);
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            if let Some(height) = min_height {
                // Frame 的上下内边距合计 24px。
                ui.set_min_height((height - 24.0).max(0.0));
            }
            add(ui);
        })
        .response
}

/// 斜面入口卡：白色底 + 连续青边 + 左下浅蓝三角 + 右侧渐淡拼片。
pub fn slanted_card(ui: &mut Ui, height: f32, angle: f32, add: impl FnOnce(&mut Ui)) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let painter = ui.painter();
    let inset = Rect::from_min_max(
        Pos2::new(rect.left() + 14.0, rect.top()),
        Pos2::new(rect.right() - 14.0, rect.bottom()),
    );
    paint::skew_panel(painter, inset, angle, 6.0, PAPER);
    paint::card_edge(painter, inset, angle);
    let inner = Rect::from_min_max(
        Pos2::new(inset.left() + 34.0, inset.top() + 14.0),
        Pos2::new(inset.right() - 22.0, inset.bottom() - 14.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ui.set_width(inner.width());
        add(ui);
    });
    resp
}

/// 列表行（平直圆角条 + 左侧青边 + 悬停/选中态）。
pub fn list_row(
    ui: &mut Ui,
    height: f32,
    selected: bool,
    add: impl FnOnce(&mut Ui),
) -> (Response, Rect) {
    list_row_styled(ui, height, selected, false, add)
}

/// 带可选强调（左侧细青边+浅底）的列表行。
pub fn list_row_styled(
    ui: &mut Ui,
    height: f32,
    selected: bool,
    accent: bool,
    add: impl FnOnce(&mut Ui),
) -> (Response, Rect) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let fill = if selected {
        ROW_SELECTED
    } else if resp.hovered() {
        ROW_HOVER
    } else if accent {
        Color32::from_rgb(0xfb, 0xfd, 0xff)
    } else {
        PAPER
    };
    // 悬停时下方轻微投影，形成「抬起」感
    if resp.hovered() || selected {
        p.rect(
            rect.translate(Vec2::new(0.0, 2.0)).shrink2(Vec2::new(3.0, 0.0)),
            egui::CornerRadius::same(R_SM),
            Color32::from_rgba_unmultiplied(0x2d, 0x4c, 0x72, 0x12),
            Stroke::NONE,
            StrokeKind::Inside,
        );
    }
    p.rect(
        rect,
        egui::CornerRadius::same(R_SM),
        fill,
        Stroke::new(1.0, if selected { CYAN } else { LINE_SOFT }),
        StrokeKind::Inside,
    );
    // 左侧细青边
    p.rect_filled(
        Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 3.0), Vec2::new(3.0, rect.height() - 6.0)),
        egui::CornerRadius::same(2),
        if selected { CYAN } else { alpha(CYAN, 0.55) },
    );
    let inner = rect.shrink2(Vec2::new(12.0, 6.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ui.set_width(inner.width());
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(inner.width());
            add(ui);
        });
    });
    (resp, rect)
}

/// 设置分类侧栏项（浅蓝底、白色选中项、细分隔线）。
pub fn rail_item(ui: &mut Ui, text: &str, selected: bool, height: f32) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, egui::CornerRadius::ZERO, Color32::WHITE);
    } else if resp.hovered() {
        p.rect_filled(rect, egui::CornerRadius::ZERO, alpha(Color32::WHITE, 0.45));
    }
    p.line_segment(
        [
            Pos2::new(rect.left() + 10.0, rect.bottom()),
            Pos2::new(rect.right() - 10.0, rect.bottom()),
        ],
        Stroke::new(1.0, alpha(Color32::from_rgb(0x8c, 0xbd, 0xcd), 0.4)),
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font(if selected { F_HEAD } else { F_SMALL + 2.0 }),
        if selected { INK } else { RAIL_TEXT },
    );
    resp.clicked()
}

/// 横向页签（分段按钮）。
pub fn tabs(ui: &mut Ui, labels: &[&str], current: &mut usize, width_each: f32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        for (i, l) in labels.iter().enumerate() {
            let sel = *current == i;
            let kind = if sel { BtnKind::Primary } else { BtnKind::Secondary };
            if button(
                ui,
                Btn::new(l, kind)
                    .h(36.0)
                    .angle(10.0)
                    .w(width_each),
            ) && !sel
            {
                *current = i;
                changed = true;
            }
        }
    });
    changed
}

/// 面板标题行：左侧标题固定半宽，右侧操作区右对齐（不再把按钮挤出边界）。
pub fn panel_header(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new((w * 0.55).max(120.0), 26.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                galley(ui, title, F_HEAD, NAVY, true, (w * 0.55).max(120.0));
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

pub fn badge(ui: &mut Ui, text: &str, fill: Color32, color: Color32) {
    let w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font(F_CAPTION), color)
        .size()
        .x
        + 14.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, 2.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font(F_CAPTION),
        color,
    );
}

/// 带标签的进度条：左侧阶段说明，右侧百分比。
/// 带标签与不确定状态的进度条（不确定时显示流动的青色段）。
pub fn progress_labelled_ex(ui: &mut Ui, pct: f32, label: &str, indeterminate: bool) {
    let full = ui.available_width();
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new((full - 52.0).max(80.0), 18.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                galley(
                    ui,
                    label,
                    F_CAPTION,
                    MUTED,
                    false,
                    (full - 52.0).max(80.0),
                );
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = if indeterminate {
                "进行中".to_owned()
            } else {
                format!("{pct:.0}%")
            };
            galley(ui, &text, F_CAPTION, NAVY, true, 46.0);
        });
    });
    progress_ex(ui, pct, 7.0, indeterminate);
}

/// 带不确定状态的进度条：`indeterminate` 时绘制循环移动的青色段。
pub fn progress_ex(ui: &mut Ui, pct: f32, height: f32, indeterminate: bool) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, egui::CornerRadius::same((height * 0.5) as u8), Color32::from_rgb(0xe2, 0xea, 0xf0));
    let radius = egui::CornerRadius::same((height * 0.5) as u8);
    if indeterminate {
        let t = ui.input(|i| i.time) as f32;
        let seg_w = (rect.width() * 0.26).clamp(36.0, 220.0);
        let travel = rect.width() + seg_w;
        let x = ((t * 0.55) % 1.0) * travel - seg_w;
        let left = (rect.left() + x).max(rect.left());
        let right = (rect.left() + x + seg_w).min(rect.right());
        if right > left {
            p.rect_filled(
                Rect::from_min_max(Pos2::new(left, rect.top()), Pos2::new(right, rect.bottom())),
                radius,
                CYAN,
            );
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
        return;
    }
    let fw = (rect.width() * (pct / 100.0)).clamp(0.0, rect.width());
    if fw > 0.5 {
        p.rect_filled(
            Rect::from_min_size(rect.left_top(), Vec2::new(fw, rect.height())),
            radius,
            CYAN,
        );
    }
}

/// 提示条（浅蓝底说明条）。
pub fn note(ui: &mut Ui, text: &str) {
    let frame = egui::Frame::new()
        .fill(Color32::from_rgb(0xd6, 0xef, 0xfc))
        .stroke(Stroke::new(1.0, Color32::from_rgb(0xb7, 0xd3, 0xdf)))
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(Vec2::new(10.0, 8.0));
    frame.show(ui, |ui| {
        galley(ui, text, F_SMALL, INK, false, ui.available_width());
    });
}

/// 错误文字（不用红色按钮，只用文字/图标表达）。
pub fn error_text(ui: &mut Ui, text: &str) {
    if text.is_empty() {
        return;
    }
    galley(ui, text, F_SMALL, DANGER_TEXT, true, ui.available_width());
}

pub fn spacer(ui: &mut Ui, h: f32) {
    ui.add_space(h);
}

// ---------------------------------------------------------------- 弹窗外壳

pub struct ModalSpec<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub width: f32,
    /// 上限高度（超出屏幕时收缩）
    pub max_height: f32,
    /// 期望高度（内容较少的弹窗不要拉满）
    pub height: f32,
}

pub enum ModalResult {
    Open,
    Closed,
}

/// BA 弹窗外壳：暗遮罩 + 浅灰面板 + 左侧三角标题带 + 居中标题 + 黄色短线
/// + 右侧无框藏青关闭叉 + 可滚动内容区 + 固定 footer。
///
/// 全部绘制与交互都在同一个 Foreground Area 内完成，保证层级、命中测试与键盘行为一致。
pub fn modal(
    ctx: &egui::Context,
    spec: ModalSpec,
    body: impl FnOnce(&mut Ui),
    footer: impl FnOnce(&mut Ui),
) -> (ModalResult, Rect) {
    let screen = ctx.content_rect();
    let mut closed = false;

    let anim = if reduce_motion() {
        1.0
    } else {
        ctx.animate_bool_with_time(Id::new(spec.id).with("enter"), true, 0.333)
    };
    let offset = Vec2::new(0.0, 24.0 * (1.0 - anim));

    let width = spec.width.min(screen.width() - 40.0);
    let max_h = spec.max_height.min(screen.height() - 60.0);
    let height = spec.height.clamp(180.0, max_h);
    let panel = Rect::from_center_size(
        screen.center() + offset + Vec2::new(0.0, -6.0),
        Vec2::new(width, height),
    );

    let header_h = 64.0;
    let footer_h = 62.0;

    egui::Area::new(Id::new(spec.id).with("root"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_clip_rect(screen);
            // 遮罩（点击空白关闭）
            let (scrim_rect, scrim_resp) =
                ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                scrim_rect,
                egui::CornerRadius::ZERO,
                alpha(Color32::BLACK, 0.498),
            );
            if scrim_resp.clicked() {
                closed = true;
            }

            let p = ui.painter().clone();
            // 面板
            p.rect(
                panel,
                egui::CornerRadius::same(R_LG),
                POPUP,
                Stroke::new(1.0, alpha(Color32::WHITE, 0.7)),
                StrokeKind::Inside,
            );
            let header_rect = Rect::from_min_size(panel.min, Vec2::new(panel.width(), header_h));
            p.rect(
                header_rect,
                egui::CornerRadius::same(R_LG),
                POPUP_HEADER,
                Stroke::NONE,
                StrokeKind::Inside,
            );
            p.line_segment(
                [
                    Pos2::new(panel.left(), header_rect.bottom()),
                    Pos2::new(panel.right(), header_rect.bottom()),
                ],
                Stroke::new(2.0, Color32::from_rgb(0xd7, 0xdf, 0xe2)),
            );
            paint::popup_header_deco(&p, header_rect);
            paint::popup_body_deco(
                &p,
                Rect::from_min_max(Pos2::new(panel.left(), header_rect.bottom()), panel.max),
            );
            // 标题（居中，双重绘制加粗）+ 黄色短线
            for dx in [0.0_f32, 0.7] {
                p.text(
                    Pos2::new(header_rect.center().x + dx, header_rect.center().y - 4.0),
                    Align2::CENTER_CENTER,
                    spec.title,
                    font(F_TITLE),
                    NAVY,
                );
            }
            p.line_segment(
                [
                    Pos2::new(header_rect.center().x - 32.0, header_rect.center().y + 20.0),
                    Pos2::new(header_rect.center().x + 32.0, header_rect.center().y + 20.0),
                ],
                Stroke::new(3.0, alpha(YELLOW_LINE, 0.94)),
            );

            // 关闭叉（无外框，44px 热区）
            let close_rect = Rect::from_min_size(
                Pos2::new(panel.right() - 56.0, header_rect.top() + (header_h - 44.0) * 0.5),
                Vec2::splat(44.0),
            );
            let close_resp = ui
                .interact(close_rect, Id::new(spec.id).with("close"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let c = close_rect.center();
            let col = if close_resp.hovered() {
                Color32::from_rgb(0x16, 0x8d, 0xc3)
            } else {
                INK
            };
            let s = 11.0;
            ui.painter().line_segment(
                [c + Vec2::new(-s, -s), c + Vec2::new(s, s)],
                Stroke::new(2.4, col),
            );
            ui.painter().line_segment(
                [c + Vec2::new(s, -s), c + Vec2::new(-s, s)],
                Stroke::new(2.4, col),
            );
            if close_resp.clicked() {
                closed = true;
            }

            // 内容区（独立滚动）
            let body_rect = Rect::from_min_max(
                Pos2::new(panel.left() + 22.0, header_rect.bottom() + 16.0),
                Pos2::new(panel.right() - 22.0, panel.bottom() - footer_h - 8.0),
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(body_rect)
                    .layout(Layout::top_down(Align::LEFT)),
                |ui| {
                    ui.set_max_width(body_rect.width());
                    ScrollArea::vertical()
                        .id_salt(Id::new(spec.id).with("scroll"))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(body_rect.width() - 12.0);
                            body(ui);
                        });
                },
            );

            // footer
            let footer_rect = Rect::from_min_max(
                Pos2::new(panel.left(), panel.bottom() - footer_h),
                panel.max,
            );
            ui.painter().line_segment(
                [
                    Pos2::new(footer_rect.left(), footer_rect.top()),
                    Pos2::new(footer_rect.right(), footer_rect.top()),
                ],
                Stroke::new(1.0, Color32::from_rgb(0xd2, 0xdc, 0xe1)),
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(footer_rect.shrink2(Vec2::new(22.0, 11.0)))
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| {
                    ui.set_max_width(footer_rect.width() - 44.0);
                    footer(ui);
                },
            );
        });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        closed = true;
    }

    (
        if closed {
            ModalResult::Closed
        } else {
            ModalResult::Open
        },
        panel,
    )
}

// ---------------------------------------------------------------- 图标与指示器

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Stop,
    Refresh,
    Search,
    Copy,
    Trash,
    Folder,
    Plus,
    Check,
    Close,
    Download,
    Info,
    Sparkle,
}

/// 线描功能图标（与底栏浮雕图标区分：这里用于按钮内的小尺寸动作）。
pub fn glyph(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.5 * 0.86;
    let st = Stroke::new(1.8, color);
    match icon {
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + Vec2::new(-s * 0.55, -s * 0.85),
                    c + Vec2::new(s * 0.85, 0.0),
                    c + Vec2::new(-s * 0.55, s * 0.85),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Stop => {
            painter.rect(
                Rect::from_center_size(c, Vec2::splat(s * 1.4)),
                egui::CornerRadius::same(2),
                color,
                Stroke::NONE,
                StrokeKind::Inside,
            );
        }
        Icon::Refresh => {
            let pts: Vec<Pos2> = (0..=22)
                .map(|i| {
                    let a = -0.6 * std::f32::consts::PI + 1.55 * std::f32::consts::PI * (i as f32 / 22.0);
                    c + Vec2::new(a.cos(), a.sin()) * (s * 0.78)
                })
                .collect();
            painter.add(egui::Shape::line(pts, st));
            let tip = c + Vec2::new(0.62, -0.79) * (s * 0.78);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    tip + Vec2::new(-s * 0.16, -s * 0.12),
                    tip + Vec2::new(s * 0.30, -s * 0.02),
                    tip + Vec2::new(s * 0.02, s * 0.30),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Search => {
            painter.circle_stroke(c + Vec2::new(-s * 0.12, -s * 0.12), s * 0.62, st);
            painter.line_segment(
                [c + Vec2::new(s * 0.36, s * 0.36), c + Vec2::new(s * 0.82, s * 0.82)],
                Stroke::new(2.0, color),
            );
        }
        Icon::Copy => {
            let back = Rect::from_center_size(
                c + Vec2::new(-s * 0.24, -s * 0.24),
                Vec2::splat(s * 1.0),
            );
            painter.rect_stroke(back, egui::CornerRadius::same(2), st, StrokeKind::Middle);
            let front = Rect::from_center_size(
                c + Vec2::new(s * 0.26, s * 0.26),
                Vec2::splat(s * 1.0),
            );
            painter.rect(
                front,
                egui::CornerRadius::same(2),
                PAPER,
                st,
                StrokeKind::Middle,
            );
        }
        Icon::Trash => {
            let body = Rect::from_center_size(c + Vec2::new(0.0, s * 0.16), Vec2::new(s * 0.98, s * 1.15));
            painter.rect_stroke(body, egui::CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment(
                [
                    c + Vec2::new(-s * 0.85, -s * 0.52),
                    c + Vec2::new(s * 0.85, -s * 0.52),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-s * 0.28, -s * 0.85),
                    c + Vec2::new(s * 0.28, -s * 0.85),
                ],
                st,
            );
        }
        Icon::Folder => {
            let body = Rect::from_center_size(c + Vec2::new(0.0, s * 0.12), Vec2::new(s * 1.5, s * 1.0));
            painter.rect(body, egui::CornerRadius::same(2), alpha(color, 0.10), st, StrokeKind::Middle);
            painter.line_segment(
                [
                    body.left_top() + Vec2::new(0.0, -s * 0.22),
                    body.left_top() + Vec2::new(s * 0.55, -s * 0.22),
                ],
                st,
            );
        }
        Icon::Plus => {
            painter.line_segment(
                [c + Vec2::new(-s * 0.8, 0.0), c + Vec2::new(s * 0.8, 0.0)],
                Stroke::new(2.2, color),
            );
            painter.line_segment(
                [c + Vec2::new(0.0, -s * 0.8), c + Vec2::new(0.0, s * 0.8)],
                Stroke::new(2.2, color),
            );
        }
        Icon::Check => {
            painter.line_segment(
                [c + Vec2::new(-s * 0.75, 0.05), c + Vec2::new(-s * 0.15, s * 0.6)],
                Stroke::new(2.4, color),
            );
            painter.line_segment(
                [c + Vec2::new(-s * 0.15, s * 0.6), c + Vec2::new(s * 0.8, -s * 0.6)],
                Stroke::new(2.4, color),
            );
        }
        Icon::Close => {
            painter.line_segment(
                [c + Vec2::new(-s * 0.7, -s * 0.7), c + Vec2::new(s * 0.7, s * 0.7)],
                Stroke::new(2.2, color),
            );
            painter.line_segment(
                [c + Vec2::new(s * 0.7, -s * 0.7), c + Vec2::new(-s * 0.7, s * 0.7)],
                Stroke::new(2.2, color),
            );
        }
        Icon::Download => {
            painter.line_segment(
                [c + Vec2::new(0.0, -s * 0.85), c + Vec2::new(0.0, s * 0.15)],
                Stroke::new(2.2, color),
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + Vec2::new(-s * 0.45, s * 0.02),
                    c + Vec2::new(s * 0.45, s * 0.02),
                    c + Vec2::new(0.0, s * 0.5),
                ],
                color,
                Stroke::NONE,
            ));
            painter.line_segment(
                [
                    c + Vec2::new(-s * 0.75, s * 0.7),
                    c + Vec2::new(-s * 0.75, s * 0.9),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(s * 0.75, s * 0.7),
                    c + Vec2::new(s * 0.75, s * 0.9),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-s * 0.75, s * 0.9),
                    c + Vec2::new(s * 0.75, s * 0.9),
                ],
                st,
            );
        }
        Icon::Info => {
            painter.circle_stroke(c, s * 0.86, st);
            painter.line_segment(
                [c + Vec2::new(0.0, -s * 0.1), c + Vec2::new(0.0, s * 0.5)],
                Stroke::new(2.0, color),
            );
            painter.circle_filled(c + Vec2::new(0.0, -s * 0.45), 1.6, color);
        }
        Icon::Sparkle => {
            for (dx, dy, k) in [(0.0, 0.0, 1.0), (0.7, -0.6, 0.5), (-0.6, 0.55, 0.42)] {
                let p = c + Vec2::new(dx, dy) * s;
                let r = s * 0.5 * k;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        p + Vec2::new(0.0, -r),
                        p + Vec2::new(r * 0.35, 0.0),
                        p + Vec2::new(0.0, r),
                        p + Vec2::new(-r * 0.35, 0.0),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
    }
}

fn spinner_at(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let t = painter.ctx().input(|i| i.time) as f32;
    let start = t * 5.2;
    let pts: Vec<Pos2> = (0..=16)
        .map(|i| {
            let a = start + 1.6 * std::f32::consts::PI * (i as f32 / 16.0);
            center + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(2.2, color)));
}

/// 旋转指示器（异步任务进行中）。
pub fn spinner(ui: &mut Ui, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    spinner_at(ui.painter(), rect.center(), size * 0.36, color);
    ui.ctx().request_repaint();
}

/// 纯图标按钮（工具栏动作）。
pub fn icon_button(ui: &mut Ui, icon: Icon, kind: BtnKind, size: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let t = if reduce_motion() {
        if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }
    } else {
        ui.ctx()
            .animate_bool_with_time(resp.id.with("press"), resp.is_pointer_button_down_on(), 0.167)
    };
    let shaped = Rect::from_center_size(
        rect.center() + Vec2::new(0.0, if resp.hovered() { -1.0 } else { 0.0 }),
        Vec2::splat((size - 8.0) * (1.0 - 0.05 * t)),
    );
    let fill = fill_for(kind, true);
    match kind {
        BtnKind::Ghost => {
            if resp.hovered() {
                paint::fill_shape(
                    ui.painter(),
                    paint::sheared_points(shaped.size(), 4.0, 10.0, shaped.center()),
                    alpha(CYAN, 0.18),
                );
            }
        }
        _ => {
            paint::skew_panel(ui.painter(), shaped, 10.0, 4.0, fill);
        }
    }
    glyph(
        ui.painter(),
        Rect::from_center_size(shaped.center(), Vec2::splat(size * 0.66)),
        icon,
        INK,
    );
    resp.clicked()
}

/// 账户头像：按名称散列取固定色板，首字/首字母正立。
pub fn avatar(ui: &mut Ui, name: &str, size: f32) -> Rect {
    avatar_with(ui, name, size, None)
}

/// 带皮肤头像的版本：`face` 为 Some 时画皮肤头部，否则回落为字母头像。
pub fn avatar_with(ui: &mut Ui, name: &str, size: f32, face: Option<&TextureHandle>) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_avatar(ui.painter(), rect, name, face);
    rect
}

/// 账户胶囊：头像 + 名称 + 下拉指示（顶栏入口）。
pub fn account_chip(ui: &mut Ui, name: &str, kind: &str, face: Option<&TextureHandle>) -> bool {
    let label_w = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font(F_SMALL + 0.5), INK)
        .size()
        .x
        .min(150.0);
    let size = Vec2::new(label_w + 96.0, 44.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect(
        rect,
        egui::CornerRadius::same(22),
        if resp.hovered() {
            Color32::from_rgb(0xe8, 0xf6, 0xfd)
        } else {
            BTN_PALE
        },
        Stroke::new(1.0, if resp.hovered() { CYAN } else { FIELD_BORDER }),
        StrokeKind::Inside,
    );
    let av = Rect::from_min_size(
        Pos2::new(rect.left() + 5.0, rect.top() + 5.0),
        Vec2::splat(34.0),
    );
    // 头像（复用 avatar 的绘制逻辑，但这里使用已分配矩形）
    paint_avatar(p, av, name, face);
    p.text(
        Pos2::new(av.right() + 9.0, rect.center().y - 6.0),
        Align2::LEFT_CENTER,
        &fit_text(ui, name, F_SMALL + 0.5, 150.0),
        font(F_SMALL + 0.5),
        INK,
    );
    p.text(
        Pos2::new(av.right() + 9.0, rect.center().y + 9.0),
        Align2::LEFT_CENTER,
        kind,
        font(F_CAPTION),
        MUTED_SOFT,
    );
    let c = Pos2::new(rect.right() - 15.0, rect.center().y);
    let col = MUTED;
    p.line_segment(
        [c + Vec2::new(-4.5, -1.8), c + Vec2::new(0.0, 2.6)],
        Stroke::new(1.8, col),
    );
    p.line_segment(
        [c + Vec2::new(0.0, 2.6), c + Vec2::new(4.5, -1.8)],
        Stroke::new(1.8, col),
    );
    resp.clicked()
}

fn paint_avatar(p: &egui::Painter, rect: Rect, name: &str, face: Option<&TextureHandle>) {
    if let Some(tex) = face {
        // 圆角矩形 + 皮肤头部贴图。
        // 注意：带纹理的 RectShape 不能在自身带 stroke —— epaint 会往带纹理的 mesh 里
        // 追加描边顶点并触发 debug 断言（tessellate_rect → stroke_closed）。描边单独画。
        let radius = egui::CornerRadius::same((rect.width() * 0.24) as u8);
        let shape = egui::epaint::RectShape::new(
            rect,
            radius,
            Color32::WHITE,
            Stroke::NONE,
            StrokeKind::Inside,
        )
        .with_texture(
            tex.id(),
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
        );
        p.add(egui::Shape::Rect(shape));
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, alpha(NAVY, 0.18)),
            StrokeKind::Inside,
        );
        return;
    }
    let palette = [
        (Color32::from_rgb(0xa2, 0xef, 0xff), Color32::from_rgb(0x36, 0xb7, 0xed)),
        (Color32::from_rgb(0x9f, 0xd9, 0xf2), Color32::from_rgb(0x46, 0x7a, 0x99)),
        (Color32::from_rgb(0xc7, 0xe7, 0xfa), Color32::from_rgb(0x5a, 0xa9, 0xdd)),
        (Color32::from_rgb(0xff, 0xe9, 0x92), Color32::from_rgb(0xff, 0xc8, 0x2e)),
    ];
    let h = name.bytes().fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    let (top, bottom) = palette[(h as usize) % palette.len()];
    p.rect(
        rect,
        egui::CornerRadius::same((rect.width() * 0.28) as u8),
        bottom,
        Stroke::new(1.0, alpha(NAVY, 0.18)),
        StrokeKind::Inside,
    );
    p.rect_filled(
        Rect::from_min_size(rect.min + Vec2::splat(1.0), Vec2::new(rect.width() - 2.0, rect.height() * 0.46)),
        egui::CornerRadius::same((rect.width() * 0.26) as u8),
        top,
    );
    let initial = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_owned());
    p.text(
        rect.center() + Vec2::new(0.0, 1.0),
        Align2::CENTER_CENTER,
        &initial,
        font(rect.width() * 0.46),
        Color32::WHITE,
    );
}

/// 筛选 chip（多选/标签式筛选）。
pub fn chip(ui: &mut Ui, text: &str, selected: bool) -> bool {
    let tw = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font(F_SMALL), INK)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(tw + 26.0, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let fill = if selected {
        CYAN
    } else if resp.hovered() {
        Color32::from_rgb(0xe8, 0xf6, 0xfd)
    } else {
        CHIP_BG
    };
    p.rect(
        rect,
        egui::CornerRadius::same(14),
        fill,
        Stroke::new(1.0, if selected { alpha(ICON_BLUE, 0.5) } else { LINE_SOFT }),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font(F_SMALL),
        if selected { NAVY } else { MUTED },
    );
    resp.clicked()
}

/// 分段控件（排序/视图等 2–4 项互斥）。`salt` 用于区分同页多个分段控件。
pub fn segmented(
    ui: &mut Ui,
    salt: &str,
    labels: &[&str],
    current: &mut usize,
    total_w: f32,
) -> bool {
    let h = 30.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, h), Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        egui::CornerRadius::same(15),
        CHIP_BG,
        Stroke::new(1.0, LINE_SOFT),
        StrokeKind::Inside,
    );
    let seg_w = rect.width() / labels.len().max(1) as f32;
    let mut changed = false;
    for (i, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(rect.left() + seg_w * i as f32, rect.top()),
            Vec2::new(seg_w, rect.height()),
        );
        let resp = ui
            .interact(seg, Id::new(("ba_seg", ui.id(), salt, i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if *current == i {
            p.rect(
                seg.shrink(2.0),
                egui::CornerRadius::same(13),
                CYAN,
                Stroke::NONE,
                StrokeKind::Inside,
            );
        }
        p.text(
            seg.center(),
            Align2::CENTER_CENTER,
            label,
            font(F_SMALL),
            if *current == i { NAVY } else { MUTED },
        );
        if resp.clicked() && *current != i {
            *current = i;
            changed = true;
        }
    }
    changed
}

/// 选择卡（带说明的模式选择，`.ba-check--card` 的按钮化用法）。
pub struct ChoiceCard<'a> {
    pub icon: Icon,
    pub title: &'a str,
    pub subtitle: &'a str,
}

/// 一排选择卡：图标 + 标题 + 说明，选中态为浅蓝底 + 左侧青边。
pub fn choice_cards(
    ui: &mut Ui,
    salt: &str,
    cards: &[ChoiceCard<'_>],
    current: &mut usize,
) -> bool {
    let gap = 10.0;
    let total = ui.available_width();
    let w = ((total - gap * (cards.len().saturating_sub(1) as f32)) / cards.len().max(1) as f32)
        .max(120.0);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, card) in cards.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 64.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let selected = *current == i;
            let p = ui.painter();
            let fill = if selected {
                Color32::from_rgb(0xea, 0xf7, 0xff)
            } else if resp.hovered() {
                ROW_HOVER
            } else {
                PAPER
            };
            p.rect(
                rect,
                egui::CornerRadius::same(R_MD),
                fill,
                Stroke::new(1.0, if selected { CYAN } else { LINE_SOFT }),
                StrokeKind::Inside,
            );
            if selected {
                p.rect_filled(
                    Rect::from_min_size(
                        rect.left_top() + Vec2::new(0.0, 6.0),
                        Vec2::new(3.0, rect.height() - 12.0),
                    ),
                    egui::CornerRadius::same(2),
                    CYAN,
                );
            }
            let icon_rect = Rect::from_min_size(
                rect.left_top() + Vec2::new(12.0, 14.0),
                Vec2::splat(22.0),
            );
            glyph(p, icon_rect, card.icon, if selected { NAVY } else { ICON_BLUE });
            p.text(
                Pos2::new(icon_rect.right() + 10.0, rect.top() + 22.0),
                Align2::LEFT_CENTER,
                card.title,
                font(F_SMALL + 1.5),
                if selected { NAVY } else { INK },
            );
            p.text(
                Pos2::new(icon_rect.right() + 10.0, rect.top() + 42.0),
                Align2::LEFT_CENTER,
                fit_text(ui, card.subtitle, F_CAPTION, w - 44.0),
                font(F_CAPTION),
                MUTED_SOFT,
            );
            if resp.clicked() && !selected {
                *current = i;
                changed = true;
            }
        }
    });
    let _ = salt;
    changed
}

/// 小统计块（数值 + 说明），用于入口卡的摘要行。
pub fn stat(ui: &mut Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        galley(ui, value, 15.0, NAVY, true, 200.0);
        galley(ui, label, F_CAPTION, MUTED_SOFT, false, 200.0);
    });
}

/// 运行中的脉冲点（呼吸圆点）。
pub fn pulse_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    let t = if reduce_motion() {
        0.5
    } else {
        let time = ui.input(|i| i.time);
        (time * std::f64::consts::TAU / 1.6).sin() as f32 * 0.5 + 0.5
    };
    let c = rect.center();
    ui.painter()
        .circle_filled(c, 5.0, alpha(color, 0.22 + 0.18 * t));
    ui.painter().circle_filled(c, 3.0, color);
    if !reduce_motion() {
        ui.ctx().request_repaint();
    }
}

// ---------------------------------------------------------------- 底部导航图标

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavIcon {
    Home,
    Download,
    Instance,
    Settings,
}

/// 原创 BA 风格矢量图标：白面 + 藏青细描边 + 青蓝亮面。
pub fn nav_icon(painter: &egui::Painter, rect: Rect, kind: NavIcon, active: bool) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.5 * 0.82;
    let edge = if active { NAVY } else { ICON_BLUE };
    let face = Color32::WHITE;
    let shine = if active { CYAN } else { alpha(CYAN, 0.55) };
    let st = Stroke::new(1.6, edge);

    match kind {
        NavIcon::Home => {
            // 概览：屋顶青蓝亮面 + 白色屋身 + 门
            let roof = vec![
                c + Vec2::new(0.0, -s * 0.95),
                c + Vec2::new(s * 0.95, -s * 0.18),
                c + Vec2::new(-s * 0.95, -s * 0.18),
            ];
            painter.add(egui::Shape::convex_polygon(roof, shine, st));
            let body = Rect::from_min_max(
                c + Vec2::new(-s * 0.72, -s * 0.20),
                c + Vec2::new(s * 0.72, s * 0.92),
            );
            painter.rect(body, egui::CornerRadius::same(2), face, st, StrokeKind::Middle);
            let door = Rect::from_min_size(
                Pos2::new(c.x - s * 0.20, body.bottom() - s * 0.46),
                Vec2::new(s * 0.40, s * 0.46),
            );
            painter.rect_filled(door, egui::CornerRadius::same(1), alpha(CYAN, 0.85));
        }
        NavIcon::Download => {
            // 托盘 + 下箭头
            let tray = Rect::from_min_max(
                c + Vec2::new(-s * 0.9, s * 0.30),
                c + Vec2::new(s * 0.9, s * 0.86),
            );
            painter.rect(tray, egui::CornerRadius::same(3), face, st, StrokeKind::Middle);
            painter.rect_filled(
                Rect::from_min_max(tray.left_top() + Vec2::new(2.0, 2.0), Pos2::new(tray.right() - 2.0, tray.top() + 4.0)),
                egui::CornerRadius::same(2),
                shine,
            );
            painter.line_segment(
                [c + Vec2::new(0.0, -s * 0.95), c + Vec2::new(0.0, s * 0.12)],
                Stroke::new(2.2, edge),
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + Vec2::new(-s * 0.45, s * 0.03),
                    c + Vec2::new(s * 0.45, s * 0.03),
                    c + Vec2::new(0.0, s * 0.52),
                ],
                edge,
                Stroke::NONE,
            ));
        }
        NavIcon::Instance => {
            // 堆叠方块：底面白、顶面青
            let top = vec![
                c + Vec2::new(0.0, -s * 0.95),
                c + Vec2::new(s * 0.85, -s * 0.50),
                c + Vec2::new(0.0, -s * 0.05),
                c + Vec2::new(-s * 0.85, -s * 0.50),
            ];
            painter.add(egui::Shape::convex_polygon(top, shine, st));
            let left = vec![
                c + Vec2::new(-s * 0.85, -s * 0.50),
                c + Vec2::new(0.0, -s * 0.05),
                c + Vec2::new(0.0, s * 0.85),
                c + Vec2::new(-s * 0.85, s * 0.40),
            ];
            painter.add(egui::Shape::convex_polygon(left, face, st));
            let right = vec![
                c + Vec2::new(s * 0.85, -s * 0.50),
                c + Vec2::new(0.0, -s * 0.05),
                c + Vec2::new(0.0, s * 0.85),
                c + Vec2::new(s * 0.85, s * 0.40),
            ];
            painter.add(egui::Shape::convex_polygon(
                right,
                alpha(face, 0.88),
                st,
            ));
        }
        NavIcon::Settings => {
            // 三根滑杆
            for (i, dy) in [-0.55_f32, 0.0, 0.55].iter().enumerate() {
                let y = c.y + s * dy;
                painter.line_segment(
                    [
                        Pos2::new(c.x - s * 0.95, y),
                        Pos2::new(c.x + s * 0.95, y),
                    ],
                    Stroke::new(2.0, edge),
                );
                let x = c.x + s * [-0.35, 0.35, -0.05][i];
                painter.circle_filled(Pos2::new(x, y), s * 0.30, face);
                painter.circle_stroke(Pos2::new(x, y), s * 0.30, Stroke::new(1.6, edge));
            }
        }
    }
}

// ---------------------------------------------------------------- 其它

pub fn icon_label(ui: &mut Ui, icon: &str, text: &str, color: Color32) {
    ui.horizontal(|ui| {
        galley(ui, icon, F_BODY, color, false, f32::INFINITY);
        galley(ui, text, F_BODY, color, false, f32::INFINITY);
    });
}

pub fn clickable_text(ui: &mut Ui, text: &str, color: Color32) -> bool {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font(F_SMALL), color);
    let (rect, resp) = ui.allocate_exact_size(g.size() + Vec2::new(4.0, 4.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let c = if resp.hovered() {
        Color32::from_rgb(0x08, 0x7c, 0xae)
    } else {
        color
    };
    ui.painter().galley(rect.left_top(), g, c);
    resp.clicked()
}

/// 让 WidgetText 与主题一致（供 egui 内建控件使用）。
pub fn rich(text: &str) -> WidgetText {
    WidgetText::from(RichText::new(text).color(INK).font(FontId::proportional(F_BODY)))
}
