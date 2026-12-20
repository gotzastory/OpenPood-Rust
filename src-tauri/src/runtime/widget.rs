//! The floating recording widget window: where it sits and keeping it there.
//! The config stores a dock, a ratio and a monitor name, never pixels, so the
//! position is recomputed for any DPI or monitor layout.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::{json, Value};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, Monitor, PhysicalPosition, WebviewWindow};

use crate::app_state::{AppState, WidgetState};
use crate::commands::settings::apply_settings;
use crate::runtime::{
    WIDGET_DRAG_FRAME_MS, WIDGET_DRAG_MAX_SECS, WIDGET_DRAG_THRESHOLD_LOGICAL,
    WIDGET_HEIGHT_LOGICAL, WIDGET_MARGIN_LOGICAL, WIDGET_PLACE_EVERY_TICKS,
    WIDGET_SNAP_DISTANCE_LOGICAL, WIDGET_TICK_MS, WIDGET_WIDTH_LOGICAL,
};
use crate::storage::app_profiles::AppCategory;
use crate::storage::settings::{Dock, WidgetDisplay, WidgetSettings};
#[cfg(windows)]
use crate::windows_host::restore_foreground;
use crate::windows_host::{capture_foreground, ForegroundWindow};

pub const WIDGET_LABEL: &str = "widget";

const MENU_MODE_BADGE: &str = "widget_mode_badge";
const MENU_APP_BADGE: &str = "widget_app_badge";
const MENU_LOCK: &str = "widget_lock";
const MENU_RESET: &str = "widget_reset_position";

/// What the widget window was last told, so only changes are sent.
#[derive(Default)]
pub struct WidgetRuntime {
    click_through: Mutex<Option<bool>>,
    last_category: Mutex<Option<AppCategory>>,
    /// Set for as long as the drag task owns the window position.
    dragging: AtomicBool,
    /// The only thing others tell the drag task: the button is up.
    released: AtomicBool,
    menu_open: AtomicBool,
}

impl WidgetRuntime {
    /// Send the next category even if it equals the previous one.
    pub fn forget_category(&self) {
        *self.last_category.lock() = None;
    }

    pub fn is_menu_open(&self) -> bool {
        self.menu_open.load(Ordering::SeqCst)
    }
}

/// An idle auto-hide widget is invisible, so the mouse must go through it.
fn click_through(display: WidgetDisplay, state: WidgetState) -> bool {
    display != WidgetDisplay::Always && state == WidgetState::Idle
}

/// The only caller of `set_ignore_cursor_events`.
pub fn update_hit_test(app: &AppHandle) {
    let Some(win) = app.get_webview_window(WIDGET_LABEL) else {
        return;
    };
    let state = app.state::<AppState>();
    let mut last = state.widget.click_through.lock();
    let display = state.settings.widget().display;
    let through = click_through(display, *state.recording_state.lock());
    if *last != Some(through) && win.set_ignore_cursor_events(through).is_ok() {
        *last = Some(through);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The paste target captured when a run starts.
    Run,
    /// The foreground window watched while the widget waits.
    Idle,
}

/// Tell the widget which kind of app is targeted. Only the category leaves
/// this function: never the process name or window title.
pub fn publish_category(app: &AppHandle, fg: Option<&ForegroundWindow>, source: Source) {
    let state = app.state::<AppState>();
    let mut last = state.widget.last_category.lock();
    // Checked under the lock so an old value never replaces a run's category.
    // Pending first: `set_recording_state` stores the state before clearing it.
    if source == Source::Idle
        && (state.is_hotkey_pending()
            || !matches!(
                *state.recording_state.lock(),
                WidgetState::Idle | WidgetState::Skipped
            ))
    {
        return;
    }
    let category = state
        .app_profiles
        .resolve_for_process(fg.and_then(|w| w.process_name.as_deref()))
        .category;
    if *last != Some(category)
        && app
            .emit_to(WIDGET_LABEL, "widget:app-category", category)
            .is_ok()
    {
        *last = Some(category);
    }
}

fn is_own_process(name: Option<&str>) -> bool {
    let exe = std::env::current_exe().ok();
    let own = exe.as_deref().and_then(|p| p.file_stem()?.to_str());
    matches!((name, own), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b))
}

/// Follow the foreground app while an always-visible widget shows its badge.
fn watch_idle_app(app: &AppHandle) {
    let widget = app.state::<AppState>().settings.widget();
    if widget.display != WidgetDisplay::Always || !widget.show_app_badge {
        return;
    }
    let Some(fg) = capture_foreground() else {
        return;
    };
    // Keep the previous badge while OpenPood itself is in front.
    if !is_own_process(fg.process_name.as_deref()) {
        publish_category(app, Some(&fg), Source::Idle);
    }
}

/// A monitor work area in physical pixels.
#[derive(Debug, Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: f64,
}

fn physical(logical: f64, scale: f64) -> i32 {
    (logical * scale).round() as i32
}

/// Must match the widget size in `tauri.conf.json`.
fn window_size(scale: f64) -> (i32, i32) {
    (
        physical(WIDGET_WIDTH_LOGICAL, scale),
        physical(WIDGET_HEIGHT_LOGICAL, scale),
    )
}

/// Room left for the window to move in; 0 when the area is smaller than it.
fn free_space(area: &Area) -> (i32, i32) {
    let (w, h) = window_size(area.scale);
    ((area.w - w).max(0), (area.h - h).max(0))
}

/// Top-left corner of the window for the saved position.
fn target(area: &Area, widget: &WidgetSettings) -> (i32, i32) {
    let (free_x, free_y) = free_space(area);
    let margin = physical(WIDGET_MARGIN_LOGICAL, area.scale);
    let (left, center, right) = (margin.min(free_x), free_x / 2, (free_x - margin).max(0));
    let (top, bottom) = (margin.min(free_y), (free_y - margin).max(0));
    let (dx, dy) = match widget.dock {
        Dock::TopLeft => (left, top),
        Dock::TopCenter => (center, top),
        Dock::TopRight => (right, top),
        Dock::BottomLeft => (left, bottom),
        Dock::BottomCenter => (center, bottom),
        Dock::BottomRight => (right, bottom),
        Dock::Custom => (
            (widget.x.clamp(0.0, 1.0) * f64::from(free_x)).round() as i32,
            (widget.y.clamp(0.0, 1.0) * f64::from(free_y)).round() as i32,
        ),
    };
    (area.x + dx, area.y + dy)
}

/// The dock within snapping distance of `pos`, the closest one if several are.
fn nearest_dock(area: &Area, pos: (i32, i32)) -> Option<Dock> {
    let limit = WIDGET_SNAP_DISTANCE_LOGICAL * area.scale;
    [
        Dock::TopLeft,
        Dock::TopCenter,
        Dock::TopRight,
        Dock::BottomLeft,
        Dock::BottomCenter,
        Dock::BottomRight,
    ]
    .into_iter()
    .map(|dock| {
        let widget = WidgetSettings {
            dock,
            ..Default::default()
        };
        let (x, y) = target(area, &widget);
        (dock, f64::from(pos.0 - x).hypot(f64::from(pos.1 - y)))
    })
    .filter(|(_, distance)| *distance <= limit)
    .min_by(|a, b| a.1.total_cmp(&b.1))
    .map(|(dock, _)| dock)
}

/// `pos` as a share of the free space, the form `Dock::Custom` stores.
fn to_ratio(area: &Area, pos: (i32, i32)) -> (f64, f64) {
    let (free_x, free_y) = free_space(area);
    let ratio = |offset: i32, free: i32| {
        if free == 0 {
            0.0
        } else {
            (f64::from(offset) / f64::from(free)).clamp(0.0, 1.0)
        }
    };
    (ratio(pos.0 - area.x, free_x), ratio(pos.1 - area.y, free_y))
}

/// `pos` pulled back so the whole window is inside the work area.
fn inside(area: &Area, pos: (i32, i32)) -> (i32, i32) {
    let (free_x, free_y) = free_space(area);
    (
        pos.0.clamp(area.x, area.x + free_x),
        pos.1.clamp(area.y, area.y + free_y),
    )
}

/// What to save for a window dropped at `pos`.
fn drop_patch(area: &Area, snap: bool, pos: (i32, i32), monitor: &str) -> Value {
    let pos = inside(area, pos);
    let dock = snap
        .then(|| nearest_dock(area, pos))
        .flatten()
        .unwrap_or(Dock::Custom);
    let (x, y) = to_ratio(area, pos);
    json!({ "dock": dock, "x": x, "y": y, "monitor": monitor })
}

fn area_of(monitor: &Monitor) -> Area {
    let work = monitor.work_area();
    Area {
        x: work.position.x,
        y: work.position.y,
        w: work.size.width as i32,
        h: work.size.height as i32,
        scale: monitor.scale_factor(),
    }
}

/// The saved monitor, else the primary one, else the first. The saved name is
/// left alone, so the widget goes back when that monitor returns.
fn pick_monitor<T>(
    mut all: Vec<T>,
    primary: Option<T>,
    wanted: &str,
    name: impl Fn(&T) -> Option<&str>,
) -> Option<T> {
    if !wanted.is_empty() {
        if let Some(index) = all.iter().position(|m| name(m) == Some(wanted)) {
            return Some(all.swap_remove(index));
        }
    }
    primary.or_else(|| all.into_iter().next())
}

/// Move the widget to its saved position. Safe to call at any time.
///
/// Reading the settings and moving must happen in one turn of the main thread:
/// from another thread the monitor queries wait while a menu is open, and the
/// window would then move to a position that has since changed.
pub fn place(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || place_now(&handle));
}

fn place_now(app: &AppHandle) {
    if app.state::<AppState>().widget.dragging.load(Ordering::SeqCst) {
        return;
    }
    let Some(win) = app.get_webview_window(WIDGET_LABEL) else {
        return;
    };
    let widget = app.state::<AppState>().settings.widget();
    let Some(monitor) = pick_monitor(
        win.available_monitors().unwrap_or_default(),
        win.primary_monitor().ok().flatten(),
        &widget.monitor,
        |m: &Monitor| m.name().map(String::as_str),
    ) else {
        return;
    };
    let (x, y) = target(&area_of(&monitor), &widget);
    let wanted = PhysicalPosition::new(x, y);
    if win.outer_position().ok() != Some(wanted) {
        let _ = win.set_position(wanted);
    }
}

/// Save a change made on the widget itself, the same way the settings page does.
fn save(app: &AppHandle, patch: Value) {
    let state = app.state::<AppState>();
    if apply_settings(&state, json!({ "widget": patch })).is_err() {
        let _ = crate::notify_failure(app, "OpenPood", "บันทึกการตั้งค่าวิดเจ็ตไม่สำเร็จ");
    }
}

/// The left button went down on the widget. It never takes the focus: the
/// window is moved from here instead of by a native title bar drag.
pub fn start_drag(app: &AppHandle) {
    let Some(win) = app.get_webview_window(WIDGET_LABEL) else {
        return;
    };
    let state = app.state::<AppState>();
    if state.settings.widget().locked {
        return;
    }
    let (Ok(cursor), Ok(origin), Ok(scale)) = (
        app.cursor_position(),
        win.outer_position(),
        win.scale_factor(),
    ) else {
        return;
    };
    if state.widget.dragging.swap(true, Ordering::SeqCst) {
        return;
    }
    state.widget.released.store(false, Ordering::SeqCst);
    // Where the pointer holds the window, in logical pixels so it survives a DPI change.
    let grab = (
        (cursor.x - f64::from(origin.x)) / scale,
        (cursor.y - f64::from(origin.y)) / scale,
    );
    tauri::async_runtime::spawn(follow_cursor(app.clone(), win, grab, cursor));
}

pub fn end_drag(app: &AppHandle) {
    app.state::<AppState>()
        .widget
        .released
        .store(true, Ordering::SeqCst);
}

/// Owns the drag from start to save, so nothing else has to synchronise with it.
/// A lost cursor or a release that never arrives ends it without saving.
async fn follow_cursor(
    app: AppHandle,
    win: WebviewWindow,
    grab: (f64, f64),
    start: PhysicalPosition<f64>,
) {
    let state = app.state::<AppState>();
    let snap = state.settings.widget().snap;
    let began = Instant::now();
    let mut interval = tokio::time::interval(Duration::from_millis(WIDGET_DRAG_FRAME_MS));
    let (mut moved, mut ringed) = (false, false);
    while began.elapsed() < Duration::from_secs(WIDGET_DRAG_MAX_SECS) {
        interval.tick().await;
        let released = state.widget.released.load(Ordering::SeqCst);
        let (Ok(cursor), Ok(Some(monitor))) = (app.cursor_position(), win.current_monitor()) else {
            break;
        };
        let area = area_of(&monitor);
        // A click must not move the widget.
        moved |= (cursor.x - start.x).hypot(cursor.y - start.y)
            >= WIDGET_DRAG_THRESHOLD_LOGICAL * area.scale;
        if moved {
            let pos = (
                (cursor.x - grab.0 * area.scale).round() as i32,
                (cursor.y - grab.1 * area.scale).round() as i32,
            );
            let _ = win.set_position(PhysicalPosition::new(pos.0, pos.1));
            // Only a ring while dragging; the widget jumps once, on release.
            let near = !released && snap && nearest_dock(&area, inside(&area, pos)).is_some();
            if near != ringed && app.emit_to(WIDGET_LABEL, "widget:snap", near).is_ok() {
                ringed = near;
            }
            if released {
                let name = monitor.name().map(String::as_str).unwrap_or_default();
                save(&app, drop_patch(&area, snap, pos, name));
            }
        }
        if released {
            break;
        }
    }
    if ringed {
        let _ = app.emit_to(WIDGET_LABEL, "widget:snap", false);
    }
    state.widget.dragging.store(false, Ordering::SeqCst);
    place(&app);
}

/// Right click on the widget. Ignored during a run.
pub fn show_menu(app: &AppHandle) {
    let state = app.state::<AppState>();
    let resting = matches!(
        *state.recording_state.lock(),
        WidgetState::Idle | WidgetState::Skipped
    );
    if !resting
        || state.is_hotkey_pending()
        || state.widget.dragging.load(Ordering::SeqCst)
        || state.widget.menu_open.swap(true, Ordering::SeqCst)
    {
        return;
    }
    let app = app.clone();
    // `popup_menu` returns only when the menu closes.
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = popup_menu(&app) {
            eprintln!("[widget] context menu failed: {err}");
        }
        app.state::<AppState>()
            .widget
            .menu_open
            .store(false, Ordering::SeqCst);
    });
}

fn popup_menu(app: &AppHandle) -> tauri::Result<()> {
    let Some(win) = app.get_webview_window(WIDGET_LABEL) else {
        return Ok(());
    };
    let widget = app.state::<AppState>().settings.widget();
    let check = |id: &str, text: &str, on: bool| {
        CheckMenuItem::with_id(app, id, text, true, on, None::<&str>)
    };
    let menu = Menu::with_items(
        app,
        &[
            &check(MENU_MODE_BADGE, "แสดงป้ายโหมด", widget.show_mode_badge)?,
            &check(MENU_APP_BADGE, "แสดงป้ายแอป", widget.show_app_badge)?,
            &check(MENU_LOCK, "ล็อกตำแหน่ง", widget.locked)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(
                app,
                MENU_RESET,
                "รีเซ็ตตำแหน่ง (กลางล่าง)",
                true,
                None::<&str>,
            )?,
        ],
    )?;
    #[cfg(windows)]
    let previous = capture_foreground().map(|fg| fg.hwnd);
    let shown = win.popup_menu(&menu);
    // Windows activates the widget to show its menu. Hand the focus back,
    // unless the user has already clicked somewhere else.
    #[cfg(windows)]
    if let (Some(previous), Ok(own)) = (previous, win.hwnd()) {
        if capture_foreground().is_some_and(|fg| fg.hwnd == own.0 as isize) {
            restore_foreground(previous);
        }
    }
    shown
}

/// The widget settings a context menu item changes; `None` for other menus' ids.
fn menu_patch(id: &str, widget: &WidgetSettings) -> Option<Value> {
    Some(match id {
        MENU_MODE_BADGE => json!({ "showModeBadge": !widget.show_mode_badge }),
        MENU_APP_BADGE => json!({ "showAppBadge": !widget.show_app_badge }),
        MENU_LOCK => json!({ "locked": !widget.locked }),
        MENU_RESET => json!({ "dock": Dock::BottomCenter, "monitor": "" }),
        _ => return None,
    })
}

pub fn on_menu_event(app: &AppHandle, id: &str) {
    let widget = app.state::<AppState>().settings.widget();
    if let Some(patch) = menu_patch(id, &widget) {
        save(app, patch);
    }
}

/// Tauri has no event for monitor or taskbar changes, so check on a timer.
pub fn start_tick(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(WIDGET_TICK_MS));
        let mut ticks = 0u32;
        loop {
            interval.tick().await;
            ticks = (ticks + 1) % WIDGET_PLACE_EVERY_TICKS;
            if ticks == 0 {
                place(&app);
            }
            watch_idle_app(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALES: [f64; 4] = [1.0, 1.25, 1.5, 2.0];
    const DOCKS: [Dock; 6] = [
        Dock::TopLeft,
        Dock::TopCenter,
        Dock::TopRight,
        Dock::BottomLeft,
        Dock::BottomCenter,
        Dock::BottomRight,
    ];

    #[test]
    fn only_an_idle_auto_hide_widget_is_click_through() {
        use WidgetState::*;
        for state in [Idle, Starting, Recording, Processing, Skipped] {
            assert_eq!(click_through(WidgetDisplay::AutoHide, state), state == Idle);
            assert!(!click_through(WidgetDisplay::Always, state));
        }
    }

    fn area(x: i32, y: i32, w: i32, h: i32, scale: f64) -> Area {
        Area { x, y, w, h, scale }
    }

    fn docked(dock: Dock) -> WidgetSettings {
        WidgetSettings {
            dock,
            ..Default::default()
        }
    }

    fn custom(x: f64, y: f64) -> WidgetSettings {
        WidgetSettings {
            dock: Dock::Custom,
            x,
            y,
            ..Default::default()
        }
    }

    #[test]
    fn six_docks_keep_the_margin_at_every_scale() {
        for scale in SCALES {
            // Also a monitor left of and above the primary one (negative origin).
            for (ox, oy) in [(0, 0), (-2560, -300)] {
                let a = area(ox, oy, 1920, 1040, scale);
                let (w, h) = window_size(scale);
                let m = physical(16.0, scale);
                let (left, center, right) =
                    (ox + m, ox + (1920 - w) / 2, ox + 1920 - w - m);
                let (top, bottom) = (oy + m, oy + 1040 - h - m);
                let expected = [
                    (left, top),
                    (center, top),
                    (right, top),
                    (left, bottom),
                    (center, bottom),
                    (right, bottom),
                ];
                for (dock, want) in DOCKS.into_iter().zip(expected) {
                    assert_eq!(target(&a, &docked(dock)), want, "{dock:?} at {scale}");
                }
            }
        }
        // Same numbers as v0.2.4 for the default position at 100%.
        let a = area(0, 0, 1920, 1040, 1.0);
        assert_eq!(target(&a, &WidgetSettings::default()), (770, 920));
    }

    #[test]
    fn area_smaller_than_the_window_pins_its_top_left_corner() {
        let a = area(-200, 50, 200, 60, 1.0);
        for dock in DOCKS.into_iter().chain([Dock::Custom]) {
            assert_eq!(target(&a, &docked(dock)), (-200, 50), "{dock:?}");
        }
        assert_eq!(to_ratio(&a, (500, 500)), (0.0, 0.0));
    }

    #[test]
    fn custom_ratio_round_trips_within_one_pixel() {
        for scale in SCALES {
            let a = area(-1920, 40, 1920, 1040, scale);
            let (free_x, free_y) = free_space(&a);
            for pos in [
                (a.x, a.y),
                (a.x + 1, a.y + 1),
                (a.x + free_x / 3, a.y + free_y / 7),
                (a.x + free_x, a.y + free_y),
            ] {
                let (x, y) = to_ratio(&a, pos);
                let back = target(&a, &custom(x, y));
                assert!((back.0 - pos.0).abs() <= 1 && (back.1 - pos.1).abs() <= 1);
            }
            assert_eq!(to_ratio(&a, (a.x - 50, a.y + free_y + 50)), (0.0, 1.0));
        }
    }

    #[test]
    fn snaps_only_within_36_logical_pixels() {
        for scale in SCALES {
            let a = area(0, 0, 1920, 1040, scale);
            let limit = physical(36.0, scale);
            for dock in DOCKS {
                let (x, y) = target(&a, &docked(dock));
                assert_eq!(nearest_dock(&a, (x + limit, y)), Some(dock));
                assert_eq!(nearest_dock(&a, (x, y - limit)), Some(dock));
                assert_eq!(nearest_dock(&a, (x + limit + 1, y)), None);
            }
        }
    }

    #[test]
    fn missing_monitor_falls_back_to_primary_then_first() {
        fn name<'a>(m: &'a &'static str) -> Option<&'a str> {
            Some(m)
        }
        let all = vec!["left", "main"];
        assert_eq!(pick_monitor(all.clone(), Some("main"), "left", name), Some("left"));
        assert_eq!(pick_monitor(all.clone(), Some("main"), "gone", name), Some("main"));
        assert_eq!(pick_monitor(all.clone(), Some("main"), "", name), Some("main"));
        assert_eq!(pick_monitor(all, None, "gone", name), Some("left"));
        assert_eq!(pick_monitor(Vec::new(), None, "gone", name), None);
    }

    #[test]
    fn a_drop_docks_within_range_and_stays_put_outside_it() {
        let screen = area(-1920, 0, 1920, 1040, 1.0);
        let home = target(&screen, &docked(Dock::BottomCenter));
        let near = (home.0 + 20, home.1 - 20);
        assert_eq!(drop_patch(&screen, true, near, "A")["dock"], "bottom-center");
        assert_eq!(drop_patch(&screen, true, near, "A")["monitor"], "A");
        assert_eq!(drop_patch(&screen, false, near, "A")["dock"], "custom");
        assert_eq!(drop_patch(&screen, true, (-1400, 400), "A")["dock"], "custom");
    }

    #[test]
    fn a_drop_off_screen_is_pulled_back_into_the_work_area() {
        let screen = area(0, 0, 1920, 1040, 1.0);
        let patch = drop_patch(&screen, false, (5000, -300), "");
        assert_eq!((patch["x"].as_f64(), patch["y"].as_f64()), (Some(1.0), Some(0.0)));
    }

    #[test]
    fn menu_items_toggle_or_reset_and_other_ids_are_ignored() {
        let widget = WidgetSettings::default();
        assert_eq!(menu_patch(MENU_LOCK, &widget), Some(json!({ "locked": true })));
        assert_eq!(
            menu_patch(MENU_MODE_BADGE, &widget),
            Some(json!({ "showModeBadge": false }))
        );
        assert_eq!(
            menu_patch(MENU_RESET, &widget),
            Some(json!({ "dock": "bottom-center", "monitor": "" }))
        );
        assert_eq!(menu_patch("quit", &widget), None);
    }
}
