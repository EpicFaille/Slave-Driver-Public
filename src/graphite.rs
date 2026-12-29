use eframe::egui::*;

pub const BG: Color32 = Color32::from_rgb(36, 36, 39);
pub const PLATE: Color32 = Color32::from_rgb(55, 55, 59);
pub const DEEP: Color32 = Color32::from_rgb(19, 19, 22);
pub const LINE: Color32 = Color32::from_gray(84);
pub const WHITE: Color32 = Color32::from_rgb(250, 247, 239);
pub const MUTED: Color32 = Color32::from_rgb(196, 196, 202);
pub const CYAN: Color32 = Color32::from_rgb(109, 216, 255);
pub const AMBER: Color32 = Color32::from_rgb(255, 196, 91);

pub fn text(value: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(value).size(size).color(color)
}

pub fn grain(ctx: &Context) -> TextureHandle {
    let mut seed = 31227u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 28) as u8
    };
    let mut pixels = Vec::new();
    for _ in 0..128 {
        let line = noise() / 3;
        for _ in 0..128 {
            let v = 27 + line + noise() / 2;
            pixels.push(Color32::from_rgb(v, v, v + 3))
        }
    }
    ctx.load_texture(
        "Graphite",
        ColorImage {
            size: [128, 128],
            pixels,
        },
        TextureOptions::LINEAR_REPEAT,
    )
}
pub fn plate(fill: Color32) -> Frame {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0f32, LINE))
        .corner_radius(9)
        .inner_margin(12)
}
fn cap(ui: &mut Ui, rect: Rect, active: bool, hovered: bool, pressed: bool) -> Rect {
    let p = ui.painter();
    let dark = Color32::from_gray(8);
    p.rect_filled(rect, 10, dark);
    let inset = active || pressed;
    let face = rect
        .shrink2(vec2(2., 2.))
        .translate(vec2(0., if inset { 1. } else { -1. }));
    let edge = if hovered {
        CYAN
    } else if inset {
        LINE
    } else {
        Color32::from_gray(144)
    };
    p.rect_filled(face, 8, edge);
    let r = face.shrink(1.);
    let h = r.height();
    for n in 0..18 {
        let t = n as f32 / 17.;
        let y = r.top() + t * (h - 10.).max(0.);
        let v = if inset {
            18. + t * 19.
        } else {
            93. - t * 40. + if hovered { 12. } else { 0. }
        } as u8;
        p.rect_filled(
            Rect::from_min_max(pos2(r.left(), y), r.max),
            7,
            Color32::from_rgb(v, v, v + 4),
        );
    }
    if active {
        let line = Rect::from_center_size(
            pos2(face.center().x, face.bottom() - 3.),
            vec2(face.width() - 17., 2.5),
        );
        p.rect_filled(
            line.expand(2.),
            4,
            Color32::from_rgba_unmultiplied(49, 175, 255, 50),
        );
        p.rect_filled(line, 2, CYAN);
    }
    face
}
pub fn key(
    ui: &mut Ui,
    title: &str,
    value: Option<(&str, Color32)>,
    active: bool,
    width: f32,
) -> Response {
    let size = vec2(width, if value.is_some() { 78. } else { 34. });
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), title));
    let face = cap(
        ui,
        r,
        active,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );
    let print = |y: f32, s: &str, px: f32, color: Color32| {
        let center = face.center() + vec2(0., y);
        let font = FontId::proportional(px);
        let p = ui.painter_at(face.shrink(2.));
        p.text(
            center + vec2(0., 1.),
            Align2::CENTER_CENTER,
            s,
            font.clone(),
            Color32::BLACK,
        );
        p.text(center, Align2::CENTER_CENTER, s, font, color);
    };
    if let Some((value, tint)) = value {
        print(-16., title, 16., WHITE);
        print(
            11.,
            value,
            if value.len() > 13 { 18. } else { 25. },
            if active { CYAN } else { tint },
        );
    } else {
        print(-1., title, 15., if active { CYAN } else { WHITE })
    }
    response
}
pub fn button(ui: &mut Ui, title: &str, active: bool, width: f32) -> Response {
    key(ui, title, None, active, width)
}
pub fn bytes(n: u64) -> String {
    for (unit, scale) in [
        ("TiB", 1u64 << 40),
        ("GiB", 1 << 30),
        ("MiB", 1 << 20),
        ("KiB", 1 << 10),
    ] {
        if n >= scale {
            return format!("{:.1} {unit}", n as f64 / scale as f64);
        }
    }
    format!("{n} B")
}
pub fn cell(
    ui: &mut Ui,
    title: &str,
    width: f32,
    size: f32,
    color: Color32,
    sense: Sense,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width.max(5.), 24.), sense);
    let mut job = eframe::egui::text::LayoutJob::simple_singleline(
        title.into(),
        FontId::proportional(size),
        color,
    );
    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.fonts(|f| f.layout_job(job));
    let pos = pos2(rect.left(), rect.center().y - galley.size().y / 2.);
    ui.painter_at(rect).galley(pos, galley, color);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, ui.is_enabled(), title));
    response
}
pub fn short(ui: &mut Ui, title: &str, width: f32, size: f32, color: Color32) -> Response {
    cell(ui, title, width, size, color, Sense::hover()).on_hover_text(title)
}
