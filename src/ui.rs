//! What Softcore draws itself: the keys panel, the question before leaving, the note about
//! settings that couldn't be read, and title bars. All of it is egui in the Rivet look (`rivet-look`),
//! painted in memory by `rivet-kit`, the way Rivet Shell paints its panels. The border colours
//! and corner radius come from the same place, so windows match the apps inside them.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Vec2, ViewportId};
use rivet_kit::soft;
use rivet_look::live::{Choice, LiveLook};
use rivet_look::style::Style;
use rivet_look::theme;
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::utils::Transform;

use crate::config::{Action, Config};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    None,
    Keys,
    Quit,
    Errors,
    /// Choosing what to share (see picker.rs).
    Share,
}

/// The size of a picture in the sharing picker.
pub const THUMB: (f32, f32) = (168.0, 100.0);

/// The colours and radius the compositor draws windows with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub active: [u8; 3],
    pub inactive: [u8; 3],
    pub background: [u8; 3],
    pub radius: i32,
    /// In the desktop's Retro style, how windows are cut and stuck down; None in Modern.
    pub ink: Option<Ink>,
}

/// Retro's ink round a window, as the Retro apps and the website draw it: an outline, a hard
/// shadow down and right, and the one Retro corner. Both colours take a little of the accent,
/// so a new wallpaper recolours them with everything else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub line: [u8; 3],
    pub shade: [u8; 3],
    pub radius: i32,
}

impl Ink {
    /// The outline's width and how far the shadow falls, as the Retro apps' windows have them.
    pub const LINE: i32 = 2;
    pub const LIFT: i32 = 6;
}

impl Look {
    /// The corner of a window's border: Retro's when the desktop is Retro.
    pub fn window_radius(&self) -> i32 {
        self.ink.map_or(self.radius, |i| i.radius)
    }
}

pub struct Ui {
    ctx: egui::Context,
    tex: soft::Textures,
    live: LiveLook,
    pub panel: Panel,
    buffer: Option<(MemoryRenderBuffer, (i32, i32))>,
    dirty: bool,
    look: Option<Look>,
    /// Whether the desktop asked for dark when last looked.
    dark: bool,
    /// The desktop's style (Modern or Retro) when last looked.
    style: Style,
    /// The list of a chord's next keys, as last painted.
    chord: Option<(crate::chord::View, MemoryRenderBuffer, (i32, i32))>,
    /// The note shown while a screenshot is chosen, as last painted.
    shot: Option<(crate::shot::View, MemoryRenderBuffer, (i32, i32))>,
    /// The window switcher, as last painted, and the generation it was painted for.
    switcher: Option<(u64, MemoryRenderBuffer, (i32, i32))>,
    /// Counts the times the look changed: a title bar painted in an older one is painted again.
    pub look_count: u64,
}

fn choice(c: &Config) -> Choice {
    Choice { mode: match c.theme {
        // Nothing tells Softcore's own panels what the desktop chose, as a window system
        // tells an app: ask the desktop's settings directly.
        crate::config::Theme::System if rivet_look::palette::prefers_dark() => theme::Mode::Dark,
        crate::config::Theme::System => theme::Mode::Light,
        crate::config::Theme::Light => theme::Mode::Light,
        crate::config::Theme::Dark => theme::Mode::Dark,
    }, accent: c.accent, follow_desktop_colors: c.follow_desktop_colors, text_size: 0.0 }
}

fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

impl Ui {
    pub fn new() -> Ui {
        Ui { ctx: egui::Context::default(), tex: soft::Textures::default(), live: LiveLook::new(), panel: Panel::None, buffer: None, dirty: true, look: None, dark: rivet_look::palette::prefers_dark(), style: rivet_look::style::desktop(), chord: None, shot: None, switcher: None, look_count: 0 }
    }

    pub fn show(&mut self, panel: Panel) {
        if self.panel != panel {
            self.panel = panel;
            self.dirty = true;
        }
    }

    /// Paint the panel again next frame (what it shows changed).
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// The open panel's size, once it has been painted.
    pub fn panel_size(&self) -> Option<(i32, i32)> {
        self.buffer.as_ref().map(|(_, s)| *s)
    }

    /// A picture for a panel to show.
    pub fn texture(&mut self, name: &str, image: egui::ColorImage) -> egui::TextureHandle {
        self.ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
    }

    pub fn settings_changed(&mut self, _c: &Config) {
        self.look_count += 1;
        self.chord = None;
        self.shot = None;
        self.switcher = None;
        self.look = None;
        self.dirty = true;
    }

    /// Whether the desktop's colours changed on disk (a new wallpaper, a palette chosen in
    /// Rivet Shell, light for dark, Modern for Retro). Called when one of the files changes.
    pub fn check_look(&mut self) -> bool {
        let new = LiveLook::new();
        let dark = rivet_look::palette::prefers_dark();
        let style = rivet_look::style::desktop();
        if new.palette() == self.live.palette() && dark == self.dark && style == self.style {
            return false;
        }
        self.live = new;
        self.dark = dark;
        self.style = style;
        self.look_count += 1;
        self.chord = None;
        self.shot = None;
        self.switcher = None;
        self.look = None;
        self.dirty = true;
        true
    }

    fn raw(size: (i32, i32)) -> egui::RawInput {
        let mut raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(size.0 as f32, size.1 as f32))), ..Default::default() };
        if let Some(v) = raw.viewports.get_mut(&ViewportId::ROOT) {
            v.native_pixels_per_point = Some(1.0);
        }
        raw
    }

    /// The window colours now: the Rivet accent for the focused window, the theme's outline
    /// for the rest, unless the settings name colours of their own.
    pub fn look(&mut self, c: &Config) -> Look {
        if let Some(l) = self.look {
            return l;
        }
        let ch = choice(c);
        let ctx = self.ctx.clone();
        let live = &mut self.live;
        let mut out = ctx.run_ui(Self::raw((16, 16)), |ui| live.frame(ui.ctx(), &ch, false));
        self.tex.update(&out.textures_delta);
        out.textures_delta.clear();
        let v = ctx.global_style().visuals.clone();
        let accent = self.live.accent(&ch);
        // Retro's ink as the Retro apps have it (dark on light; on dark a light line over a
        // near-black shadow), with a little of the accent in it.
        let ink = (self.style == Style::Retro).then(|| {
            let mix = rivet_look::palette::mix;
            let (line, shade) = if v.dark_mode { (mix(v.window_stroke.color, accent, 0.25), mix(Color32::BLACK, accent, 0.12)) } else { (mix(rivet_look::ink::INK, accent, 0.18), mix(rivet_look::ink::INK, accent, 0.18)) };
            Ink { line: rgb(line), shade: rgb(shade), radius: c.radius.unwrap_or(theme::r_button() as i32) }
        });
        let look = Look {
            active: c.border_active.unwrap_or(rgb(accent)),
            // In Retro, the windows without the focus are outlined in ink.
            inactive: c.border_inactive.unwrap_or(ink.map_or(rgb(v.widgets.noninteractive.bg_stroke.color), |i| i.line)),
            background: c.background.unwrap_or(rgb(v.extreme_bg_color)),
            radius: c.radius.unwrap_or(theme::r_md() as i32),
            ink,
        };
        self.look = Some(look);
        look
    }

    /// The open panel as a picture and its size, painted again only when it changed.
    pub fn panel_buffer(&mut self, c: &Config, mod_is_alt: bool, screen: (i32, i32), mut picker: Option<&mut crate::picker::Picker>) -> Option<(MemoryRenderBuffer, (i32, i32))> {
        if self.panel == Panel::None {
            self.buffer = None;
            return None;
        }
        let fit = |w: i32, h: i32| (w.min(screen.0 - 40).max(120), h.min(screen.1 - 40).max(80));
        let size = match self.panel {
            Panel::Keys => fit(820, 84 + 28 * key_rows(c).len().div_ceil(2) as i32),
            Panel::Quit => fit(440, 150),
            Panel::Share => {
                let n = picker.as_ref().map_or(1, |p| p.items.len()) as i32;
                let per_row = n.clamp(2, 4);
                fit(40 + per_row * (THUMB.0 as i32 + 28), 150 + ((n + per_row - 1) / per_row) * (THUMB.1 as i32 + 78))
            }
            _ => fit(640, 160 + 24 * c.errors.len().min(12) as i32),
        };
        if !self.dirty
            && let Some((b, s)) = &self.buffer
            && *s == size
        {
            return Some((b.clone(), *s));
        }
        let pixels = self.paint(c, mod_is_alt, size, picker.as_deref_mut());
        let buffer = MemoryRenderBuffer::from_slice(&pixels, Fourcc::Abgr8888, size, 1, Transform::Normal, None);
        self.buffer = Some((buffer.clone(), size));
        self.dirty = false;
        Some((buffer, size))
    }

    /// The list of what can follow a chord's keys, painted again only when it changed.
    pub fn chord_buffer(&mut self, c: &Config, mod_is_alt: bool, screen: (i32, i32), view: &crate::chord::View) -> (MemoryRenderBuffer, (i32, i32)) {
        let size = ((420).min(screen.0 - 40).max(160), (116 + 32 * view.rows.len().max(1) as i32).min(screen.1 - 40).max(80));
        if let Some((v, b, s)) = &self.chord
            && v == view
            && *s == size
        {
            return (b.clone(), *s);
        }
        let pixels = self.paint_with(c, size, |ui| chord(ui, view, mod_is_alt));
        let buffer = MemoryRenderBuffer::from_slice(&pixels, Fourcc::Abgr8888, size, 1, Transform::Normal, None);
        self.chord = Some((view.clone(), buffer.clone(), size));
        (buffer, size)
    }

    /// The keys that finish a screenshot and the size of the area chosen, in one row at the
    /// foot of the screen.
    pub fn shot_buffer(&mut self, c: &Config, screen: (i32, i32), view: &crate::shot::View) -> (MemoryRenderBuffer, (i32, i32)) {
        let wide = 318 + if view.edit { 86 } else { 0 } + if view.size.is_some() { 82 } else { 0 };
        let size = (wide.min(screen.0 - 40).max(160), 66);
        if let Some((v, b, s)) = &self.shot
            && v == view
            && *s == size
        {
            return (b.clone(), *s);
        }
        let pixels = self.paint_with(c, size, |ui| shot(ui, view));
        let buffer = MemoryRenderBuffer::from_slice(&pixels, Fourcc::Abgr8888, size, 1, Transform::Normal, None);
        self.shot = Some((view.clone(), buffer.clone(), size));
        (buffer, size)
    }

    pub fn clear_switcher(&mut self) {
        self.switcher = None;
    }

    /// The window switcher's size, once it has been painted.
    pub fn switcher_size(&self) -> Option<(i32, i32)> {
        self.switcher.as_ref().map(|(_, _, s)| *s)
    }

    /// The window switcher as a picture, painted again only when what it shows changed.
    pub fn switcher_buffer(&mut self, c: &Config, screen: (i32, i32), sw: &mut crate::switcher::Switcher) -> Option<(MemoryRenderBuffer, (i32, i32))> {
        let n = sw.cards.len().max(1) as i32;
        let per = ((screen.0 - 48) / 228).clamp(1, 5);
        let cols = n.min(per);
        let rows = (n + cols - 1) / cols;
        // Heading, the cards, and the line that says to release the key. Too short and that line is cut off.
        let size = ((48 + cols * 228).min(screen.0 - 16).max(200), (148 + rows * 188).min(screen.1 - 16).max(140));
        if let Some((g, b, s)) = &self.switcher
            && *g == sw.stamp
            && *s == size
        {
            return Some((b.clone(), *s));
        }
        let pixels = self.paint_with(c, size, |ui| switcher_panel(ui, sw));
        let buffer = MemoryRenderBuffer::from_slice(&pixels, Fourcc::Abgr8888, size, 1, Transform::Normal, None);
        self.switcher = Some((sw.stamp, buffer.clone(), size));
        Some((buffer, size))
    }

    fn paint(&mut self, c: &Config, mod_is_alt: bool, size: (i32, i32), mut picker: Option<&mut crate::picker::Picker>) -> Vec<u8> {
        let panel = self.panel;
        self.paint_with(c, size, |ui| {
            {
                match panel {
                    Panel::Keys => keys(ui, c, mod_is_alt),
                    Panel::Quit => {
                        ui.heading("Leave Softcore?");
                        ui.add_space(6.0);
                        ui.label("Every open window closes with it.");
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            key_cap(ui, "Enter");
                            ui.label("Leave");
                            ui.add_space(16.0);
                            key_cap(ui, "Esc");
                            ui.label("Stay");
                        });
                    }
                    Panel::Errors => {
                        ui.heading("Some settings couldn't be read");
                        ui.add_space(6.0);
                        for e in c.errors.iter().take(12) {
                            ui.add(egui::Label::new(e).truncate());
                        }
                        ui.add_space(8.0);
                        ui.add(egui::Label::new(RichText::new(crate::config::config_file().display().to_string()).weak()).truncate());
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            key_cap(ui, "Esc");
                            ui.weak("Close");
                        });
                    }
                    Panel::Share => {
                        if let Some(p) = picker.as_deref_mut() {
                            share(ui, p);
                        }
                    }
                    Panel::None => {}
                }
            }
        })
    }

    /// A window's title bar, painted at `view.scale` pixels to the point so it is sharp on the
    /// display it is on.
    pub fn title_buffer(&mut self, c: &Config, view: &crate::titlebar::View) -> MemoryRenderBuffer {
        let ch = choice(c);
        let ctx = self.ctx.clone();
        let live = &mut self.live;
        let s = view.scale.max(1);
        let mut raw = Self::raw(view.size);
        if let Some(v) = raw.viewports.get_mut(&ViewportId::ROOT) {
            v.native_pixels_per_point = Some(s as f32);
        }
        let mut out = ctx.run_ui(raw, |ui| {
            live.frame(ui.ctx(), &ch, false);
            title_bar(ui, c, view);
        });
        self.tex.update(&out.textures_delta);
        out.textures_delta.clear();
        let prims = ctx.tessellate(out.shapes, s as f32);
        let (w, h) = ((view.size.0 * s).max(1) as usize, (view.size.1 * s).max(1) as usize);
        let mut buf = vec![0u8; w * h * 4];
        soft::draw(&mut buf, w, h, soft::Order::Rgba, &prims, &self.tex, s as f32);
        MemoryRenderBuffer::from_slice(&buf, Fourcc::Abgr8888, (w as i32, h as i32), s, Transform::Normal, None)
    }

    /// A panel in the Rivet look, as pixels.
    fn paint_with(&mut self, c: &Config, size: (i32, i32), body: impl FnOnce(&mut egui::Ui)) -> Vec<u8> {
        let ch = choice(c);
        let ctx = self.ctx.clone();
        let live = &mut self.live;
        let mut body = Some(body);
        let mut out = ctx.run_ui(Self::raw(size), |ui| {
            live.frame(ui.ctx(), &ch, false);
            let v = ui.visuals().clone();
            egui::Frame::new().fill(v.window_fill).stroke(v.window_stroke).corner_radius(theme::r_lg()).inner_margin(20.0).show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if let Some(body) = body.take() {
                    body(ui);
                }
            });
        });
        self.tex.update(&out.textures_delta);
        out.textures_delta.clear();
        let prims = ctx.tessellate(out.shapes, 1.0);
        let (w, h) = (size.0 as usize, size.1 as usize);
        let mut buf = vec![0u8; w * h * 4];
        soft::draw(&mut buf, w, h, soft::Order::Rgba, &prims, &self.tex, 1.0);
        buf
    }
}

/// A title bar: the window's name in the middle of the room the buttons leave, and the
/// buttons, each lit as the pointer comes over it (close in the theme's colour for danger).
fn title_bar(ui: &mut egui::Ui, c: &Config, view: &crate::titlebar::View) {
    use crate::titlebar::{Part, buttons};
    let v = ui.visuals().clone();
    let own = |o: Option<[u8; 3]>, d: Color32| o.map_or(d, |c| Color32::from_rgb(c[0], c[1], c[2]));
    let fill = if view.active { own(c.title_bar_active, v.panel_fill) } else { own(c.title_bar_inactive, v.extreme_bg_color) };
    let ink = own(c.title_bar_text, if view.active { v.strong_text_color() } else { v.weak_text_color() });
    let (w, h) = (view.size.0 as f32, view.size.1 as f32);
    let p = ui.painter().clone();
    p.rect_filled(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h)), 0.0, fill);
    let stroke = |c: Color32| egui::Stroke::new(1.4, c);
    for (part, r) in buttons(view.size.0, view.size.1, view.left) {
        let r = Rect::from_min_size(Pos2::new(r.x as f32, r.y as f32), Vec2::new(r.w as f32, r.h as f32));
        let lit = view.hover == Some(part);
        let danger = part == Part::Close;
        if lit {
            p.circle_filled(r.center(), (r.height() * 0.34).max(6.0), if danger { v.error_fg_color } else { v.widgets.hovered.bg_fill });
        }
        let ink = if lit && danger { Color32::WHITE } else { ink };
        let g = (r.height() * 0.13).max(3.5);
        let m = r.center();
        match part {
            Part::Close => {
                p.line_segment([m + Vec2::new(-g, -g), m + Vec2::new(g, g)], stroke(ink));
                p.line_segment([m + Vec2::new(-g, g), m + Vec2::new(g, -g)], stroke(ink));
            }
            // A square, or two on top of each other for one that fills the room already.
            Part::Maximize if view.maximized => {
                let k = g * 0.45;
                p.rect_stroke(Rect::from_center_size(m + Vec2::new(-k, k), Vec2::splat(g * 1.6)), 1.0, stroke(ink), egui::StrokeKind::Middle);
                p.line_segment([m + Vec2::new(-g * 0.35, -g), m + Vec2::new(g, -g)], stroke(ink));
                p.line_segment([m + Vec2::new(g, -g), m + Vec2::new(g, g * 0.35)], stroke(ink));
            }
            Part::Maximize => {
                p.rect_stroke(Rect::from_center_size(m, Vec2::splat(g * 2.0)), 1.0, stroke(ink), egui::StrokeKind::Middle);
            }
            // A window over another, to float; two side by side, to go back into a column.
            Part::Float if view.floating => {
                let r = Rect::from_center_size(m, Vec2::splat(g * 2.0));
                p.rect_stroke(r, 1.0, stroke(ink), egui::StrokeKind::Middle);
                p.line_segment([Pos2::new(m.x, r.top()), Pos2::new(m.x, r.bottom())], stroke(ink));
            }
            Part::Float => {
                p.rect_stroke(Rect::from_center_size(m, Vec2::splat(g * 2.0)), 1.0, stroke(ink), egui::StrokeKind::Middle);
                p.rect_filled(Rect::from_min_size(m + Vec2::new(0.0, -g), Vec2::splat(g)), 1.0, ink);
            }
            Part::Bar => {}
        }
    }
    let room = view.size.0 - 2 * 3 * view.size.1;
    if room > 24 {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let mut job = egui::text::LayoutJob::simple_singleline(view.title.clone(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room as f32 - 16.0);
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let at = Pos2::new((w - galley.size().x) / 2.0, (h - galley.size().y) / 2.0);
        p.galley(at, galley, ink);
    }
}

fn shot(ui: &mut egui::Ui, view: &crate::shot::View) {
    let keys: &[(&str, &str)] = if view.color {
        &[("Click", "Pick this color"), ("Esc", "Cancel")]
    } else if view.for_app {
        &[("Enter", "Share"), ("S", "Display"), ("W", "Window"), ("Esc", "Cancel")]
    } else {
        &[("Enter", "Save"), ("Ctrl+C", "Copy"), ("E", "Edit"), ("Esc", "Cancel")]
    };
    ui.horizontal_centered(|ui| {
        for &(key, what) in keys {
            if key == "E" && !view.edit {
                continue;
            }
            key_cap(ui, key);
            ui.label(what);
            ui.add_space(10.0);
        }
        if let Some((w, h)) = view.size {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.weak(format!("{w} × {h}")));
        }
    });
}

fn key_cap(ui: &mut egui::Ui, text: &str) {
    let v = ui.visuals().clone();
    egui::Frame::new().fill(v.faint_bg_color).stroke(v.widgets.noninteractive.bg_stroke).corner_radius(theme::r_xs()).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
        ui.label(RichText::new(text).strong());
    });
}

/// What can follow a chord's keys: each key and what it does, the picked one marked.
fn chord(ui: &mut egui::Ui, view: &crate::chord::View, mod_is_alt: bool) {
    let modname = if mod_is_alt { "Alt" } else { "Super" };
    ui.heading(view.title.replace("Mod", modname));
    ui.add_space(8.0);
    let v = ui.visuals().clone();
    if view.rows.is_empty() {
        ui.weak("Nothing follows these keys.");
    }
    for (i, (key, label, more)) in view.rows.iter().enumerate() {
        let chosen = i == view.selected;
        let frame = egui::Frame::new().fill(if chosen { v.selection.bg_fill.gamma_multiply(0.35) } else { Color32::TRANSPARENT }).corner_radius(theme::r_sm()).inner_margin(egui::Margin::symmetric(6, 2));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                key_cap(ui, &key.replace("Mod", modname));
                ui.label(label);
                if *more {
                    ui.weak("›");
                }
            });
        });
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        key_cap(ui, if view.vim { "Arrows or J K" } else { "Arrows" });
        ui.weak("Choose");
        ui.add_space(10.0);
        key_cap(ui, "Enter");
        ui.weak("Take");
        ui.add_space(10.0);
        key_cap(ui, "Esc");
        ui.weak("Leave");
    });
}

/// The bindings, in two columns. The nine workspace keys are shown as one line each way.
fn keys(ui: &mut egui::Ui, c: &Config, mod_is_alt: bool) {
    ui.heading("Keys");
    ui.add_space(8.0);
    let modname = if mod_is_alt { "Alt" } else { "Super" };
    let rows: Vec<(String, String)> = key_rows(c).into_iter().map(|(k, l)| (k.replace("Mod", modname), l)).collect();
    let half = rows.len().div_ceil(2);
    ui.columns(2, |cols| {
        for (i, col) in cols.iter_mut().enumerate() {
            let part = if i == 0 { &rows[..half] } else { &rows[half..] };
            for (k, label) in part {
                col.horizontal(|ui| {
                    key_cap(ui, k);
                    ui.label(label);
                });
            }
        }
    });
}

/// The lines of the keys panel: the keys as written, and what they do.
fn key_rows(c: &Config) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    for b in &c.binds {
        // Its own title from the settings, or none at all.
        if let Some(t) = &b.title {
            if !t.is_empty() {
                rows.push((b.shown.clone(), t.clone()));
            }
            continue;
        }
        let digit = b.key.len() == 1 && b.key.chars().all(|ch| ch.is_ascii_digit());
        let mut shown = b.shown.clone();
        let label = match (&b.action, digit) {
            (Action::FocusWorkspace(crate::config::WorkspaceRef::Index(0)), true) => {
                shown = shown.replace('1', "1…9");
                "Workspace by number".to_string()
            }
            (Action::MoveToWorkspace { to: crate::config::WorkspaceRef::Index(0), .. }, true) => {
                shown = shown.replace('1', "1…9");
                "Move to a workspace by number".to_string()
            }
            (Action::FocusWorkspace(_) | Action::MoveToWorkspace { .. }, true) => continue,
            (a, _) => a.label(),
        };
        // Media keys explain themselves.
        if b.key.starts_with("xf86") {
            continue;
        }
        rows.push((shown, label));
    }
    rows
}

/// The window switcher: a card for each window, the chosen one outlined. A letter stands in
/// until the window's picture is ready.
fn switcher_panel(ui: &mut egui::Ui, sw: &mut crate::switcher::Switcher) {
    let heading = if sw.app {
        sw.cards.first().map(|c| if c.app.is_empty() { "This app".to_string() } else { c.app.clone() }).unwrap_or_else(|| "This app".to_string())
    } else {
        "Windows".to_string()
    };
    ui.heading(heading);
    ui.add_space(8.0);
    let v = ui.visuals().clone();
    let mut rects = Vec::new();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        for (i, card) in sw.cards.iter().enumerate() {
            let chosen = i == sw.selected;
            let frame = egui::Frame::new()
                .fill(if chosen { v.selection.bg_fill.gamma_multiply(0.35) } else { v.faint_bg_color })
                .stroke(if chosen { egui::Stroke::new(2.0, v.selection.bg_fill) } else { v.widgets.noninteractive.bg_stroke })
                .corner_radius(theme::r_md())
                .inner_margin(8.0);
            let shown = frame.show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(crate::switcher::THUMB.0);
                    let (area, _) = ui.allocate_exact_size(egui::vec2(crate::switcher::THUMB.0, crate::switcher::THUMB.1), egui::Sense::hover());
                    ui.painter().rect_filled(area, theme::r_sm(), v.extreme_bg_color);
                    if let Some(t) = &card.thumb {
                        let size = t.size_vec2();
                        let k = (area.width() / size.x).min(area.height() / size.y);
                        let fitted = Rect::from_center_size(area.center(), size * k);
                        egui::Image::new(egui::load::SizedTexture::new(t.id(), fitted.size())).paint_at(ui, fitted);
                    } else if let Some(ch) = card.title.chars().next() {
                        ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, ch.to_uppercase().to_string(), egui::TextStyle::Heading.resolve(ui.style()), v.weak_text_color());
                    }
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(&card.title).strong()).truncate());
                    if !card.app.is_empty() && card.app != card.title {
                        ui.add(egui::Label::new(RichText::new(&card.app).weak()).truncate());
                    }
                });
            });
            rects.push(shown.response.rect);
        }
    });
    sw.rects = rects;
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        key_cap(ui, &sw.release_key);
        ui.label(if sw.release_key == "Enter" { "Switch" } else { "Release to switch" });
        ui.add_space(16.0);
        key_cap(ui, "Esc");
        ui.label("Stay");
    });
}

/// The sharing picker: a card for each display and window, the chosen one outlined.
fn share(ui: &mut egui::Ui, p: &mut crate::picker::Picker) {
    ui.heading(if p.app.is_empty() { "Share your screen".to_string() } else { format!("{} wants to share your screen", p.app) });
    ui.add_space(4.0);
    ui.weak("Choose a display or a window. It is shared until the app stops, or you close it.");
    ui.add_space(12.0);
    let v = ui.visuals().clone();
    let mut rects = Vec::new();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        for (i, item) in p.items.iter().enumerate() {
            let chosen = i == p.selected;
            let frame = egui::Frame::new()
                .fill(if chosen { v.selection.bg_fill.gamma_multiply(0.35) } else { v.faint_bg_color })
                .stroke(if chosen { egui::Stroke::new(2.0, v.selection.bg_fill) } else { v.widgets.noninteractive.bg_stroke })
                .corner_radius(theme::r_md())
                .inner_margin(8.0);
            let shown = frame.show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(THUMB.0);
                    let (area, _) = ui.allocate_exact_size(egui::vec2(THUMB.0, THUMB.1), egui::Sense::hover());
                    ui.painter().rect_filled(area, theme::r_sm(), v.extreme_bg_color);
                    if let Some(t) = &item.thumb {
                        // The picture keeps its shape, in the middle of its place.
                        let size = t.size_vec2();
                        let k = (area.width() / size.x).min(area.height() / size.y);
                        let fitted = Rect::from_center_size(area.center(), size * k);
                        egui::Image::new(egui::load::SizedTexture::new(t.id(), fitted.size())).paint_at(ui, fitted);
                    }
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(&item.title).strong()).truncate());
                    ui.add(egui::Label::new(RichText::new(&item.detail).weak()).truncate());
                });
            });
            rects.push(shown.response.rect);
        }
    });
    p.rects = rects;
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        key_cap(ui, "Enter");
        ui.label("Share");
        ui.add_space(16.0);
        key_cap(ui, "Esc");
        ui.label("Cancel");
    });
}
