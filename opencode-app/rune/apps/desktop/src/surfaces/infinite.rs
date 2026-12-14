//! Desktop host adapter for `opencode-feature-infinite` (`rune/features/infinite`).

pub use opencode_feature_infinite::*;

use opencode_kernel::{Feature, KernelBuilder, OverlayRegistration, Slot};
#[cfg(not(target_arch = "wasm32"))]
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

use crate::App;

pub(crate) static INFINITE: Slot<InfiniteState> = Slot::new();

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn collect_host_paths() -> HostPaths {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    HostPaths {
        user_data_dir: crate::dirs::data(),
        resources_dir: exe_dir,
        app_path: None,
        state_dir: crate::dirs::data().map(|d| d.join("infinite")),
        data_dir: None,
        config_dir: None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ensure_host_paths() {
    static PATHS_ONCE: std::sync::Once = std::sync::Once::new();
    PATHS_ONCE.call_once(|| {
        set_host_paths(collect_host_paths());
    });
}

impl InfiniteHost for App {
    fn infinite(&self) -> &InfiniteState {
        self.kernel.slots.get(&INFINITE)
    }

    fn infinite_mut(&mut self) -> &mut InfiniteState {
        self.kernel.slots.get_mut(&INFINITE)
    }

    fn sidecar_endpoint(&self) -> Option<(String, Option<String>)> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::servers::sidecar::current_credentials()
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    fn restart_sidecar(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if crate::servers::sidecar::managed() {
            let _ = std::thread::Builder::new()
                .name("infinite-sidecar-reconnect".into())
                .spawn(|| {
                    let _ = crate::servers::sidecar::reconnect();
                });
        }
    }

    fn open_appearance_settings(&mut self, _tx: &mut rune::Tx) {
        self.open_settings_at(crate::settings::pages::Page::Appearance);
    }

    fn appearance_scheme(&self) -> &'static str {
        match self.settings.scheme {
            crate::settings::Scheme::System => "system",
            crate::settings::Scheme::Light => "light",
            crate::settings::Scheme::Dark => "dark",
        }
    }

    fn set_appearance_scheme(&mut self, scheme: &str, tx: &mut rune::Tx) {
        self.set_scheme(crate::settings::Scheme::parse(scheme), tx);
    }

    fn appearance_theme(&self) -> &str {
        &self.settings.theme
    }

    fn set_appearance_theme(&mut self, theme_id: &str, tx: &mut rune::Tx) {
        self.set_theme(theme_id, tx);
    }

    fn appearance_zoom(&self) -> f32 {
        *self.zoom
    }

    fn set_appearance_zoom(&mut self, zoom: f32, _tx: &mut rune::Tx) {
        self.set_zoom_level(zoom);
    }

    fn appearance_motion(&self) -> &'static str {
        match self.settings.reduce_motion {
            crate::settings::ReduceMotion::System => "system",
            crate::settings::ReduceMotion::On => "on",
            crate::settings::ReduceMotion::Off => "off",
        }
    }

    fn set_appearance_motion(&mut self, motion: &str) {
        self.set_reduce_motion(crate::settings::ReduceMotion::parse(Some(motion)));
    }

    fn appearance_fonts(&self) -> (String, String, String) {
        (
            self.settings.ui_font_name.clone(),
            self.settings.code_font_name.clone(),
            self.settings.terminal_font_name.clone(),
        )
    }

    fn set_appearance_fonts(&mut self, ui: &str, code: &str, terminal: &str, tx: &mut rune::Tx) {
        self.set_ui_font_named(0, ui, tx);
        self.set_code_font_named(0, code, tx);
        crate::App::set_terminal_font(self, 3, terminal, tx);
    }

    fn appearance_sound_id(&self, channel: &str) -> String {
        let s = &self.settings.sounds;
        let pick = match channel {
            "agent" => &s.agent,
            "permissions" => &s.permissions,
            "questions" => &s.questions,
            "errors" => &s.errors,
            _ => &s.agent,
        };
        pick.clone().unwrap_or_else(|| "none".into())
    }

    fn cycle_appearance_sound(&mut self, channel: &str) {
        let ids: Vec<&str> = std::iter::once("none")
            .chain(crate::settings::prefs::SOUNDS.iter().map(|(id, _)| *id))
            .collect();
        let cur = self.appearance_sound_id(channel);
        let pos = ids.iter().position(|id| *id == cur).unwrap_or(0);
        let next = ids[(pos + 1) % ids.len()];
        let val = (next != "none").then(|| next.to_owned());
        self.change_settings(|x| match channel {
            "agent" => x.sounds.agent = val.clone(),
            "permissions" => x.sounds.permissions = val.clone(),
            "questions" => x.sounds.questions = val.clone(),
            "errors" => x.sounds.errors = val.clone(),
            _ => {}
        });
    }

    fn toggle_appearance_sound_none(&mut self, channel: &str) {
        let cur = self.appearance_sound_id(channel);
        let d = crate::settings::prefs::Sounds::default();
        let fallback = match channel {
            "agent" => d.agent,
            "permissions" => d.permissions,
            "questions" => d.questions,
            "errors" => d.errors,
            _ => d.agent,
        };
        let next = if cur == "none" { fallback } else { None };
        self.change_settings(|x| match channel {
            "agent" => x.sounds.agent = next.clone(),
            "permissions" => x.sounds.permissions = next.clone(),
            "questions" => x.sounds.questions = next.clone(),
            "errors" => x.sounds.errors = next.clone(),
            _ => {}
        });
    }

    fn test_appearance_sound(&mut self, channel: &str) {
        let id = self.appearance_sound_id(channel);
        if id != "none" {
            crate::sounds::play(&id);
        }
    }

    fn appearance_interface_sounds(&self) -> bool {
        self.settings.sounds.interface
    }

    fn toggle_appearance_interface_sounds(&mut self) {
        self.change_settings(|x| x.sounds.interface = !x.sounds.interface);
    }
}

/// Forward session failure events for auto-rotate handling when `provider.free-limit` or rate-limits hit.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn on_step_failed(s: &mut App, sid: &str, data: &Value) {
    if crate::headless() || !s.infinite().auto_rotate || sid.starts_with("ses_probe") {
        return;
    }
    let err_ty = data["error"]["type"].as_str().unwrap_or("");
    let err_name = data["error"]["name"].as_str().unwrap_or("");
    let msg = data["error"]["message"].as_str().unwrap_or("");
    let is_limit = err_ty == "provider.free-limit"
        || err_name.contains("FreeUsageLimit")
        || msg.contains("free usage limit")
        || msg.contains("Too Many Requests");
    if is_limit {
        start_recovering(s, sid, "Free limit reached. Changing the IP…");
        // One owner. The watch loop reads the same event from the sidecar and already carries the
        // whole contract: hold the chat, rotate, resume it. Rotating here as well made it wait for
        // this rotation's lock and then rotate a second time for the same chat, and this path
        // never resumed anything, so a rotation it did win left the chat stopped on the new IP.
        if !infinite_core::watch::request_limit_recovery(sid)
            && !s.infinite().busy
            && !s.infinite().bg_rotating
            && !infinite_core::engine::is_rotating()
        {
            rotate_now(s);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn on_step_started(s: &mut App, sid: &str) {
    if crate::headless() || !s.infinite().recovering || sid.starts_with("ses_probe") {
        return;
    }
    // Probe sessions and overlapping background rotations must not clear the recovery banner.
    if s.infinite().busy
        || s.infinite().bg_rotating
        || infinite_core::engine::is_rotating()
        || infinite_core::engine::is_recovering()
    {
        return;
    }
    if s.infinite()
        .recovering_session
        .as_deref()
        .is_none_or(|target| target == sid)
    {
        finish_recovering(s);
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn on_step_failed(_s: &mut App, _sid: &str, _data: &serde_json::Value) {}

#[cfg(target_arch = "wasm32")]
pub(crate) fn on_step_started(_s: &mut App, _sid: &str) {}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn composer_ui_key(
    s: &App,
) -> (bool, u64, u64, bool, String, bool, u8, String, u8, String, String) {
    let inf = s.infinite();
    (
        inf.recovering,
        inf.rotation_attempt,
        inf.rotation_budget,
        inf.rotate_forever,
        inf.recovery_message.clone(),
        inf.win_dictation,
        inf.look.composer_opacity,
        inf.look.composer_color.clone(),
        inf.look.recovery_opacity,
        inf.look.recovery_color.clone(),
        inf.look.composer_border.clone(),
    )
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn composer_ui_key(
    _s: &App,
) -> (bool, u64, u64, bool, String, bool, u8, String, u8, String, String) {
    (
        false,
        0,
        0,
        false,
        String::new(),
        false,
        100,
        String::new(),
        100,
        String::new(),
        String::new(),
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn scale_color_alpha(c: rune::Color, pct: u8) -> rune::Color {
    rune::Color {
        a: c.a * (pct as f32 / 100.0),
        ..c
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn background_layer(s: &App) -> Option<rune::El> {
    let look = &s.infinite().look;
    let fit = if look.bg_fit == "fit" { rune::SurfaceFit::Fit } else { rune::SurfaceFit::Fill };
    // 100 on the slider is a 20 pt blur: soft enough to read over, still shows the picture's colors.
    let blur = look.bg_blur as f32 * 0.2;
    if let Some(player) = s.infinite().bg_video.as_ref() {
        return Some(
            rune::el()
                .key("infinite-wallpaper-video")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .blur(blur)
                .video(player, fit),
        );
    }
    let img = s.infinite().bg_image.as_ref()?;
    let px = img.pixels();
    Some(
        rune::el()
            .key("infinite-wallpaper")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .blur(blur)
            .pixels_fit(px, fit),
    )
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn background_layer(_s: &App) -> Option<rune::El> {
    None
}

/// The palette the whole window paints with. With a background picture or video, every surface
/// (panels, sidebar, titlebar, bars, cards, fields) follows the interface opacity, not only the
/// window's own ground, so nothing stands out solid over the background.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn window_pal(s: &App, p: std::sync::Arc<crate::palette::Pal>) -> std::sync::Arc<crate::palette::Pal> {
    let st = s.infinite();
    let pct = if st.bg_image.is_none() && st.bg_video.is_none() { 100 } else { st.look.bg_opacity };
    opencode_feature_infinite::view::faded_pal_arc(p, pct, parse_hex_color(&st.look.accent_color))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn window_pal(_s: &App, p: std::sync::Arc<crate::palette::Pal>) -> std::sync::Arc<crate::palette::Pal> {
    p
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn composer_fill_override(s: &App, default_fill: rune::Color) -> Option<rune::Color> {
    let look = &s.infinite().look;
    if look.composer_color.is_empty() && look.composer_opacity == 100 {
        return None;
    }
    let base = parse_hex_color(&look.composer_color).unwrap_or(default_fill);
    Some(scale_color_alpha(base, look.composer_opacity))
}

/// The outline the user picked for the composer box, at the box's own opacity.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn composer_border(s: &App) -> Option<rune::Color> {
    let look = &s.infinite().look;
    parse_hex_color(&look.composer_border).map(|c| scale_color_alpha(c, look.composer_opacity.max(40)))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn composer_border(_s: &App) -> Option<rune::Color> {
    None
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn composer_fill_override(_s: &App, _default_fill: rune::Color) -> Option<rune::Color> {
    None
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn recovery_banner(_s: &App, _p: &crate::palette::Pal) -> Option<rune::El> {
    None
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn dictate_button(
    _s: &App,
    _p: &crate::palette::Pal,
    _on_before_dictate: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> Option<rune::El> {
    None
}

pub struct InfiniteFeature;

impl Feature<App> for InfiniteFeature {
    fn id(&self) -> &'static str {
        "feature.infinite"
    }

    fn register(&self, builder: &mut KernelBuilder<App>) {
        builder.register_slot(&INFINITE);
        #[cfg(not(target_arch = "wasm32"))]
        {
            builder.register_overlay(
                OverlayRegistration::<App>::new(OVERLAY_ID)
                    .with_render(crate::overlays::layer::DIALOG, |s, cx| {
                        let p = crate::palette::pal(s.dark(cx));
                        opencode_feature_infinite::view::dialog_layer(s, &p, cx)
                    })
                    .above(crate::mcp::SIGN_IN_OVERLAY_ID)
                    .with_key(|s, ev, tx| dialog_key(s, ev, tx))
                    .with_dismiss(|s, tx| close_dialog(s, tx)),
            );
            builder.add_setup("infinite.boot", |s, _waker| {
                if crate::headless() {
                    return;
                }
                let paths = collect_host_paths();
                boot(
                    s,
                    paths,
                    Arc::new(crate::servers::sidecar::current_credentials),
                    Arc::new(|| {
                        if crate::servers::sidecar::managed() {
                            let _ = std::thread::Builder::new()
                                .name("infinite-watch-reconnect".into())
                                .spawn(|| {
                                    let _ = crate::servers::sidecar::reconnect();
                                });
                        }
                    }),
                );
            });
            builder.schedule(crate::tick::stage::INGEST_LOCAL, "infinite.poll", |s, now, tx| {
                poll(s, now, tx)
            });
        }
    }
}
