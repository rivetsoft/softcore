//! The window switcher: a row of the open windows, drawn by Softcore itself.
//!
//! Super+Tab (and Super+Shift+Tab the other way) walks the windows on the workspace in view,
//! most recently focused first. The selection moves while the modifier stays down, and letting
//! it go switches to the window the selection landed on. Ctrl+Tab does the same for the windows
//! of the focused app only, and does nothing when that app has one window, so the app keeps
//! the key. A window given every key keeps both, the same as every other binding.

use smithay::backend::renderer::element::Id;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::input::keyboard::ModifiersState;
use smithay::utils::{Logical, Point};

use crate::capture::{Source, capture};
use crate::config::Mods;
use crate::layout::WinId;
use crate::state::State;

/// Where a card's picture sits, and how big it is drawn.
pub const THUMB: (f32, f32) = (200.0, 118.0);

pub struct Card {
    pub id: WinId,
    pub title: String,
    pub app: String,
    pub thumb: Option<eframe::egui::TextureHandle>,
}

pub struct Switcher {
    pub cards: Vec<Card>,
    pub selected: usize,
    /// App windows only. The set is fixed when it opens.
    pub app: bool,
    /// The key to let go of, as the overlay says it ("Super", "Ctrl", "Enter").
    pub release_key: String,
    /// Modifiers that must stay down. Shift is not one of them: it only picks the direction.
    hold: Mods,
    pub rects: Vec<eframe::egui::Rect>,
    thumbs_wanted: bool,
    /// How many times a preview was asked for. A window may not have drawn yet.
    thumb_tries: u8,
    /// Bumped when what is drawn changes, so the picture is painted again.
    pub stamp: u64,
    pub dim: Id,
}

/// Where the first press lands, and where the next one does. Most recent is 0, so the first
/// press lands on the previous window, and Shift lands on the oldest.
pub fn pick(len: usize, current: Option<usize>, back: bool) -> usize {
    if len == 0 {
        return 0;
    }
    match current {
        None if len == 1 => 0,
        None if back => len - 1,
        None => 1,
        Some(i) => (i as i32 + if back { -1 } else { 1 }).rem_euclid(len as i32) as usize,
    }
}

fn release_key(hold: &Mods, alt_mod: bool) -> String {
    let mut parts = Vec::new();
    if hold.ctrl {
        parts.push("Ctrl");
    }
    if hold.alt || (hold.modkey && alt_mod) {
        parts.push("Alt");
    }
    if hold.logo || (hold.modkey && !alt_mod) {
        parts.push("Super");
    }
    if parts.is_empty() { "Enter".to_string() } else { parts.join("+") }
}

impl Switcher {
    /// Whether the modifier that opened it is still down. None to release: it stays until
    /// Enter or Escape.
    pub fn still_held(&self, mods: &ModifiersState, alt_mod: bool) -> bool {
        let want_alt = self.hold.alt || (self.hold.modkey && alt_mod);
        let want_logo = self.hold.logo || (self.hold.modkey && !alt_mod);
        if !self.hold.ctrl && !want_alt && !want_logo {
            return true;
        }
        (!self.hold.ctrl || mods.ctrl) && (!want_alt || mods.alt) && (!want_logo || mods.logo)
    }
}

/// The windows the switcher would show, most recently focused first.
pub fn targets(state: &State, app: bool) -> Vec<WinId> {
    let Some(ws) = state.layout.active_workspace() else { return Vec::new() };
    let want = if app {
        let Some(id) = ws.active_window() else { return Vec::new() };
        Some(state.wins.get(&id).map(|w| State::title_and_app_id(&w.window).1).unwrap_or_default())
    } else {
        None
    };
    let mut ids: Vec<WinId> = ws.windows().filter(|id| state.wins.contains_key(id)).filter(|id| want.as_ref().is_none_or(|app_id| state.wins.get(id).is_some_and(|w| State::title_and_app_id(&w.window).1 == *app_id))).collect();
    ids.sort_by(|a, b| {
        let ta = state.wins.get(a).map(|w| w.focused_at).unwrap_or_default();
        let tb = state.wins.get(b).map(|w| w.focused_at).unwrap_or_default();
        tb.cmp(&ta).then(a.cmp(b))
    });
    ids
}

fn card(state: &State, id: WinId) -> Card {
    let (title, app) = state.wins.get(&id).map(|w| State::title_and_app_id(&w.window)).unwrap_or_default();
    let title = if title.is_empty() { if app.is_empty() { "Window".to_string() } else { app.clone() } } else { title };
    Card { id, title, app, thumb: None }
}

/// A press of the binding. The first one opens it, already on the next window; another moves
/// the selection. An app with one window is left alone, so its own Ctrl+Tab still works.
pub fn press(state: &mut State, back: bool, app: bool) {
    if state.lock.locked {
        let _ = state.switcher_hold.take();
        return;
    }
    let ids = targets(state, app);
    if ids.is_empty() || (app && state.switcher.is_none() && ids.len() < 2) {
        let _ = state.switcher_hold.take();
        return;
    }
    if state.switcher.as_ref().is_some_and(|s| s.app == app) {
        let _ = state.switcher_hold.take();
        step(state, back);
        return;
    }
    let hold = state.switcher_hold.take().unwrap_or_default();
    let selected = pick(ids.len(), None, back);
    let release_key = release_key(&hold, state.mod_is_alt());
    let cards = ids.iter().copied().map(|id| card(state, id)).collect();
    state.switcher = Some(Switcher { cards, selected, app, release_key, hold, rects: Vec::new(), thumbs_wanted: true, thumb_tries: 0, stamp: 1, dim: Id::new() });
    state.ui.clear_switcher();
    state.end_chord();
    state.queue_redraw();
}

/// Move the selection, wrapping around.
pub fn step(state: &mut State, back: bool) {
    refresh(state);
    let Some(sw) = &mut state.switcher else { return };
    let n = sw.cards.len();
    sw.selected = pick(n, Some(sw.selected.min(n - 1)), back);
    sw.stamp += 1;
    state.queue_redraw();
}

/// A window closed: drop its card, and shut the switcher if none are left.
pub fn refresh(state: &mut State) {
    let Some(sw) = &mut state.switcher else { return };
    let selected = sw.cards.get(sw.selected).map(|c| c.id);
    let before = sw.cards.len();
    sw.cards.retain(|c| state.wins.contains_key(&c.id));
    if sw.cards.is_empty() {
        state.switcher = None;
        state.ui.clear_switcher();
        state.queue_redraw();
        return;
    }
    if sw.cards.len() != before {
        sw.selected = selected.and_then(|id| sw.cards.iter().position(|c| c.id == id)).unwrap_or(0);
        sw.stamp += 1;
        state.queue_redraw();
    }
}

/// Switch to the selected window and put the overlay away.
pub fn commit(state: &mut State) {
    let Some(sw) = state.switcher.take() else { return };
    state.ui.clear_switcher();
    if let Some(id) = sw.cards.get(sw.selected).map(|c| c.id)
        && state.wins.contains_key(&id)
    {
        state.layout.focus_window(id);
    }
    state.layer_focus = None;
    state.update_focus();
    state.queue_redraw();
}

/// Put the overlay away and leave the focus where it was.
pub fn cancel(state: &mut State) {
    if state.switcher.take().is_some() {
        state.ui.clear_switcher();
        state.queue_redraw();
    }
}

/// The modifier that opened it was let go: switch.
pub fn on_mods(state: &mut State) {
    let release = {
        let Some(sw) = &state.switcher else { return };
        let Some(kb) = state.seat.get_keyboard() else { return };
        !sw.still_held(&kb.modifier_state(), state.mod_is_alt())
    };
    if release {
        commit(state);
    }
}

/// The card under a point of the screen, if the overlay is open and the point is on one.
pub fn item_at(state: &State, pos: Point<f64, Logical>) -> Option<usize> {
    let sw = state.switcher.as_ref()?;
    let output = state.active_output()?;
    let geo = State::output_geometry(output);
    let (w, h) = state.ui.switcher_size()?;
    let local = pos - geo.loc.to_f64() - Point::from((((geo.size.w - w) / 2) as f64, ((geo.size.h - h) / 2) as f64));
    sw.rects.iter().position(|r| r.contains(eframe::egui::pos2(local.x as f32, local.y as f32)))
}

pub fn hover(state: &mut State, pos: Point<f64, Logical>) {
    if let Some(i) = item_at(state, pos)
        && state.switcher.as_ref().is_some_and(|s| s.selected != i)
    {
        let sw = state.switcher.as_mut().unwrap();
        sw.selected = i;
        sw.stamp += 1;
        state.queue_redraw();
    }
}

/// A click on a card switches to it. A click anywhere else leaves the focus where it was.
pub fn clicked(state: &mut State, pos: Point<f64, Logical>) {
    if let Some(i) = item_at(state, pos) {
        if let Some(sw) = &mut state.switcher {
            sw.selected = i;
        }
        commit(state);
    } else {
        cancel(state);
    }
}

/// After a frame: take the small pictures, once, the first time the switcher is shown.
pub fn after_draw(state: &mut State, renderer: &mut GlesRenderer) {
    if !state.switcher.as_ref().is_some_and(|s| s.thumbs_wanted) {
        return;
    }
    let ids: Vec<WinId> = state.switcher.as_ref().unwrap().cards.iter().map(|c| c.id).collect();
    let mut thumbs = Vec::new();
    for id in &ids {
        let thumb = capture(state, renderer, &Source::Window(*id), false, false).and_then(|mut shot| {
            shot.make_opaque();
            let img = image::RgbaImage::from_raw(shot.w as u32, shot.h as u32, shot.rgba)?;
            let bw = (2.0 * THUMB.0) as u32;
            let bh = (2.0 * THUMB.1) as u32;
            let small = image::imageops::thumbnail(&img, bw, bh);
            let k = (bw as f32 / img.width() as f32).min(bh as f32 / img.height() as f32);
            let (w, h) = ((img.width() as f32 * k).round().max(1.0) as u32, (img.height() as f32 * k).round().max(1.0) as u32);
            let small = if (w, h) == small.dimensions() { small } else { image::imageops::thumbnail(&img, w, h) };
            let color = eframe::egui::ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw());
            Some(state.ui.texture(&format!("switch-{id}"), color))
        });
        thumbs.push(thumb);
    }
    if let Some(sw) = &mut state.switcher {
        for (card, thumb) in sw.cards.iter_mut().zip(thumbs) {
            card.thumb = thumb.or(card.thumb.take());
        }
        sw.thumb_tries += 1;
        let any = sw.cards.iter().any(|c| c.thumb.is_some());
        sw.thumbs_wanted = !any && sw.thumb_tries < 4;
        sw.stamp += 1;
    }
    state.queue_redraw();
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn the_first_press_lands_on_the_previous_window() {
        assert_eq!(pick(3, None, false), 1);
        assert_eq!(pick(3, None, true), 2);
        assert_eq!(pick(1, None, false), 0);
        assert_eq!(pick(3, Some(1), false), 2);
        assert_eq!(pick(3, Some(1), true), 0);
        assert_eq!(pick(3, Some(0), true), 2);
        assert_eq!(pick(0, None, false), 0);
    }
}
