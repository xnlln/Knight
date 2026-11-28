use egui::{self, Color32, CornerRadius, Frame, Mesh, Pos2, Rect, Response, RichText, Stroke, Ui};
use std::sync::Arc;

pub(crate) const TEXT: Color32 = Color32::from_rgb(238, 243, 250);
pub(crate) const MUTED: Color32 = Color32::from_rgb(163, 181, 201);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(164, 216, 255);
pub(crate) const RULE: Color32 = Color32::from_rgba_premultiplied(28, 28, 28, 28);

const EMPHASIS: &str = "Inter Semibold";

pub(crate) fn emphasis(text: impl Into<String>) -> RichText {
    RichText::new(text).family(egui::FontFamily::Name(EMPHASIS.into()))
}

pub(crate) fn theme(ctx: &egui::Context) -> egui::TextureHandle {
    let mut fonts = egui::FontDefinitions::default();
    let regular = "Inter".to_owned();
    for (name, data) in [
        (
            regular.clone(),
            include_bytes!("../fonts/Inter-Regular.ttf").as_slice(),
        ),
        (
            EMPHASIS.to_owned(),
            include_bytes!("../fonts/Inter-SemiBold.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name, Arc::new(egui::FontData::from_static(data)));
    }
    let body = fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default();
    body.insert(0, regular);
    let mut semibold = body.clone();
    semibold.insert(0, EMPHASIS.to_owned());
    fonts
        .families
        .insert(egui::FontFamily::Name(EMPHASIS.into()), semibold);
    ctx.set_fonts(fonts);
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(19.0, egui::FontFamily::Name(EMPHASIS.into())),
    );
    let v = &mut style.visuals;
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = Color32::from_rgb(27, 40, 57);
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(78, 101, 126));
    v.window_corner_radius = CornerRadius::same(17);
    v.extreme_bg_color = Color32::from_rgba_unmultiplied(9, 16, 27, 170);
    v.faint_bg_color = Color32::from_white_alpha(9);
    v.override_text_color = None;
    v.selection.bg_fill = Color32::from_rgb(54, 88, 125);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.hyperlink_color = ACCENT;
    for (widget, fill, border, ink) in [
        (&mut v.widgets.noninteractive, 10, 28, MUTED),
        (&mut v.widgets.inactive, 15, 34, TEXT),
        (&mut v.widgets.hovered, 34, 74, Color32::WHITE),
        (&mut v.widgets.active, 49, 100, Color32::WHITE),
        (&mut v.widgets.open, 28, 54, TEXT),
    ] {
        widget.bg_fill = Color32::from_white_alpha(fill);
        widget.weak_bg_fill = widget.bg_fill;
        widget.bg_stroke = Stroke::new(1.0, Color32::from_white_alpha(border));
        widget.fg_stroke = Stroke::new(1.1, ink);
        widget.corner_radius = CornerRadius::same(10);
        widget.expansion = 0.0;
    }
    style.spacing.item_spacing = egui::vec2(9.0, 9.0);
    style.spacing.button_padding = egui::vec2(11.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.slider_width = 135.0;
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_style_of(egui::Theme::Dark, style);
    backdrop(ctx)
}

fn backdrop(ctx: &egui::Context) -> egui::TextureHandle {
    // Cache the light pattern and let the GPU scale it when the window resizes.
    const SIZE: usize = 96;
    let pixels = (0..SIZE * SIZE)
        .map(|index| {
            let x = (index % SIZE) as f32 / (SIZE - 1) as f32;
            let y = (index / SIZE) as f32 / (SIZE - 1) as f32;
            let wash = |cx: f32, cy: f32, w: f32, h: f32| {
                let dx = (x - cx) / w;
                let dy = (y - cy) / h;
                (-(dx * dx + dy * dy)).exp()
            };
            let slate = wash(0.74, 0.14, 0.65, 0.51);
            let blue = wash(0.97, 0.62, 0.36, 0.47);
            let warm = wash(0.22, 0.84, 0.48, 0.36);
            Color32::from_rgb(
                (11.0 + 21.0 * slate + 3.0 * blue + 9.0 * warm) as u8,
                (17.0 + 28.0 * slate + 24.0 * blue + 7.0 * warm) as u8,
                (26.0 + 42.0 * slate + 42.0 * blue + 3.0 * warm) as u8,
            )
        })
        .collect();
    ctx.load_texture(
        "glass-backdrop",
        egui::ColorImage::new([SIZE, SIZE], pixels),
        egui::TextureOptions::LINEAR,
    )
}

pub(crate) fn card<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    surface(ui, 19, 16, 16, content)
}

pub(crate) fn tray<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    surface(ui, 17, 9, 20, content)
}

fn surface<R>(
    ui: &mut Ui,
    radius: u8,
    margin: i8,
    frost: u8,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let width = ui.available_width();
    let response = Frame::new()
        .inner_margin(margin)
        .corner_radius(radius)
        .fill(Color32::from_white_alpha(frost))
        .stroke(Stroke::new(1.0, RULE))
        .shadow(egui::Shadow {
            offset: [0, 7],
            blur: 19,
            spread: 0,
            color: Color32::from_black_alpha(45),
        })
        .show(ui, |ui| {
            ui.set_width((width - 2.0 * (f32::from(margin) + 1.0)).max(0.0));
            content(ui)
        });
    let rect = response.response.rect;
    sheen(ui, rect, f32::from(radius));
    response.inner
}

fn sheen(ui: &Ui, rect: Rect, radius: f32) {
    let width = (rect.width() - radius * 2.0).max(0.0);
    let mut mesh = Mesh::default();
    for (i, alpha) in [0, 64, 27, 0].into_iter().enumerate() {
        let x = rect.left() + radius + width * (i as f32 / 3.0);
        let color = Color32::from_white_alpha(alpha);
        mesh.colored_vertex(Pos2::new(x, rect.top() + 0.4), color);
        mesh.colored_vertex(Pos2::new(x, rect.top() + 1.4), color);
        if i > 0 {
            let a = 2 * (i as u32 - 1);
            mesh.add_triangle(a, a + 2, a + 1);
            mesh.add_triangle(a + 2, a + 3, a + 1);
        }
    }
    ui.painter().add(mesh);
}

pub(crate) fn primary(label: &str) -> egui::Button<'_> {
    egui::Button::new(emphasis(label).color(TEXT))
        .fill(Color32::from_rgba_unmultiplied(92, 151, 217, 67))
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(161, 212, 255, 94),
        ))
        .corner_radius(10)
}

pub(crate) fn toggle(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let caption = ui.fonts_mut(|fonts| {
        fonts.layout_no_wrap(label.to_owned(), egui::FontId::proportional(12.0), TEXT)
    });
    let (rect, mut response) = ui.allocate_exact_size(
        egui::vec2(39.0 + caption.size().x, 25.0),
        egui::Sense::click(),
    );
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *value, label)
    });
    let track = Rect::from_center_size(
        Pos2::new(rect.left() + 15.0, rect.center().y),
        egui::vec2(30.0, 17.0),
    );
    let widgets = ui.style().interact(&response);
    let fill = if *value {
        Color32::from_rgb(63, 111, 157)
    } else {
        widgets.weak_bg_fill
    };
    ui.painter().rect(
        track,
        9.0,
        fill,
        widgets.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let x = if *value {
        track.right() - 9.0
    } else {
        track.left() + 9.0
    };
    ui.painter()
        .circle_filled(Pos2::new(x, track.center().y), 6.0, TEXT);
    ui.painter().galley(
        Pos2::new(rect.left() + 39.0, rect.center().y - caption.size().y / 2.0),
        caption,
        TEXT,
    );
    response
}
