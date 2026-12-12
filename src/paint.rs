//! 自绘几何层：斜面图形、BA 背景（网格/十字/点/几何亮带）、卡片装饰、点击光效。
//!
//! 所有斜角都以「先构造圆角矩形轮廓，再施加剪切变换」实现，文字与命中区域
//! 保持正立；这与 CSS 的 `skewX()` 语义一致，不对整棵控件做变换。

use eframe::egui::{
    self, Color32, Id, LayerId, Mesh, Order, Painter, Pos2, Rect, Shape, Stroke, Vec2,
};

use crate::theme::*;

// ---------------------------------------------------------------- 几何工具

pub fn shear_k(deg: f32) -> f32 {
    -deg.to_radians().tan()
}

/// 圆角矩形轮廓（局部坐标，中心在原点），顺时针，每角 7 段圆弧。
pub fn round_rect_outline(size: Vec2, radius: f32) -> Vec<Pos2> {
    let hw = size.x * 0.5;
    let hh = size.y * 0.5;
    let r = radius.min(hw).min(hh).max(0.0);
    let mut pts = Vec::with_capacity(32);
    if r <= 0.1 {
        return vec![
            Pos2::new(-hw, -hh),
            Pos2::new(hw, -hh),
            Pos2::new(hw, hh),
            Pos2::new(-hw, hh),
        ];
    }
    let corners = [
        (Pos2::new(hw - r, -hh + r), -std::f32::consts::FRAC_PI_2), // 右上
        (Pos2::new(hw - r, hh - r), 0.0),                           // 右下
        (Pos2::new(-hw + r, hh - r), std::f32::consts::FRAC_PI_2),  // 左下
        (Pos2::new(-hw + r, -hh + r), std::f32::consts::PI),        // 左上
    ];
    const SEG: usize = 6;
    for (c, start) in corners {
        for i in 0..=SEG {
            let a = start + std::f32::consts::FRAC_PI_2 * (i as f32 / SEG as f32);
            pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
        }
    }
    pts
}

/// 局部轮廓 → 屏幕坐标（先剪切，再平移到中心）。
pub fn sheared_points(size: Vec2, radius: f32, deg: f32, center: Pos2) -> Vec<Pos2> {
    let k = shear_k(deg);
    round_rect_outline(size, radius)
        .into_iter()
        .map(|p| Pos2::new(center.x + p.x + k * p.y, center.y + p.y))
        .collect()
}

pub fn sheared_poly(local: &[Pos2], deg: f32, center: Pos2) -> Vec<Pos2> {
    let k = shear_k(deg);
    local
        .iter()
        .map(|p| Pos2::new(center.x + p.x + k * p.y, center.y + p.y))
        .collect()
}

pub fn fill_shape(painter: &Painter, points: Vec<Pos2>, fill: Color32) {
    painter.add(Shape::convex_polygon(points, fill, Stroke::NONE));
}

/// 带柔和投影的斜面圆角矩形。`deg` 为斜角角度（正数表示顶部右移）。
pub fn skew_panel(painter: &Painter, rect: Rect, deg: f32, radius: f32, fill: Color32) -> Rect {
    let center = rect.center();
    let size = rect.size();

    // 投影：同一轮廓下移 3px、放大一点，低透明度
    let shadow = sheared_points(size + Vec2::new(2.0, 0.0), radius, deg, center + Vec2::new(0.0, 3.0));
    fill_shape(painter, shadow, alpha(NAVY, 0.16));

    fill_shape(
        painter,
        sheared_points(size, radius, deg, center),
        fill,
    );

    // 斜切外延会超出行矩形，返回实际绘制包围盒供上层布局参考
    Rect::from_center_size(center, size + Vec2::new(size.y.abs() * shear_k(deg).abs(), 0.0))
}

/// 斜面矩形上的高光带（对应 CSS 的 120deg 半透明白色亮带）。
pub fn skew_highlight(painter: &Painter, rect: Rect, deg: f32, radius: f32, strength: f32) {
    if strength <= 0.001 {
        return;
    }
    let size = rect.size();
    let local = vec![
        Pos2::new(size.x * 0.06, -size.y * 0.5),
        Pos2::new(size.x * 0.34, -size.y * 0.5),
        Pos2::new(size.x * 0.16, size.y * 0.5),
        Pos2::new(-size.x * 0.12, size.y * 0.5),
    ];
    let pts = sheared_poly(&local, deg, rect.center());
    fill_shape(painter, pts, Color32::from_white_alpha((38.0 * strength) as u8));
    let _ = radius;
}

/// 斜面矩形描边。
pub fn skew_outline(painter: &Painter, rect: Rect, deg: f32, radius: f32, stroke: Stroke) {
    let pts = sheared_points(rect.size(), radius, deg, rect.center());
    let mut closed = pts;
    if let Some(first) = closed.first().copied() {
        closed.push(first);
    }
    painter.add(Shape::line(closed, stroke));
}

/// 斜面矩形的左侧连续青色边沿 + 左下浅蓝三角（列表卡/入口卡共用）。
pub fn card_edge(painter: &Painter, rect: Rect, deg: f32) -> Rect {
    let h = rect.height();
    let center = rect.center();
    let k = shear_k(deg);
    let hw = rect.width() * 0.5;

    // 连续青边：紧贴左缘、宽度 8px 的斜面窄条
    let edge_w = 8.0_f32;
    let local = vec![
        Pos2::new(-hw, -h * 0.5),
        Pos2::new(-hw + edge_w, -h * 0.5),
        Pos2::new(-hw + edge_w, h * 0.5),
        Pos2::new(-hw, h * 0.5),
    ];
    fill_shape(painter, sheared_poly(&local, deg, center), CYAN);

    // 左下浅蓝三角脚
    let foot_w = 68.0_f32.min(h * 0.42);
    let foot_h = 52.0_f32.min(h * 0.40);
    let local = vec![
        Pos2::new(-hw, h * 0.5),
        Pos2::new(-hw, h * 0.5 - foot_h),
        Pos2::new(-hw + foot_w, h * 0.5),
    ];
    let foot = sheared_poly(&local, deg, center);
    fill_shape(painter, foot, Color32::from_rgb(0xbf, 0xe9, 0xff));

    // 右侧渐淡拼片（Image_AngleBtn_Deco 的近似：三个逐级变淡的斜面三角）
    let deco_w = 150.0_f32.min(rect.width() * 0.45);
    for (i, a) in [0.10_f32, 0.07, 0.04].iter().enumerate() {
        let off = i as f32 * 34.0;
        let local = vec![
            Pos2::new(hw - deco_w + off, -h * 0.5),
            Pos2::new(hw + 26.0 - off * 0.4, -h * 0.5),
            Pos2::new(hw + 26.0 - off * 0.4, h * 0.5),
        ];
        fill_shape(
            painter,
            sheared_poly(&local, deg, center),
            alpha(Color32::WHITE, *a),
        );
    }
    let _ = k;
    rect
}

// ---------------------------------------------------------------- 背景

fn hash01(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2545_f491);
    x ^= x >> 13;
    (x & 0xffff) as f32 / 65535.0
}

fn vgrad(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// 「呼吸」相位：1.25 秒单程、线性往返（TweenAlpha from .2 to .5）。
fn breathe(t: f64, phase: f32) -> f32 {
    let period = 1.25_f64;
    let x = ((t / period) + phase as f64 * 0.5).rem_euclid(2.0);
    let tri = if x <= 1.0 { x } else { 2.0 - x };
    0.2 + 0.3 * tri as f32
}

/// BA 空白天花板：渐变天蓝 + 网格 + 交点十字 + 细点 + 透视网格 + 两层几何亮带。
pub fn background(painter: &Painter, rect: Rect, time: f64, reduce_motion: bool) {
    vgrad(painter, rect, SKY_TOP, SKY_BOTTOM);

    let clip = painter.with_clip_rect(rect);

    // --- 网格 ---
    let cell = 92.0_f32;
    let grid = Stroke::new(1.0, Color32::from_white_alpha(30));
    let grid_strong = Stroke::new(2.0, Color32::from_white_alpha(20));
    let mut x = rect.left();
    let mut ix = 0;
    while x <= rect.right() {
        let st = if ix % 4 == 0 { grid_strong } else { grid };
        clip.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], st);
        x += cell;
        ix += 1;
    }
    let mut y = rect.top();
    let mut iy = 0;
    while y <= rect.bottom() {
        let st = if iy % 4 == 0 { grid_strong } else { grid };
        clip.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], st);
        y += cell;
        iy += 1;
    }

    // --- 交点十字与细点 ---
    let cross = Stroke::new(1.6, Color32::from_white_alpha(95));
    let dot = Color32::from_white_alpha(60);
    let mut gy = rect.top();
    let mut row = 0;
    while gy <= rect.bottom() + cell {
        let mut gx = rect.left();
        let mut col = 0;
        while gx <= rect.right() + cell {
            let h = hash01((row as u32) * 7919 + (col as u32) * 104_729);
            if h > 0.86 {
                let s = 7.0;
                clip.line_segment([Pos2::new(gx - s, gy), Pos2::new(gx + s, gy)], cross);
                clip.line_segment([Pos2::new(gx, gy - s), Pos2::new(gx, gy + s)], cross);
            } else if h < 0.10 {
                clip.circle_filled(Pos2::new(gx + 18.0, gy + 24.0), 1.6, dot);
            }
            gx += cell;
            col += 1;
        }
        gy += cell;
        row += 1;
    }

    // --- 宽斜向亮带 ---
    let band = |ox: f32, w: f32, a: u8| {
        let top = rect.top() - 40.0;
        let pts = vec![
            Pos2::new(rect.left() + ox, rect.bottom()),
            Pos2::new(rect.left() + ox + w * 0.55, top),
            Pos2::new(rect.left() + ox + w, top),
            Pos2::new(rect.left() + ox + w * 0.42, rect.bottom()),
        ];
        clip.add(Shape::convex_polygon(
            pts,
            Color32::from_white_alpha(a),
            Stroke::NONE,
        ));
    };
    band(rect.width() * 0.10, 190.0, 26);
    band(rect.width() * 0.58, 130.0, 18);

    // --- 透视网格（下半部）---
    let horizon = rect.top() + rect.height() * 0.58;
    let vanish = Pos2::new(rect.center().x, horizon);
    let persp = Stroke::new(1.0, Color32::from_white_alpha(22));
    for i in 0..11 {
        let fx = rect.left() + rect.width() * (i as f32 / 10.0);
        clip.line_segment(
            [Pos2::new(fx, rect.bottom()), vanish],
            persp,
        );
    }
    for i in 0..5 {
        let t = i as f32 / 5.0;
        let yy = horizon + (rect.bottom() - horizon) * t * t;
        clip.line_segment(
            [Pos2::new(rect.left(), yy), Pos2::new(rect.right(), yy)],
            persp,
        );
    }

    // --- 两层几何亮层，反相呼吸 ---
    let a1 = if reduce_motion { 0.32 } else { breathe(time, 0.0) };
    let a2 = if reduce_motion { 0.32 } else { breathe(time, 1.0) };

    let polys1: [&[Pos2]; 3] = [
        &[
            Pos2::new(-40.0, -30.0),
            Pos2::new(300.0, -120.0),
            Pos2::new(150.0, 260.0),
            Pos2::new(-60.0, 200.0),
        ],
        &[
            Pos2::new(760.0, -80.0),
            Pos2::new(1180.0, -120.0),
            Pos2::new(900.0, 300.0),
            Pos2::new(680.0, 140.0),
        ],
        &[
            Pos2::new(180.0, 430.0),
            Pos2::new(640.0, 360.0),
            Pos2::new(520.0, 760.0),
            Pos2::new(60.0, 720.0),
        ],
    ];
    let polys2: [&[Pos2]; 3] = [
        &[
            Pos2::new(420.0, -140.0),
            Pos2::new(700.0, -60.0),
            Pos2::new(560.0, 340.0),
            Pos2::new(300.0, 220.0),
        ],
        &[
            Pos2::new(-80.0, 300.0),
            Pos2::new(240.0, 240.0),
            Pos2::new(180.0, 640.0),
            Pos2::new(-60.0, 560.0),
        ],
        &[
            Pos2::new(820.0, 380.0),
            Pos2::new(1140.0, 300.0),
            Pos2::new(1020.0, 780.0),
            Pos2::new(680.0, 700.0),
        ],
    ];

    // 以窗口尺寸为模数平铺，保证不同窗口大小都有结构感
    let scale_x = rect.width() / 1180.0;
    let scale_y = rect.height() / 720.0;
    for (polys, a) in [(polys1, a1), (polys2, a2)] {
        for poly in polys {
            let pts: Vec<Pos2> = poly
                .iter()
                .map(|p| {
                    Pos2::new(
                        rect.left() + p.x * scale_x,
                        rect.top() + p.y * scale_y,
                    )
                })
                .collect();
            clip.add(Shape::convex_polygon(
                pts,
                Color32::from_white_alpha((a * 90.0) as u8),
                Stroke::NONE,
            ));
        }
    }

    // 顶部与底部压暗，保证白卡与文字对比
    vgrad(
        &clip,
        Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + 90.0)),
        Color32::from_white_alpha(24),
        Color32::TRANSPARENT,
    );
}

// ---------------------------------------------------------------- 装饰

/// 顶栏左上角渐淡半透明三角拼片（Common_Top_Menu_Bg 的近似）。
pub fn top_bar_triangles(painter: &Painter, rect: Rect) {
    let h = rect.height();
    let bands = 3;
    for i in 0..bands {
        let w = 170.0 + i as f32 * 46.0;
        let a = 54 - i as u8 * 16;
        let x0 = rect.left();
        let pts = vec![
            Pos2::new(x0, rect.top()),
            Pos2::new(x0 + w, rect.top()),
            Pos2::new(x0 + w * 0.62, rect.bottom()),
            Pos2::new(x0, rect.bottom()),
        ];
        let mut mesh = Mesh::default();
        let c_l = Color32::from_rgba_unmultiplied(0x9d, 0xd8, 0xf2, a);
        let c_r = Color32::from_rgba_unmultiplied(0x9d, 0xd8, 0xf2, 0);
        mesh.colored_vertex(pts[0], c_l);
        mesh.colored_vertex(pts[1], c_r);
        mesh.colored_vertex(pts[2], c_r);
        mesh.colored_vertex(pts[3], c_l);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
    }
    let _ = h;
}

/// 弹窗标题带左侧三角纹理（Popup_Img_Deco_2 的近似）。
pub fn popup_header_deco(painter: &Painter, rect: Rect) {
    for i in 0..3 {
        let w = 120.0 + i as f32 * 34.0;
        let a = 46_u8.saturating_sub(i as u8 * 14);
        let pts = vec![
            Pos2::new(rect.left(), rect.top()),
            Pos2::new(rect.left() + w, rect.top()),
            Pos2::new(rect.left() + w * 0.55, rect.bottom()),
            Pos2::new(rect.left(), rect.bottom()),
        ];
        painter.add(Shape::convex_polygon(
            pts,
            Color32::from_rgba_unmultiplied(0xb9, 0xd7, 0xe2, a),
            Stroke::NONE,
        ));
    }
}

/// 弹窗右下渐淡拼片（Popup_Img_Deco_1 的近似）。
pub fn popup_body_deco(painter: &Painter, rect: Rect) {
    let w = rect.width() * 0.55;
    let h = rect.height() * 0.55;
    for (i, a) in [30_u8, 22, 14].iter().enumerate() {
        let off = i as f32 * 26.0;
        let pts = vec![
            Pos2::new(rect.right(), rect.bottom() - h * 0.7 - off),
            Pos2::new(rect.right(), rect.bottom()),
            Pos2::new(rect.right() - w + off, rect.bottom()),
        ];
        painter.add(Shape::convex_polygon(
            pts,
            Color32::from_rgba_unmultiplied(0x8f, 0xc4, 0xdd, *a),
            Stroke::NONE,
        ));
    }
}

/// 章节标题牌：藏青斜面块 + 左青边（`.ba-section-title`）。
pub fn section_title(painter: &Painter, rect: Rect, deg: f32) {
    let pts = sheared_points(rect.size(), 2.0, deg, rect.center());
    fill_shape(painter, pts, NAVY);
    // 左侧 5px 青色竖边
    let hw = rect.width() * 0.5;
    let hh = rect.height() * 0.5;
    let local = vec![
        Pos2::new(-hw, -hh),
        Pos2::new(-hw + 5.0, -hh),
        Pos2::new(-hw + 5.0, hh),
        Pos2::new(-hw, hh),
    ];
    fill_shape(
        painter,
        sheared_poly(&local, deg, rect.center()),
        CYAN,
    );
}

/// 四个小图案（△ × ＋ ○），只放在侧栏/栏尾的余白处。
pub fn motif_quartet(painter: &Painter, rect: Rect) {
    let c = alpha(Color32::from_rgb(0x86, 0xb4, 0xce), 0.85);
    let y = rect.center().y;
    let s = 4.4;
    let step = 17.0;
    let mut x = rect.left();
    for i in 0..4 {
        let p = Pos2::new(x + i as f32 * step, y);
        match i {
            0 => {
                painter.add(Shape::closed_line(
                    vec![
                        Pos2::new(p.x, p.y - s),
                        Pos2::new(p.x + s, p.y + s * 0.8),
                        Pos2::new(p.x - s, p.y + s * 0.8),
                    ],
                    Stroke::new(1.3, c),
                ));
            }
            1 => {
                painter.line_segment(
                    [Pos2::new(p.x - s, p.y - s), Pos2::new(p.x + s, p.y + s)],
                    Stroke::new(1.3, c),
                );
                painter.line_segment(
                    [Pos2::new(p.x + s, p.y - s), Pos2::new(p.x - s, p.y + s)],
                    Stroke::new(1.3, c),
                );
            }
            2 => {
                painter.line_segment(
                    [Pos2::new(p.x - s, p.y), Pos2::new(p.x + s, p.y)],
                    Stroke::new(1.3, c),
                );
                painter.line_segment(
                    [Pos2::new(p.x, p.y - s), Pos2::new(p.x, p.y + s)],
                    Stroke::new(1.3, c),
                );
            }
            _ => {
                painter.circle_stroke(p, s * 0.95, Stroke::new(1.3, c));
            }
        }
    }
}

// ---------------------------------------------------------------- 点击光效

#[derive(Clone)]
struct Spark {
    pos: Pos2,
    dir: Vec2,
    born: f64,
    life: f64,
    size: f32,
    spin: f32,
}

/// 轻量点击光效：少量青色三角碎片 + 一圈扩散环，2D 近似上游粒子外观。
/// 绘制在前景图层，不参与命中测试，也不会抢焦点。
#[derive(Default, Clone)]
pub struct ClickFx {
    sparks: Vec<Spark>,
    rings: Vec<(Pos2, f64)>,
}

impl ClickFx {
    pub fn spawn(&mut self, pos: Pos2, time: f64) {
        if self.sparks.len() > 220 {
            self.sparks.drain(0..60);
        }
        self.rings.push((pos, time));
        for i in 0..4 {
            let ang = (i as f32) * std::f32::consts::FRAC_PI_2
                + ((time * 37.0) as f32).sin() * 0.6;
            self.sparks.push(Spark {
                pos,
                dir: Vec2::angled(ang) * (26.0 + (i as f32) * 7.0),
                born: time,
                life: 0.30 + (i as f64) * 0.04,
                size: 5.0 + (i as f32) * 1.4,
                spin: ang,
            });
        }
    }

    pub fn is_alive(&self, time: f64) -> bool {
        self.sparks.iter().any(|s| time - s.born < s.life)
            || self.rings.iter().any(|(_, b)| time - b < 0.34)
    }

    /// 只负责绘制：**不能**在持有 `Context::data_mut` 时调用（会重入死锁）。
    pub fn draw(&self, ctx: &egui::Context, time: f64) {
        if self.sparks.is_empty() && self.rings.is_empty() {
            return;
        }
        let layer = LayerId::new(Order::Foreground, Id::new("ba_click_fx"));
        let painter = ctx.layer_painter(layer);

        for (pos, born) in &self.rings {
            let t = ((time - born) / 0.34).clamp(0.0, 1.0) as f32;
            let r = 6.0 + 22.0 * t;
            let a = (1.0 - t) * 0.55;
            painter.circle_stroke(
                *pos,
                r,
                Stroke::new(2.0 * (1.0 - t) + 0.6, alpha(CYAN, a)),
            );
        }
        for s in &self.sparks {
            let t = ((time - s.born) / s.life).clamp(0.0, 1.0) as f32;
            let ease = 1.0 - (1.0 - t).powi(2);
            let p = s.pos + s.dir * ease;
            let a = (1.0 - t) * 0.9;
            let sz = s.size * (1.0 - t * 0.5);
            let ang = s.spin + t * 1.6;
            let pts = vec![
                p + Vec2::angled(ang) * sz,
                p + Vec2::angled(ang + 2.4) * sz * 0.7,
                p + Vec2::angled(ang - 2.4) * sz * 0.7,
            ];
            fill_shape(&painter, pts, alpha(CYAN, a));
        }
    }
}

const FX_KEY: &str = "ba_click_fx_state";

/// 在 `Context` 的临时内存里存取点击光效状态（只在闭包内做数据操作，不做绘制）。
pub fn with_fx<R>(ctx: &egui::Context, f: impl FnOnce(&mut ClickFx) -> R) -> R {
    ctx.data_mut(|d| {
        let fx = d.get_temp_mut_or_default::<ClickFx>(Id::new(FX_KEY));
        f(fx)
    })
}

/// 每帧推进并绘制光效：先把状态取出（脱离 data 锁），绘制后再放回。
/// 返回是否仍有存活粒子（用于请求重绘）。
pub fn tick(ctx: &egui::Context, time: f64) -> bool {
    let mut fx: ClickFx = ctx.data_mut(|d| {
        let stored = d.get_temp_mut_or_default::<ClickFx>(Id::new(FX_KEY));
        let copy = stored.clone();
        stored.sparks.clear();
        stored.rings.clear();
        copy
    });
    fx.prune(time);
    let alive = fx.is_alive(time);
    if alive || !fx.sparks.is_empty() || !fx.rings.is_empty() {
        fx.draw(ctx, time);
    }
    ctx.data_mut(|d| {
        let stored = d.get_temp_mut_or_default::<ClickFx>(Id::new(FX_KEY));
        stored.sparks.extend(fx.sparks);
        stored.rings.extend(fx.rings);
    });
    alive || false
}

impl ClickFx {
    fn prune(&mut self, time: f64) {
        self.sparks.retain(|s| time - s.born < s.life);
        self.rings.retain(|(_, b)| time - b < 0.34);
    }
}

