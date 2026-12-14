//! Native Rune UI surfaces for OpenCode Infinite:
//! - Window bottom bar (mode selector, Advanced toggle, Status, Change IP, Auto-rotate, Settings)
//! - Session header persistent Total + IP token counter pill with breakdown popup menu
//! - Full Status/Connection + Settings (Basic & Advanced) modal overlays matching Electron

use rune::{Color, Cx, Drag, El, FileDialogOptions, TextEdit, TextStyle, Transition, Tx, col, el, icon, row, rule, text};
use rune_kit::{ButtonVariant, Switch, TextArea, TextInput};

use opencode_ui::dialog::DialogSize;
use opencode_ui::focus::FocusExt;
use opencode_ui::palette::{Elevate as _, Pal, kit};
use opencode_ui::popup::{self, Item, Menu, MenuButton as _, PopupHost};
use opencode_ui::scroller::{Bar, scroller};
use opencode_ui::widgets::{BODY, BODY_MED, DIALOG_CLOSE, button, dialog_window};

use crate::{DialogKind, InfiniteHost, MODES, format_compact, format_exact, mode_label};

pub(crate) fn scale_alpha(c: Color, pct: u8) -> Color {
    Color {
        a: c.a * (pct as f32 / 100.0),
        ..c
    }
}

/// `p` with every surface colour (grounds, layers, hovers, accents, fields) at `pct` percent, so
/// a translucent window is translucent all the way through: text and icons keep their colour.
pub fn faded_pal(p: &Pal, pct: u8, accent: Option<Color>) -> Pal {
    let mut f = *p;
    if let Some(c) = accent {
        f.accent = c;
        f.accent_hover = c;
    }
    for c in [
        &mut f.bg_base,
        &mut f.bg_deep,
        &mut f.layer1,
        &mut f.layer2,
        &mut f.layer3,
        &mut f.hover,
        &mut f.pressed,
        &mut f.bg_accent,
        &mut f.row_active,
        &mut f.frost,
        &mut f.search_bg,
        &mut f.inline_code_bg,
        &mut f.border,
        &mut f.border_muted,
        &mut f.code_bg,
        &mut f.danger_bg,
        &mut f.danger_border,
        &mut f.lift,
        &mut f.shadow,
        &mut f.shadow_far,
    ] {
        *c = scale_alpha(*c, pct);
    }
    // Solid drop shadows under see-through cards read as dark outlines, so they fade with the cards.
    for s in f.raised.iter_mut().chain(f.floating.iter_mut()).chain(f.overlay.iter_mut()) {
        s.color = scale_alpha(s.color, pct);
    }
    if pct < 100 || accent.is_some() {
        let acc = accent.map_or(0u64, |c| {
            ((u64::from(c.r.to_bits())) << 32)
                ^ u64::from(c.g.to_bits()).rotate_left(13)
                ^ u64::from(c.b.to_bits()).rotate_left(27)
                ^ u64::from(c.a.to_bits()).rotate_left(41)
        });
        // Distinct generation for every (base generation, opacity, accent) so kit(p), region_with,
        // and virtual-row caches invalidate when wallpaper fade or accent changes after boot.
        f.generation = (1u64 << 63)
            | ((u64::from(pct) << 55) ^ p.generation.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ acc);
    }
    f
}

/// [`faded_pal`] for callers that need a `'static` palette, as the window shell does.
/// shortcut: one leaked palette per (theme palette, percent, accent) set, one per color tried; swap for
/// an owned palette if the shell ever stops needing `'static`.
pub fn faded_pal_static(p: &'static Pal, pct: u8, accent: Option<Color>) -> &'static Pal {
    use std::collections::HashMap;
    thread_local! {
        static CACHE: std::cell::RefCell<HashMap<(usize, u64, u8, String), &'static Pal>> = Default::default();
    }
    if pct >= 100 && accent.is_none() {
        return p;
    }
    CACHE.with(|cache| {
        *cache
            .borrow_mut()
            .entry((p as *const Pal as usize, p.generation, pct, format!("{accent:?}")))
            .or_insert_with(|| Box::leak(Box::new(faded_pal(p, pct, accent))))
    })
}

/// [`faded_pal`] returning a cached `Arc<Pal>` for shell callers using `Arc<Pal>`.
pub fn faded_pal_arc(p: std::sync::Arc<Pal>, pct: u8, accent: Option<Color>) -> std::sync::Arc<Pal> {
    use std::{collections::HashMap, sync::Arc};
    thread_local! {
        static CACHE: std::cell::RefCell<HashMap<(usize, u64, u8, String), Arc<Pal>>> = Default::default();
    }
    if pct >= 100 && accent.is_none() {
        return p;
    }
    CACHE.with(|cache| {
        Arc::clone(
            cache
                .borrow_mut()
                .entry((Arc::as_ptr(&p) as usize, p.generation, pct, format!("{accent:?}")))
                .or_insert_with(|| Arc::new(faded_pal(&p, pct, accent))),
        )
    })
}

/// A bar for a percentage: press or drag anywhere on the track to set it.
fn percent_slider<H: InfiniteHost + 'static>(
    p: &Pal,
    key: &str,
    label: &str,
    value: u8,
    min: u8,
    current: fn(&crate::LookSettings) -> u8,
    step: fn(&mut dyn InfiniteHost, i16),
) -> El {
    let span = (100 - min).max(1) as f32;
    let frac = (value.saturating_sub(min) as f32 / span).clamp(0.0, 1.0);
    let track = el()
        .key(format!("{key}-track"))
        .role("slider")
        .label(label.to_owned())
        .grow(1.0)
        .min_w(80.0)
        .h(22.0)
        .center_y()
        .child(
            el().w_full()
                .h(6.0)
                .radius(3.0)
                .fill(p.layer3)
                .child(el().w_frac(frac).h_full().radius(3.0).fill(p.accent)),
        )
        .drag_threshold(0.0)
        .on_drag(move |s: &mut H, d: &mut Drag, tx: &mut Tx| {
            if d.w > 0.0 {
                let target = (min as f32 + (d.x / d.w).clamp(0.0, 1.0) * span).round() as i16;
                let now = current(&s.infinite().look) as i16;
                if target != now {
                    step(s, target - now);
                }
            }
            tx.instant();
        });
    row()
        .key(key.to_owned())
        .w_full()
        .gap(12.0)
        .center_y()
        .child(text(label.to_owned()).font(SMALL).color(p.muted).w(140.0))
        .child(track)
        .child(text(format!("{value}%")).font(SMALL).color(p.text).w(40.0))
}

const TITLE: TextStyle = TextStyle::new(15.0, 530.0).lh(20.0).tracking(-0.13);
const SMALL: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0).tracking(-0.02);
const PILL_TEXT: TextStyle = TextStyle::new(11.5, 450.0).lh(16.0);

fn chip<H: InfiniteHost + 'static>(
    p: &Pal,
    key: &str,
    label: &str,
    active: bool,
    disabled: bool,
    help: &str,
) -> El {
    let fg = if active { p.text } else { p.muted };
    let mut b = row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .h(22.0)
        .px(8.0)
        .radius(6.0)
        .center_y()
        .focus_inset(p)
        .fill(if active { p.bg_accent } else { p.layer2 })
        .child(text(label.to_owned()).font(SMALL).color(fg));
    if !help.is_empty() {
        b = b.help(help.to_owned());
    }
    if disabled {
        b.opacity(0.5)
    } else {
        b.hover(if active { p.bg_accent } else { p.hover })
            .press(p.pressed)
    }
}

fn bar_btn(p: &Pal, key: &str, label: &str, disabled: bool) -> El {
    let b = row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .h(26.0)
        .px(10.0)
        .radius(6.0)
        .center_y()
        .focus_inset(p)
        .fill(p.layer2)
        .child(text(label.to_owned()).font(SMALL).color(p.text));
    if disabled {
        b.opacity(0.5)
    } else {
        b.hover(p.hover).press(p.pressed)
    }
}

fn token_usage_menu(stats: &infinite_core::watch::TokenStats) -> Menu {
    let ip_title = if stats.ip.is_empty() {
        "Current IP".to_string()
    } else {
        format!("IP ({})", stats.ip)
    };
    Menu::new("Token usage")
        .min_width(248.0)
        .item_end(12.0)
        .align(rune::Align::End)
        .item(Item::new("hdr-all", "Total (All-time)").medium().note(format_exact(stats.all_time.total)).detail())
        .item(Item::new("all-in", "Input").note(format_exact(stats.all_time.input)).detail())
        .item(Item::new("all-out", "Output").note(format_exact(stats.all_time.output)).detail())
        .item(Item::new("all-reas", "Reasoning").note(format_exact(stats.all_time.reasoning)).detail())
        .item(Item::new("all-cache", "Cache read").note(format_exact(stats.all_time.cache_read)).detail())
        .separator()
        .item(Item::new("hdr-ip", ip_title).medium().note(format_exact(stats.ip_tokens.total)).detail())
        .item(Item::new("ip-in", "Input").note(format_exact(stats.ip_tokens.input)).detail())
        .item(Item::new("ip-out", "Output").note(format_exact(stats.ip_tokens.output)).detail())
        .item(Item::new("ip-reas", "Reasoning").note(format_exact(stats.ip_tokens.reasoning)).detail())
        .item(Item::new("ip-cache", "Cache read").note(format_exact(stats.ip_tokens.cache_read)).detail())
        .item(Item::new("ip-count", "Tracked IPs").note(format_exact(stats.ip_count)).detail())
        .hug()
}

fn rotation_counter(st: &crate::InfiniteState) -> Option<String> {
    if st.rotation_attempt == 0 {
        return None;
    }
    Some(if st.rotation_budget > 0 && !st.rotate_forever {
        format!("{}/{}", st.rotation_attempt, st.rotation_budget)
    } else {
        format!("#{}", st.rotation_attempt)
    })
}

/// Persistent session header token readout (`Total ... · IP ...`) beside the context ring.
pub fn header_tokens<H: InfiniteHost + PopupHost + 'static>(
    s: &H,
    p: &Pal,
    compact: bool,
) -> El {
    let st = s.infinite();
    let stats = &st.token_stats;
    let all_compact = format_compact(stats.all_time.total);
    let ip_compact = format_compact(stats.ip_tokens.total);
    let label = if compact {
        format!("{all_compact} · {ip_compact}")
    } else {
        format!("Total {all_compact} · IP {ip_compact}")
    };
    let ip_label = if stats.ip.is_empty() {
        "IP".to_string()
    } else {
        format!("IP ({})", stats.ip)
    };
    let tip = format!(
        "Total: {} · {ip_label}: {}",
        format_exact(stats.all_time.total),
        format_exact(stats.ip_tokens.total)
    );
    let open = s.popup().open_at("infinite-tokens");

    row()
        .key("infinite-tokens")
        .role("button")
        .label(tip.clone())
        .help(tip)
        .h(26.0)
        .px(7.0)
        .radius(6.0)
        .center_y()
        .focus_default(p)
        .fill(if open { p.pressed } else { Color::TRANSPARENT })
        .hover(if open { Color::TRANSPARENT } else { p.hover })
        .press(p.pressed)
        .menu_button("infinite-tokens", |s: &mut H, tx: &mut Tx| {
            crate::refresh_tokens_now(s);
            popup::open_live(
                s,
                |s: &H| token_usage_menu(&s.infinite().token_stats),
                "infinite-tokens",
                tx,
                |_, _, _| {},
            );
        })
        .child(text(label).font(PILL_TEXT.features("\"tnum\"")).color(p.faint))
}

/// Bottom control strip mounted inside Rune's main window column.
pub fn bottom_bar<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> El {
    let st = s.infinite();
    let busy = st.busy;
    let show_all = st.show_all_modes;

    let mut modes_row = row()
        .key("infinite-mode-group")
        .shrink()
        .min_w(0.0)
        .flex_wrap()
        .gaps(4.0, 3.0)
        .padding(2.0)
        .radius(8.0)
        .fill(p.layer1)
        .center_y();

    for (id, label, help) in MODES {
        if !show_all && *id != "AUTO" && *id != "NONE" {
            continue;
        }
        let active = st.selected == *id || (*id != "AUTO" && st.selected != "AUTO" && st.mode == *id);
        let choice = (*id).to_string();
        // None cuts in even while another action runs, so it never greys out.
        let locked = busy && *id != "NONE";
        let mut c = chip::<H>(p, &format!("inf-mode-{id}"), label, active, locked, help);
        if !locked {
            c = c.on_press(move |s: &mut H, tx: &mut Tx| {
                tx.instant();
                crate::select_mode(s, choice.clone());
            });
        }
        modes_row = modes_row.child(c);
    }

    let adv_btn = bar_btn(
        p,
        "inf-adv-toggle",
        if show_all { "Fewer" } else { "Advanced" },
        false,
    )
    .help(if show_all {
        "Show only Auto and None".to_string()
    } else {
        "Show every connection mode here, not only in Status".to_string()
    })
    .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        crate::toggle_show_all_modes(s);
    });

    let status_btn = bar_btn(p, "inf-status-btn", "Status", false)
        .help("What works on this computer, and the fix if something does not.".to_string())
        .on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::open_dialog(s, DialogKind::Status);
        });

    // One press, same route, a new exit address: what people reach for when a provider starts
    // answering "limit reached" and the session is still worth keeping.
    let mut new_ip_btn = bar_btn(p, "inf-newip-btn", "Change IP", busy).help(
        "Free limit reached? Same connection, a different IP, checked before it is used. Keeps your chat and your sign-in."
            .to_string(),
    );
    if !busy {
        new_ip_btn = new_ip_btn.on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::new_ip_now(s);
        });
    }

    let auto_on = st.auto_rotate;
    let auto_btn = row()
        .key("inf-auto-toggle")
        .role("button")
        .label("Auto-rotate")
        .help("Rotates the IP when a limit error shows up or the connection drops. Keeps your session.".to_string())
        .h(26.0)
        .px(10.0)
        .radius(6.0)
        .gap(6.0)
        .center_y()
        .focus_inset(p)
        .fill(p.layer2)
        .hover(p.hover)
        .press(p.pressed)
        .on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::toggle_auto_rotate(s);
        })
        .child(
            el().key("inf-auto-dot")
                .size(7.0, 7.0)
                .radius(3.5)
                .fill(if auto_on { p.success } else { p.icon_faint }),
        )
        .child(text("Auto-rotate").font(SMALL).color(p.text));

    let agents_md_btn = bar_btn(p, "inf-agents-md-btn", "Auto JB", false)
        .help("Auto JB: a custom project instruction set every request carries, with bundled and saved presets.".to_string())
        .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        crate::open_dialog(s, DialogKind::AgentsMd);
    });

    let settings_btn = bar_btn(p, "inf-settings-btn", "Settings", false)
        .help("Connection options, appearance and window size.".to_string())
        .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        crate::open_dialog(s, DialogKind::SettingsBasic);
    });

    let active_busy = busy || st.bg_rotating;
    let dot_color = if active_busy {
        p.warning
    } else if st.status_ok == Some(false) {
        p.danger
    } else {
        p.success
    };
    // Under Auto the bar names the route Auto found: "Auto · WARP", as the Electron bar does.
    let mode_text = if st.selected == "AUTO" {
        format!("Auto · {}", mode_label(&st.mode))
    } else {
        mode_label(&st.mode).to_string()
    };
    // shortcut: told apart by the message `select_mode` / `fix_connection` set; a mode switch
    // connects, only a rotation changes the IP. Upgrade to a field when more busy kinds appear.
    let busy_word = if st.status_message.starts_with("Switching connection")
        || st.status_message == "Finding a working route…"
    {
        "Connecting…".to_string()
    } else if let Some(cnt) = rotation_counter(st) {
        if st.status_message.starts_with("Testing ") {
            format!("Testing IP ({cnt})…")
        } else {
            format!("Changing IP ({cnt})…")
        }
    } else {
        "Changing IP…".to_string()
    };
    let summary = if st.verbose_status {
        let mut parts = vec![mode_text];
        if !st.current_ip.is_empty() {
            parts.push(format!("IP {}", st.current_ip));
        }
        if !st.status_message.is_empty() {
            parts.push(st.status_message.clone());
        } else if active_busy {
            parts.push(busy_word);
        }
        parts.join(" · ")
    } else {
        // Short status: the mode and one word, no IP (verbose carries it), like the Electron bar.
        let state_word = if active_busy {
            busy_word.as_str()
        } else if st.status_ok == Some(false) {
            "Not connected"
        } else if st.mode == "NONE" {
            // No route of the app is on; "Working" read as busy.
            "Direct"
        } else {
            "Connected"
        };
        format!("{mode_text} · {state_word}")
    };

    let status_pill = row()
        .key("infinite-bar-status")
        .gap(6.0)
        .center_y()
        .shrink()
        .min_w(0.0)
        .child(el().key("infinite-status-dot").size(8.0, 8.0).radius(4.0).fill(dot_color))
        .child(text(summary).font(SMALL).color(p.faint).truncate().shrink());

    // Push status to the right edge of its flex line (`ms-auto` equivalent) while allowing it
    // to wrap onto its own trailing row when remaining horizontal space falls below 140pt.
    let status_slot = row()
        .key("infinite-bar-status-slot")
        .grow(1.0)
        .min_w(140.0)
        .justify_end()
        .center_y()
        .child(status_pill);

    let content = row()
        .key("infinite-bar-row")
        .w_full()
        .min_h(34.0)
        .px(12.0)
        .py(6.0)
        .gaps(6.0, 8.0)
        .flex_wrap()
        .center_y()
        .fill(if p.bg_deep.a < 0.99 { Color::TRANSPARENT } else { p.bg_deep })
        .child(modes_row)
        .child(adv_btn)
        .child(status_btn)
        .child(new_ip_btn)
        .child(auto_btn)
        .child(agents_md_btn)
        .child(settings_btn)
        .child(status_slot);

    col()
        .key("infinite-bar")
        .w_full()
        .child(rule(0.5, p.border_muted))
        .child(content)
}

/// Renders Connection, Providers, or Settings (Basic / Advanced / Personalization) modals matching Electron.
pub fn dialog_layer<H: InfiniteHost + 'static>(s: &H, p: &Pal, cx: &Cx<H>) -> Vec<El> {
    let kind = s.infinite().dialog;
    if kind == DialogKind::Closed {
        return Vec::new();
    }
    let st = s.infinite();
    // Every surface in the window follows its opacity (cards, tabs, buttons, fields), not only
    // the window's own ground.
    let faded = faded_pal(p, st.look.dialog_opacity, crate::parse_hex_color(&st.look.accent_color));
    let p = &faded;
    let win = dialog_window(cx, s.zoom());
    let is_settings = matches!(
        kind,
        DialogKind::SettingsBasic | DialogKind::SettingsAdvanced | DialogKind::Personalization
    );
    let max_w = (win[0] - 48.0).max(420.0);
    let max_h = (win[1] - 48.0).max(320.0);
    let w = if is_settings {
        st.look.modal_w.min(max_w).max(420.0)
    } else {
        DialogSize::Large.width(win[0]).min(max_w).max(480.0)
    };
    let h = if is_settings {
        st.look.modal_h.min(max_h).max(320.0)
    } else {
        DialogSize::Large.height(win[1]).min(max_h).max(420.0)
    };

    let (title, subtitle) = match kind {
        DialogKind::Status => (
            "Connection",
            "What works on this computer. Fix connection tries them in order and leaves the best one in place.",
        ),
        DialogKind::Providers => (
            "Providers",
            "DeepAI signs in with your DeepAI account. OmniRoute accepts a local or remote OpenAI-compatible URL and its API key. Both stay on this computer.",
        ),
        DialogKind::SettingsBasic | DialogKind::SettingsAdvanced | DialogKind::Personalization => (
            "Settings",
            "Connection and appearance. Basic has what most people need.",
        ),
        DialogKind::AgentsMd => (
            "AGENTS.md",
            "The instruction set every request carries while it is on. Presets and the active set stay on this computer.",
        ),
        DialogKind::Closed => ("", ""),
    };

    let header = row()
        .key("inf-dialog-head")
        .w_full()
        .px(24.0)
        .pt(20.0)
        .pb(12.0)
        .gap(12.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(title.to_owned()).font(TITLE).color(p.text))
                .child(text(subtitle.to_owned()).font(SMALL).color(p.faint).w_full().wrap()),
        )
        .child(
            row()
                .key("inf-dialog-close")
                .role("button")
                .label("Close")
                .size(28.0, 28.0)
                .radius(6.0)
                .center()
                .hover(p.hover)
                .press(p.pressed)
                .on_press(|s: &mut H, tx: &mut Tx| crate::close_dialog(s, tx))
                .child(icon(&DIALOG_CLOSE, 16.0).color(p.icon_muted)),
        );

    let tab_btn = |id: DialogKind, label: &str| {
        let active = st.dialog == id;
        row()
            .key(format!("inf-tab-{label}"))
            .role("button")
            .h(32.0)
            .px(18.0)
            .radius(10.0)
            .center_y()
            .fill(if active { p.bg_accent } else { Color::TRANSPARENT })
            .hover(if active { p.bg_accent } else { p.hover })
            .on_press(move |s: &mut H, tx: &mut Tx| {
                tx.instant();
                crate::open_dialog(s, id);
            })
            .child(text(label.to_owned()).font(BODY).color(if active { p.text } else { p.muted }))
    };

    let mut card = col()
        .key("infinite-dialog-card")
        .w(w)
        .h(h)
        .radius(14.0)
        .fill(p.bg_base)
        .elevate(p.overlay)
        .border(0.5, p.border_muted)
        .clip_soft(0.0)
        .modal(true, |s: &mut H| crate::close_dialog(s, &mut Tx::default()))
        .child(header);

    if is_settings {
        let mut pill = row()
            .key("inf-settings-tabs")
            .padding(4.0)
            .gap(4.0)
            .radius(14.0)
            .fill(p.layer1)
            .border(0.5, p.border_muted)
            .child(tab_btn(DialogKind::SettingsBasic, "Basic"));
        if st.show_all_modes {
            pill = pill.child(tab_btn(DialogKind::SettingsAdvanced, "Advanced"));
        }
        pill = pill.child(tab_btn(DialogKind::Personalization, "Personalization"));
        card = card.child(row().w_full().px(24.0).pb(12.0).pt(4.0).child(pill));
    }

    let body_content = match kind {
        DialogKind::Status => status_body(s, p),
        DialogKind::SettingsBasic => basic_settings_body(s, p),
        DialogKind::SettingsAdvanced => advanced_settings_body(s, p),
        DialogKind::Providers => providers_body(s, p),
        DialogKind::Personalization => personalization_body(s, p),
        DialogKind::AgentsMd => agents_md_body(s, p),
        DialogKind::Closed => col(),
    };
    let scroll = scroller("inf-dialog-scroll")
        .bar(Bar::MenuScroll)
        .build::<H>(
            p,
            col().w_full().grow(1.0).shrink().min_h(0.0),
            col().w_full().px(24.0).pb(24.0).pt(4.0).child(body_content),
        );

    card = card.child(scroll);

    let scrim = el()
        .key("infinite-dialog-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(p.scrim)
        .transition(Transition::none());
    let modal = col()
        .key("infinite-dialog-modal")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .transition(Transition::none())
        .child(card)
        .raise();
    vec![scrim, modal]
}

fn card_box(p: &Pal, key: &str, title: &str, hint: &str, inner: El) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .padding(18.0)
        .gap(14.0)
        .radius(14.0)
        .fill(p.layer1)
        .border(0.5, p.border_muted)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(text(title.to_owned()).font(BODY_MED).color(p.text))
                .children((!hint.is_empty()).then(|| text(hint.to_owned()).font(SMALL).color(p.faint).w_full().wrap())),
        )
        .child(inner)
}

fn toggle_row<H: InfiniteHost + 'static>(
    p: &Pal,
    key: &str,
    title: &str,
    hint: &str,
    checked: bool,
    on_toggle: impl Fn(&mut H, &mut Tx) + 'static,
) -> El {
    let sw = Switch::new(checked)
        .web()
        .label(title.to_owned())
        .hide_label()
        .on_toggle_tx(on_toggle)
        .build(&kit(p));
    row()
        .key(key.to_owned())
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(16.0)
        .radius(10.0)
        .fill(p.layer2)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title.to_owned()).font(BODY_MED).color(p.text))
                .children((!hint.is_empty()).then(|| text(hint.to_owned()).font(SMALL).color(p.faint).w_full().wrap())),
        )
        .child(sw)
}

fn checkbox_row<H: InfiniteHost + 'static>(
    p: &Pal,
    key: &str,
    label: &str,
    checked: bool,
    on_press: impl Fn(&mut H, &mut Tx) + 'static,
) -> El {
    const CHECK_ICON: rune::Icon = rune::Icon {
        name: "infinite-check",
        view: 12.0,
        body: r#"<path d="M2.5 6.2L5 8.7L9.5 3.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
    };
    let checkbox_box = el()
        .size(18.0, 18.0)
        .radius(4.0)
        .center()
        .fill(if checked { p.bg_accent } else { Color::TRANSPARENT })
        .border(1.0, if checked { p.bg_accent } else { p.border_muted })
        .children(checked.then(|| icon(&CHECK_ICON, 12.0).color(p.text)));

    row()
        .key(key.to_owned())
        .role("button")
        .gap(8.0)
        .center_y()
        .focus_inset(p)
        .hover(p.hover)
        .press(p.pressed)
        .px(6.0)
        .py(4.0)
        .radius(6.0)
        .on_press(on_press)
        .child(checkbox_box)
        .child(text(label.to_owned()).font(BODY).color(p.text))
}

fn status_dot_note(p: &Pal, ok: bool, msg: &str) -> El {
    row()
        .gap(8.0)
        .center_y()
        .child(
            el().size(8.0, 8.0)
                .radius(4.0)
                .fill(if ok { p.success } else { p.danger }),
        )
        .child(text(msg.to_owned()).font(SMALL).color(p.muted).wrap())
}

fn status_body<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> El {
    let st = s.infinite();
    let busy = st.busy;

    let fix_btn = chip::<H>(p, "inf-conn-fix", "Fix connection", true, busy, "")
        .on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::fix_connection(s);
        });
    let stop_btn = chip::<H>(
        p,
        "inf-conn-stop",
        "Stop",
        false,
        false,
        "Stops the running connection change so another WARP, Tor or proxy can be chosen without waiting for the four-minute lock.",
    )
    .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        crate::stop_connection_lock(s);
    });
    let copy_btn = chip::<H>(
        p,
        "inf-status-copy",
        "Copy diagnostics",
        false,
        false,
        "Copies the mode, the options and this route list as text, ready to paste in a report.",
    )
    .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        let text = crate::diagnostics_text(s.infinite());
        tx.copy_rich(rune::ClipboardContent::new(text));
        let st = s.infinite_mut();
        st.status_message = "Diagnostics copied.".into();
        st.status_ok = Some(true);
    });

    let mut top_row = row()
        .key("inf-status-actions")
        .w_full()
        .gap(10.0)
        .wrap()
        .center_y()
        .child(fix_btn)
        .child(stop_btn)
        .child(copy_btn);
    if !st.status_message.is_empty() {
        let ok = st.status_ok != Some(false);
        top_row = top_row.child(
            text(st.status_message.clone())
                .font(BODY)
                .color(if ok { p.muted } else { p.danger })
                .wrap(),
        );
    }

    let mut routes_col = col().key("inf-route-list").w_full().gap(8.0);
    for r in &st.routes {
        if r.advanced && !st.show_all_modes {
            continue;
        }
        let active = st.mode == r.id;
        let id = r.id.clone();
        let mut head = row()
            .gap(8.0)
            .center_y()
            .child(text(r.label.clone()).font(BODY_MED).color(p.text));
        if active {
            head = head.child(text("in use").font(SMALL).color(p.success));
        }
        let action = if active {
            el()
        } else if r.ready {
            button("Use", ButtonVariant::Ghost)
                .disabled(busy)
                .on_press(move |s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    crate::select_mode(s, id.clone());
                })
                .build(&kit(p))
        } else if matches!(r.id.as_str(), "MULLVAD" | "WINDSCRIBE" | "PSIPHON" | "LANTERN") {
            // A missing program is not fixed in Settings: the row says why instead.
            text("Not installed").font(SMALL).color(p.faint)
        } else {
            // The route settings (SOCKS5 list, WARP engine) live on the Advanced tab.
            button("Settings", ButtonVariant::Ghost)
                .on_press(|s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    crate::open_dialog(s, DialogKind::SettingsAdvanced);
                })
                .build(&kit(p))
        };
        routes_col = routes_col.child(
            row()
                .key(format!("inf-diag-{}", r.id))
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .radius(12.0)
                .fill(p.layer1)
                .border(0.5, p.border_muted)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(head)
                        .child(text(r.detail.clone()).font(SMALL).color(p.faint).w_full().wrap()),
                )
                .child(action),
        );
    }

    let mut out = col()
        .key("inf-status-body")
        .w_full()
        .gap(18.0)
        .child(top_row)
        .child(routes_col);
    if !st.show_all_modes {
        out = out.child(
            text("More options (your own proxies, SOCKS5, Psiphon, Lantern, URnetwork, Mullvad, Windscribe) show with Settings, Advanced mode.")
                .font(SMALL)
                .color(p.faint)
                .w_full()
                .wrap(),
        );
    }
    out
}

fn basic_settings_body<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> El {
    let st = s.infinite();
    let busy = st.busy;

    let mut history_col = col().key("inf-history-list").w_full().gap(4.0);
    if st.history.is_empty() {
        history_col = history_col.child(text("No changes yet.").font(SMALL).color(p.faint));
    } else {
        for (idx, h) in st.history.iter().enumerate() {
            let outcome = if h.ok { "ok" } else { "failed" };
            let ip_part = if h.ip.is_empty() { String::new() } else { format!(" · IP {}", h.ip) };
            history_col = history_col.child(
                text(format!("{} · {} · {}{}", h.time_label, h.mode, outcome, ip_part))
                    .key(format!("inf-hist-{idx}"))
                    .font(SMALL)
                    .color(if h.ok { p.muted } else { p.danger }),
            );
        }
    }

    let mut country_row = row()
        .w_full()
        .gap(10.0)
        .wrap()
        .center_y()
        .child(
            TextInput::new(&st.country_input)
                .placeholder("Any")
                .label("Country")
                .width(Some(96.0))
                .height(34.0)
                .on_edit(|s: &mut H| &mut s.infinite_mut().country_input)
                .build(&kit(p)),
        )
        .child(
            button("Save", ButtonVariant::Ghost)
                .disabled(busy)
                .on_press(|s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    crate::save_country(s);
                })
                .build(&kit(p)),
        );
    if let Some(note) = &st.country_note {
        country_row = country_row.child(text(note.clone()).font(SMALL).color(p.muted));
    }

    let attempts_row = row()
        .w_full()
        .gap(10.0)
        .wrap()
        .center_y()
        .child(
            TextInput::new(&st.attempts_input)
                .placeholder("15")
                .label("Attempts")
                .width(Some(80.0))
                .height(34.0)
                .disabled(st.rotate_forever)
                .on_edit(|s: &mut H| &mut s.infinite_mut().attempts_input)
                .build(&kit(p)),
        )
        .child(text("IPs to try per rotation").font(SMALL).color(p.muted))
        .child(
            button("Save", ButtonVariant::Ghost)
                .disabled(busy || st.rotate_forever)
                .on_press(|s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    crate::save_text_options(s);
                })
                .build(&kit(p)),
        );

    let rotate_forever_btn = checkbox_row::<H>(
        p,
        "inf-cb-rotate-forever",
        "Rotate until it works",
        st.rotate_forever,
        |s, tx| {
            tx.instant();
            crate::toggle_rotate_forever(s);
        },
    );

    let stop_forever_btn = button("Stop", ButtonVariant::Ghost)
        .on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::stop_rotate_forever_now(s);
        })
        .build(&kit(p));

    let mut rotate_forever_row = row()
        .key("inf-rotate-forever-row")
        .w_full()
        .gap(12.0)
        .wrap()
        .center_y()
        .child(rotate_forever_btn)
        .child(stop_forever_btn);
    if let Some(note) = &st.rotate_forever_note {
        rotate_forever_row = rotate_forever_row.child(text(note.clone()).font(SMALL).color(p.muted).wrap());
    }

    let attempts_col = col()
        .key("inf-attempts-col")
        .w_full()
        .gap(10.0)
        .child(attempts_row)
        .child(rotate_forever_row);

    let mut goal_recovery_col = col()
        .key("inf-goal-recovery-col")
        .w_full()
        .gap(8.0)
        .child(checkbox_row::<H>(
            p,
            "inf-cb-auto-resume-goal",
            "Auto-resume goal on free limit",
            st.auto_resume_goal,
            |s, tx| {
                tx.instant();
                crate::toggle_auto_resume_goal(s);
            },
        ));
    if let Some(note) = &st.auto_resume_goal_note {
        goal_recovery_col = goal_recovery_col.child(text(note.clone()).font(SMALL).color(p.muted).wrap());
    }


    let mut reset_row = row().w_full().gap(12.0).wrap().center_y().child(
        button("Restore defaults", ButtonVariant::Ghost)
            .disabled(busy)
            .on_press(|s: &mut H, tx: &mut Tx| {
                tx.instant();
                crate::restore_defaults_now(s);
            })
            .build(&kit(p)),
    );
    if let Some((ok, msg)) = &st.reset_note {
        reset_row = reset_row.child(status_dot_note(p, *ok, msg));
    }

    col()
        .key("inf-basic-body")
        .w_full()
        .gap(18.0)
        .child(card_box(
            p,
            "inf-card-modes",
            "Advanced mode",
            "Off: only Auto and None show in the bottom bar.",
            toggle_row::<H>(
                p,
                "inf-t-all",
                "Show every connection",
                "Adds WARP, Tor, Proxy, SOCKS5, Psiphon, Lantern, URnetwork, Mullvad and Windscribe, plus the Advanced tab.",
                st.show_all_modes,
                |s, tx| {
                    tx.instant();
                    crate::toggle_show_all_modes(s);
                },
            ),
        ))
        .child(card_box(
            p,
            "inf-card-country",
            "Exit country",
            "Two letters, like ES or DE, for proxies from that country. Leave empty for any country.",
            country_row,
        ))
        .child(card_box(
            p,
            "inf-card-speed",
            "Speed",
            "Fast mode sends \"continue\" as soon as the IP changes, without checking it first: about 3 to 4 s instead of about 7 s. If the new IP is already limited, the chat hits the limit again and rotates again.",
            toggle_row::<H>(
                p,
                "inf-t-fast",
                "Fast mode",
                "",
                st.fast_rotate,
                |s, tx| {
                    tx.instant();
                    crate::toggle_fast_rotate(s);
                },
            ),
        ))
        .child(card_box(
            p,
            "inf-card-attempts",
            "Auto-rotate attempts",
            "How many new IPs Auto-rotate tries, each checked on a temporary session, before it stops and tells you. More attempts find a free IP more often but can take longer. 15 to 50, default 15 — or check Rotate until it works.",
            attempts_col,
        ))
        .child(card_box(
            p,
            "inf-card-goal-recovery",
            "Goal recovery",
            "Off by default. Resumes a paused /goal after Auto-rotate finds a working IP only when it paused from \"Free usage limit reached\". Manual pauses, stops, and other errors stay paused.",
            goal_recovery_col,
        ))
        .child(card_box(
            p,
            "inf-card-history",
            "Recent connection changes",
            "The last ten changes on this computer. Nothing is sent anywhere.",
            history_col,
        ))
        .child(card_box(
            p,
            "inf-card-reset",
            "Reset",
            "Puts back the free proxy list, turns Auto-rotate on and Fast mode off, and removes your background and text color.",
            reset_row,
        ))
        .child(card_box(
            p,
            "inf-card-verbose",
            "Status detail",
            "The text in the bottom-right corner of the bottom bar.",
            toggle_row::<H>(
                p,
                "inf-t-verbose",
                "Full detail",
                "On: IP, timings and what was resumed. Off: the connection and a one-word state.",
                st.verbose_status,
                |s, tx| {
                    tx.instant();
                    crate::toggle_verbose_status(s);
                },
            ),
        ))
        .child(card_box(
            p,
            "inf-card-dictate",
            "Voice dictation",
            "Windows voice typing (Win+H) inside the message box. Press Enter yourself to send.",
            toggle_row::<H>(
                p,
                "inf-t-dictate",
                "Microphone next to Send",
                "Talk and your words are typed into the message you are writing.",
                st.win_dictation,
                |s, tx| {
                    tx.instant();
                    crate::toggle_win_dictation(s);
                },
            ),
        ))
}

fn advanced_settings_body<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> El {
    let st = s.infinite();
    let busy = st.busy;

    let mut warp_col = col().key("inf-warp-engine-col").w_full().gap(10.0);
    for (val, title, hint) in [
        ("auto", "Automatic", "The Cloudflare app when it is installed, the built-in tunnel otherwise."),
        ("builtin", "Built into OpenCode", "Nothing to install: the tunnel registers itself and changes the IP on rotation."),
        ("client", "Cloudflare app", "Uses the installed WARP client and its proxy on port 40000; falls back to the built-in tunnel if it is absent."),
    ] {
        let active = st.warp_engine == val;
        let engine = val;
        warp_col = warp_col.child(
            row()
                .key(format!("inf-warp-{val}"))
                .role("button")
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .radius(10.0)
                .fill(p.layer2)
                .hover(p.hover)
                .press(p.pressed)
                .on_press(move |s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    crate::set_warp_engine(s, engine);
                })
                .child(
                    el().size(16.0, 16.0)
                        .mt(2.0)
                        .radius(8.0)
                        .fill(if active { p.bg_accent } else { Color::TRANSPARENT })
                        .border(1.0, if active { p.bg_accent } else { p.border_muted }),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(title.to_owned()).font(BODY_MED).color(p.text))
                        .child(text(hint.to_owned()).font(SMALL).color(p.faint).w_full().wrap()),
                ),
        );
    }
    warp_col = warp_col.child(toggle_row::<H>(
        p,
        "inf-t-warp-stable",
        "Reinforced WARP for restrictive networks",
        "Fixes WARP dropping on some Wi-Fi networks: more Cloudflare endpoints, safe MTU, and key recovery. Off keeps the previous behavior.",
        st.warp_stable,
        |s, tx| {
            tx.instant();
            crate::toggle_warp_stable(s);
        },
    ));
    if let Some(note) = &st.warp_note {
        warp_col = warp_col.child(text(note.clone()).font(SMALL).color(p.muted).wrap());
    }

    let proxy_file_btn = button("Choose file…", ButtonVariant::Ghost)
        .disabled(busy)
        .on_press(|_s: &mut H, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: "Select proxy list (.txt, .csv, .list)".into(),
                ..Default::default()
            }
            .filter("Proxy lists", &["txt", "csv", "list"]);
            tx.open_file(options, |s: &mut H, result, _| {
                if let Ok(Some(path)) = result {
                    crate::load_proxy_file(s, &path);
                }
            });
        })
        .build(&kit(p));

    let fetch_url_btn = button("Add", ButtonVariant::Ghost)
        .disabled(busy || st.proxy_url_input.text.trim().is_empty())
        .on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::fetch_proxy_url(s);
        })
        .build(&kit(p));

    let proxy_save_btn = chip::<H>(p, "inf-proxy-save", "Save", true, busy, "").on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        crate::save_proxies_section(s);
    });
    let free_list_btn = button("Use free list", ButtonVariant::Ghost)
        .disabled(busy)
        .on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::use_free_proxy_list(s);
        })
        .build(&kit(p));

    let mut proxy_actions = row().w_full().gap(10.0).wrap().center_y().child(proxy_save_btn).child(free_list_btn);
    if let Some((ok, msg)) = &st.proxy_note {
        proxy_actions = proxy_actions.child(status_dot_note(p, *ok, msg));
    }

    let mut rotate_actions = row().w_full().gap(10.0).wrap().center_y().child(
        chip::<H>(p, "inf-rot-save", "Save", true, busy, "").on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::save_rotate_url_section(s);
        }),
    );
    if let Some(msg) = &st.rotate_url_note {
        rotate_actions = rotate_actions.child(text(msg.clone()).font(SMALL).color(p.faint));
    }

    let mut socks_actions = row().w_full().gap(10.0).wrap().center_y().child(
        chip::<H>(p, "inf-socks-save", "Save", true, busy, "").on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::save_socks_section(s);
        }),
    );
    if let Some(msg) = &st.socks_note {
        socks_actions = socks_actions.child(text(msg.clone()).font(SMALL).color(p.muted));
    }

    let used_ips_actions = row()
        .w_full()
        .gap(10.0)
        .wrap()
        .center_y()
        .child(
            button(
                format!(
                    "Forget {} used {}",
                    st.burned_count,
                    if st.burned_count == 1 { "IP" } else { "IPs" }
                ),
                ButtonVariant::Ghost,
            )
            .disabled(busy || st.burned_count == 0)
            .on_press(|s: &mut H, tx: &mut Tx| {
                tx.instant();
                crate::clear_burned_now(s);
            })
            .build(&kit(p)),
        );

    let mut vpn_actions = row().w_full().gap(10.0).wrap().center_y().child(
        chip::<H>(p, "inf-vpn-save", "Save", true, busy, "").on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::save_vpn_section(s);
        }),
    );
    if let Some(msg) = &st.vpn_note {
        vpn_actions = vpn_actions.child(text(msg.clone()).font(SMALL).color(p.faint));
    }

    col()
        .key("inf-advanced-body")
        .w_full()
        .gap(18.0)
        .child(card_box(
            p,
            "inf-card-warp",
            "WARP",
            "Two ways to reach Cloudflare: their app, or the tunnel that ships inside OpenCode.",
            warp_col,
        ))
        .child(card_box(
            p,
            "inf-card-proxies",
            "Proxies",
            "One proxy or a whole list: host:port, host:port:user:password or http://user:password@host:port, separated by lines, spaces or commas. HTTP proxies only; SOCKS5 goes in its own box below. A rotating proxy goes in the list too. Empty means the free list. Used by the Proxy choice in the bottom bar.",
            col()
                .w_full()
                .gap(12.0)
                .child(text("From a file").font(BODY_MED).color(p.text))
                .child(row().gap(10.0).center_y().child(proxy_file_btn).child(text(".txt, .csv or .list, one proxy per line").font(SMALL).color(p.faint)))
                .child(text("From a URL").font(BODY_MED).color(p.text))
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            col().grow(1.0).min_w(0.0).child(
                                TextInput::new(&st.proxy_url_input)
                                    .placeholder("https://example.com/proxies.txt  or  http://host:3128")
                                    .label("Proxy list URL")
                                    .width(None)
                                    .height(34.0)
                                    .on_edit(|s: &mut H| &mut s.infinite_mut().proxy_url_input)
                                    .build(&kit(p)),
                            ),
                        )
                        .child(fetch_url_btn),
                )
                .child(text("Your list").font(BODY_MED).color(p.text))
                .child(
                    TextInput::new(&st.proxy_input)
                        .placeholder("127.0.0.1:8080\nhttp://user:password@host:3128")
                        .label("Your proxy list")
                        .width(None)
                        .height(92.0)
                        .on_edit(|s: &mut H| &mut s.infinite_mut().proxy_input)
                        .build(&kit(p)),
                )
                .child(proxy_actions)
                .child(text("With a list, Auto-rotate moves to another proxy of it. A single proxy cannot change the IP unless the provider rotates it.").font(SMALL).color(p.faint).w_full().wrap())
                .child(rule(0.5, p.border_muted))
                .child(text("Change-IP URL (optional)").font(BODY_MED).color(p.text))
                .child(text("Some providers change the IP when a URL is opened. Leave empty if your proxy already changes the IP per request.").font(BODY).color(p.muted).w_full().wrap())
                .child(
                    TextInput::new(&st.rotate_url_input)
                        .placeholder("https://provider.example/rotate?key=…")
                        .label("Change IP URL")
                        .width(None)
                        .height(34.0)
                        .on_edit(|s: &mut H| &mut s.infinite_mut().rotate_url_input)
                        .build(&kit(p)),
                )
                .child(rotate_actions),
        ))
        .child(card_box(
            p,
            "inf-card-socks",
            "SOCKS5 servers",
            "What the SOCKS5 choice in the bottom bar connects through: host:port, host:port:user:password, socks5://host:port or socks5://user:password@host:port, one per line. They are only reachable from this computer.",
            col()
                .w_full()
                .gap(10.0)
                .child(
                    TextInput::new(&st.socks_input)
                        .placeholder("host:port\nsocks5://user:password@host:1080")
                        .label("SOCKS5 servers")
                        .width(None)
                        .height(78.0)
                        .on_edit(|s: &mut H| &mut s.infinite_mut().socks_input)
                        .build(&kit(p)),
                )
                .child(socks_actions),
        ))
        .child(card_box(
            p,
            "inf-card-used-ips",
            "Used IPs",
            "Moving to another route when this one runs out of clean IPs is what Auto does.",
            col()
                .w_full()
                .gap(10.0)
                .child(used_ips_actions)
                .child(text("A rotation never hands out an IP this run already used. Short lists start over on their own once every entry was used; forget them here to allow a known good one right away.").font(SMALL).color(p.muted).w_full().wrap()),
        ))
        .child(card_box(
            p,
            "inf-card-vpn",
            "VPN locations",
            "Mullvad or Windscribe locations to switch between, separated by commas. Empty means the defaults.",
            col()
                .w_full()
                .gap(10.0)
                .child(
                    TextInput::new(&st.vpn_locations_input)
                        .placeholder("Mullvad: se, de, nl   Windscribe: US-East, UK")
                        .label("VPN locations")
                        .width(None)
                        .height(34.0)
                        .on_edit(|s: &mut H| &mut s.infinite_mut().vpn_locations_input)
                        .build(&kit(p)),
                )
                .child(vpn_actions),
        ))
}

fn providers_body<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> El {
    let st = s.infinite();
    let busy = st.providers_busy;
    let prov = &st.provider_status;
    let deep_listed = prov["deepai"].as_bool() == Some(true);
    let deep_key = prov["deepaiKey"].as_bool() == Some(true);
    let omni_listed = prov["omniroute"].as_bool() == Some(true);
    let omni_key = prov["omnirouteKey"].as_bool() == Some(true);

    let deep_label = if !deep_listed {
        "not listed"
    } else if deep_key {
        "connected"
    } else {
        "listed — sign in"
    };
    let omni_label = if !omni_listed {
        "not listed"
    } else if omni_key {
        "configured"
    } else {
        "listed — add a key"
    };

    let login_btn = chip::<H>(
        p,
        "inf-prov-login",
        if busy {
            "Waiting for DeepAI…"
        } else if deep_key {
            "Sign in again"
        } else {
            "Login with DeepAI"
        },
        true,
        busy,
        "",
    )
    .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        crate::providers_login_deepai(s);
    });

    let manual_btn = button(
        if st.deepai_manual_key { "Hide API key" } else { "Use an API key instead" },
        ButtonVariant::Ghost,
    )
    .disabled(busy)
    .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        s.infinite_mut().deepai_manual_key = !s.infinite().deepai_manual_key;
    })
    .build(&kit(p));

    let save_btn = chip::<H>(
        p,
        "inf-prov-save",
        if busy { "Saving…" } else { "Save providers" },
        true,
        busy,
        "",
    )
    .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        crate::providers_save_now(s);
    });

    let mut deep_col = col()
        .w_full()
        .gap(10.0)
        .child(row().gap(10.0).wrap().child(login_btn).child(manual_btn));
    if st.deepai_manual_key {
        deep_col = deep_col.child(
            TextInput::new(&st.deepai_key_input)
                .secure()
                .placeholder(if deep_key { "Leave empty to keep the saved key" } else { "DeepAI API key" })
                .label("DeepAI API key")
                .width(None)
                .height(34.0)
                .on_edit(|s: &mut H| &mut s.infinite_mut().deepai_key_input)
                .build(&kit(p)),
        );
    }

    let mut bottom_row = row().w_full().gap(12.0).wrap().center_y().child(save_btn);
    if let Some((ok, msg)) = &st.providers_note {
        bottom_row = bottom_row.child(
            text(msg.clone())
                .font(BODY)
                .color(if *ok { p.muted } else { p.danger })
                .wrap(),
        );
    }

    col()
        .key("inf-providers-body")
        .w_full()
        .gap(18.0)
        .child(card_box(
            p,
            "inf-prov-deepai",
            &format!("DeepAI  ·  {deep_label}"),
            "Sign in with your DeepAI account. The browser opens DeepAI, you approve access, and this window saves the resulting account key automatically. No API key is needed.",
            deep_col,
        ))
        .child(card_box(
            p,
            "inf-prov-omniroute",
            &format!("OmniRoute  ·  {omni_label}"),
            "Put any OpenAI-compatible address: a local OmniRoute such as http://127.0.0.1:20128/v1 or a server. When you save, the app asks that address for its real model list and stores it.",
            col()
                .w_full()
                .gap(10.0)
                .child(
                    TextInput::new(&st.omniroute_url_input)
                        .placeholder("http://127.0.0.1:20128/v1")
                        .label("OmniRoute URL")
                        .width(None)
                        .height(34.0)
                        .on_edit(|s: &mut H| &mut s.infinite_mut().omniroute_url_input)
                        .build(&kit(p)),
                )
                .child(
                    TextInput::new(&st.omniroute_key_input)
                        .secure()
                        .placeholder(if omni_key { "Leave empty to keep the saved key" } else { "OmniRoute API key" })
                        .label("OmniRoute API key")
                        .width(None)
                        .height(34.0)
                        .on_edit(|s: &mut H| &mut s.infinite_mut().omniroute_key_input)
                        .build(&kit(p)),
                ),
        ))
        .child(bottom_row)
}

fn color_row<H: InfiniteHost + 'static>(
    p: &Pal,
    key: &str,
    label: &str,
    saved: &str,
    empty_desc: &str,
    filled_desc: &str,
    edit: &rune::TextEdit,
    on_edit: fn(&mut H) -> &mut rune::TextEdit,
    on_swatch: fn(&mut H, &str),
    on_apply: fn(&mut H),
    on_reset: fn(&mut H),
) -> El {
    let mut swatches = row().w_full().gap(6.0).wrap().center_y();
    for (name, hex) in [
        ("White", "#ffffff"),
        ("Gray", "#a1a1aa"),
        ("Red", "#ef4444"),
        ("Orange", "#f97316"),
        ("Amber", "#f59e0b"),
        ("Green", "#22c55e"),
        ("Blue", "#3b82f6"),
        ("Violet", "#8b5cf6"),
        ("Pink", "#ec4899"),
        ("Charcoal", "#18181b"),
    ] {
        let active = saved.eq_ignore_ascii_case(hex);
        let fill_c = crate::parse_hex_color(hex).unwrap_or(p.accent);
        swatches = swatches.child(
            el().key(format!("{key}-{hex}"))
                .role("button")
                .label(name)
                .size(22.0, 22.0)
                .radius(6.0)
                .fill(fill_c)
                .border(if active { 2.0 } else { 0.5 }, if active { p.accent } else { p.border_muted })
                .on_press(move |s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    on_swatch(s, hex);
                }),
        );
    }
    let desc = if saved.is_empty() {
        empty_desc.to_string()
    } else {
        filled_desc.replace("{color}", saved)
    };
    col()
        .key(key.to_owned())
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    col().grow(1.0).min_w(0.0).child(
                        TextInput::new(edit)
                            .placeholder("#rrggbb")
                            .label(label.to_owned())
                            .width(None)
                            .height(34.0)
                            .on_edit(on_edit)
                            .build(&kit(p)),
                    ),
                )
                .child(
                    button("Apply", ButtonVariant::Ghost)
                        .on_press(move |s: &mut H, tx: &mut Tx| {
                            tx.instant();
                            on_apply(s);
                        })
                        .build(&kit(p)),
                )
                .child(
                    button("Use the theme's", ButtonVariant::Ghost)
                        .disabled(saved.is_empty())
                        .on_press(move |s: &mut H, tx: &mut Tx| {
                            tx.instant();
                            on_reset(s);
                        })
                        .build(&kit(p)),
                ),
        )
        .child(row().w_full().gap(10.0).wrap().center_y().child(swatches).child(text(desc).font(SMALL).color(p.faint)))
}

fn sound_row<H: InfiniteHost + 'static>(s: &H, p: &Pal, id: &'static str, title: &str, hint: &str) -> El {
    let cur = s.appearance_sound_id(id);
    let enabled = cur != "none";
    let label = if !enabled {
        "None".to_string()
    } else {
        cur.replace('-', " ")
    };
    let sw = Switch::new(enabled)
        .web()
        .label(title.to_owned())
        .hide_label()
        .on_toggle_tx(move |s: &mut H, tx: &mut Tx| {
            tx.instant();
            s.toggle_appearance_sound_none(id);
        })
        .build(&kit(p));

    col()
        .key(format!("inf-snd-{id}"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(10.0)
        .radius(10.0)
        .fill(p.layer2)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(title.to_owned()).font(BODY_MED).color(p.text))
                        .child(text(hint.to_owned()).font(SMALL).color(p.faint).w_full().wrap()),
                )
                .child(sw),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .wrap()
                .center_y()
                .child(
                    chip::<H>(p, &format!("inf-snd-pick-{id}"), &format!("Sound: {label}"), false, false, "")
                        .on_press(move |s: &mut H, tx: &mut Tx| {
                            tx.instant();
                            s.cycle_appearance_sound(id);
                        }),
                )
                .child(
                    button("Test", ButtonVariant::Ghost)
                        .disabled(!enabled)
                        .on_press(move |s: &mut H, tx: &mut Tx| {
                            tx.instant();
                            s.test_appearance_sound(id);
                        })
                        .build(&kit(p)),
                ),
        )
}

fn personalization_body<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> El {
    let st = s.infinite();
    let look = &st.look;
    let cur_scheme = s.appearance_scheme();
    let cur_theme = s.appearance_theme();
    let cur_zoom = (s.appearance_zoom() * 100.0).round() as i32;
    let cur_motion = s.appearance_motion();

    let mut scheme_row = row().w_full().gap(8.0).flex_wrap();
    for (id, label) in [("system", "System"), ("light", "Light"), ("dark", "Dark")] {
        scheme_row = scheme_row.child(
            chip::<H>(p, &format!("inf-sch-{id}"), label, cur_scheme == id, false, "")
                .on_press(move |s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    s.set_appearance_scheme(id, tx);
                }),
        );
    }

    let mut theme_col = col().w_full().gap(8.0);
    let all_themes = opencode_ui::themes::all();
    for chunk in all_themes.iter().collect::<Vec<_>>().chunks(3) {
        let mut r = row().w_full().gap(8.0);
        for tinfo in chunk {
            let tid = tinfo.id.clone();
            let tname = tinfo.name.clone();
            let active = cur_theme == tid;
            r = r.child(
                row()
                    .key(format!("inf-thm-{tid}"))
                    .role("button")
                    .grow(1.0)
                    .min_w(0.0)
                    .h(32.0)
                    .px(12.0)
                    .radius(10.0)
                    .center_y()
                    .fill(if active { p.bg_accent } else { p.layer2 })
                    .hover(if active { p.bg_accent } else { p.hover })
                    .press(p.pressed)
                    .on_press(move |s: &mut H, tx: &mut Tx| {
                        tx.instant();
                        s.set_appearance_theme(&tid, tx);
                    })
                    .child(text(tname).font(SMALL).color(if active { p.text } else { p.muted }).truncate().shrink()),
            );
        }
        theme_col = theme_col.child(r);
    }

    let rainbow_row = row()
        .w_full()
        .gap(8.0)
        .wrap()
        .child(
            chip::<H>(p, "inf-rb-text", "Text", look.rainbow_target == "text", false, "")
                .on_press(|s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    crate::set_rainbow_target(s, "text");
                }),
        )
        .child(
            chip::<H>(p, "inf-rb-bg", "Background", look.rainbow_target == "background", false, "")
                .on_press(|s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    crate::set_rainbow_target(s, "background");
                }),
        );

    let mut zoom_row = row().w_full().gap(8.0).wrap();
    for pct in [75, 80, 90, 100, 110, 125, 150] {
        let active = (cur_zoom - pct).abs() <= 2;
        zoom_row = zoom_row.child(
            chip::<H>(p, &format!("inf-zoom-{pct}"), &format!("{pct}%"), active, false, "")
                .on_press(move |s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    s.set_appearance_zoom(pct as f32 / 100.0, tx);
                }),
        );
    }

    let mut motion_row = row().w_full().gap(8.0).wrap();
    for (id, label) in [("system", "System"), ("on", "Reduced"), ("off", "Full")] {
        motion_row = motion_row.child(
            chip::<H>(p, &format!("inf-mot-{id}"), label, cur_motion == id, false, "")
                .on_press(move |s: &mut H, tx: &mut Tx| {
                    tx.instant();
                    s.set_appearance_motion(id);
                }),
        );
    }

    let bg_pick_btn = button("Choose image or video…", ButtonVariant::Ghost)
        .on_press(|_s: &mut H, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: "Choose background image or video".into(),
                ..Default::default()
            }
            .filter("Images and videos", &["png", "jpg", "jpeg", "gif", "webp", "bmp", "mp4", "m4v", "mov"]);
            tx.open_file(options, |s: &mut H, result, _| {
                if let Ok(Some(path)) = result {
                    crate::load_background_file(s, &path);
                }
            });
        })
        .build(&kit(p));
    let bg_rm_btn = button("Remove", ButtonVariant::Ghost)
        .disabled(look.bg_path.is_empty())
        .on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            crate::clear_background(s);
        })
        .build(&kit(p));

    let bg_file_label = if look.bg_path.is_empty() {
        "PNG, JPG, GIF, WebP or an MP4/MOV video; GIFs and videos loop, videos play muted".to_string()
    } else {
        std::path::Path::new(&look.bg_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&look.bg_path)
            .to_string()
    };

    col()
        .key("inf-personalization-body")
        .w_full()
        .gap(18.0)
        .child(card_box(
            p,
            "inf-pers-theme",
            "Theme",
            "Applied at once, so you can judge it live.",
            col()
                .w_full()
                .gap(14.0)
                .child(text("Mode").font(BODY_MED).color(p.text))
                .child(scheme_row)
                .child(text("Theme").font(BODY_MED).color(p.text))
                .child(theme_col),
        ))
        .child(card_box(
            p,
            "inf-pers-rainbow",
            "Rainbow moves",
            "Only for the Rainbow theme: which part changes color.",
            col()
                .w_full()
                .gap(8.0)
                .child(rainbow_row)
                .child(text("Text: the letters change color. Background: the window changes color.").font(SMALL).color(p.faint)),
        ))
        .child(card_box(
            p,
            "inf-pers-fonts",
            "Font",
            "Any font installed on this computer. Empty means the default.",
            col()
                .w_full()
                .gap(10.0)
                .child(text("Interface font").font(BODY_MED).color(p.text))
                .child(
                    TextInput::new(&st.ui_font_input)
                        .placeholder("Inter")
                        .label("Interface font")
                        .width(None)
                        .height(34.0)
                        .on_edit(|s: &mut H| &mut s.infinite_mut().ui_font_input)
                        .build(&kit(p)),
                )
                .child(text("Code font").font(BODY_MED).color(p.text))
                .child(
                    TextInput::new(&st.code_font_input)
                        .placeholder("OpenMono")
                        .label("Code font")
                        .width(None)
                        .height(34.0)
                        .on_edit(|s: &mut H| &mut s.infinite_mut().code_font_input)
                        .build(&kit(p)),
                )
                .child(text("Terminal font").font(BODY_MED).color(p.text))
                .child(
                    TextInput::new(&st.terminal_font_input)
                        .placeholder("OpenMono")
                        .label("Terminal font")
                        .width(None)
                        .height(34.0)
                        .on_edit(|s: &mut H| &mut s.infinite_mut().terminal_font_input)
                        .build(&kit(p)),
                )
                .child(
                    row().gap(8.0).child(
                        button("Apply fonts", ButtonVariant::Ghost)
                            .on_press(|s: &mut H, tx: &mut Tx| {
                                tx.instant();
                                crate::apply_fonts(s, tx);
                            })
                            .build(&kit(p)),
                    ),
                ),
        ))
        .child(card_box(
            p,
            "inf-pers-size",
            "Size",
            "Makes the whole app bigger or smaller.",
            zoom_row,
        ))
        .child(card_box(
            p,
            "inf-pers-motion",
            "Motion",
            "Turn off the moving parts of the interface.",
            motion_row,
        ))
        .child(card_box(
            p,
            "inf-pers-sounds",
            "Sound per event",
            "Each event has its own switch and its own sound. Everything stays on this computer.",
            col()
                .w_full()
                .gap(10.0)
                .child(sound_row(s, p, "agent", "Response ready", "The assistant finished answering."))
                .child(sound_row(s, p, "permissions", "Permission asked", "A tool needs your approval."))
                .child(sound_row(s, p, "questions", "Question asked", "The assistant is waiting for an answer."))
                .child(sound_row(s, p, "errors", "Error", "A turn ended in an error.")),
        ))
        .child(card_box(
            p,
            "inf-pers-iface-sound",
            "Interface sounds",
            "The small blips of the interface itself, separate from the notifications above.",
            toggle_row::<H>(
                p,
                "inf-t-iface-sound",
                "Interface sounds",
                "Clicks and confirmations inside the app.",
                s.appearance_interface_sounds(),
                |s, tx| {
                    tx.instant();
                    s.toggle_appearance_interface_sounds();
                },
            ),
        ))
        .child(card_box(
            p,
            "inf-pers-opacity",
            "Settings window",
            "How solid this window is. Lower shows more of what is behind it.",
            percent_slider::<H>(p, "inf-sl-dialog", "Window opacity", look.dialog_opacity, 0, |l| l.dialog_opacity, crate::step_dialog_opacity),
        ))
        .child(card_box(
            p,
            "inf-pers-dialog",
            "Window size",
            "Width and height in pixels. Dragging any edge or corner of this window does the same.",
            col()
                .w_full()
                .gap(8.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .wrap()
                        .center_y()
                        .child(
                            TextInput::new(&st.modal_w_input)
                                .placeholder("1120")
                                .label("Width")
                                .width(Some(96.0))
                                .height(34.0)
                                .on_edit(|s: &mut H| &mut s.infinite_mut().modal_w_input)
                                .build(&kit(p)),
                        )
                        .child(
                            TextInput::new(&st.modal_h_input)
                                .placeholder("840")
                                .label("Height")
                                .width(Some(96.0))
                                .height(34.0)
                                .on_edit(|s: &mut H| &mut s.infinite_mut().modal_h_input)
                                .build(&kit(p)),
                        )
                        .child(button("Apply", ButtonVariant::Ghost).on_press(|s: &mut H, tx: &mut Tx| { tx.instant(); crate::apply_modal_size(s); }).build(&kit(p)))
                        .child(button("Reset size", ButtonVariant::Ghost).on_press(|s: &mut H, tx: &mut Tx| { tx.instant(); crate::reset_modal_size(s); }).build(&kit(p))),
                )
                .child(text("Minimum 420 × 320. Dragging the window's edges works too.").font(SMALL).color(p.faint)),
        ))
        .child(card_box(
            p,
            "inf-pers-bg",
            "Background",
            "Your own picture or video behind the window. It stays on this computer.",
            col()
                .w_full()
                .gap(8.0)
                .child(text("Background image").font(BODY_MED).color(p.text))
                .child(row().gap(10.0).wrap().center_y().child(bg_pick_btn).child(bg_rm_btn).child(text(bg_file_label).font(SMALL).color(p.faint)))
                .child(percent_slider::<H>(p, "inf-sl-bg", "Interface opacity", look.bg_opacity, 0, |l| l.bg_opacity, crate::step_bg_opacity))
                .child(text("Every panel, bar, card and field over the background follows this.").font(SMALL).color(p.faint))
                .child(percent_slider::<H>(p, "inf-sl-blur", "Background blur", look.bg_blur, 0, |l| l.bg_blur, crate::step_bg_blur))
                .child(
                    row()
                        .gap(8.0)
                        .wrap()
                        .center_y()
                        .child(text("Fit").font(SMALL).color(p.muted).w(140.0))
                        .child(chip::<H>(p, "inf-fit-fill", "Fill the window", look.bg_fit != "fit", false, "").on_press(|s: &mut H, tx: &mut Tx| {
                            tx.instant();
                            crate::set_bg_fit(s, "fill");
                        }))
                        .child(chip::<H>(p, "inf-fit-fit", "Show all of it", look.bg_fit == "fit", false, "").on_press(|s: &mut H, tx: &mut Tx| {
                            tx.instant();
                            crate::set_bg_fit(s, "fit");
                        }))
                        .child(if crate::is_video_path(&look.bg_path) {
                            chip::<H>(p, "inf-bg-pause", if look.bg_paused { "Play video" } else { "Pause video" }, false, false, "")
                                .on_press(|s: &mut H, tx: &mut Tx| {
                                    tx.instant();
                                    crate::toggle_bg_paused(s);
                                })
                        } else {
                            el()
                        }),
                ),
        ))
        .child(card_box(
            p,
            "inf-pers-accent",
            "Accent color",
            "Links, sliders, switches and highlights, over any theme.",
            color_row::<H>(
                p,
                "inf-c-accent",
                "Accent color",
                &look.accent_color,
                "The theme's own accent",
                "{color} on every theme",
                &st.accent_color_input,
                |s| &mut s.infinite_mut().accent_color_input,
                |s, hex| crate::set_accent_color(s, hex),
                |s| {
                    let c = s.infinite().accent_color_input.text.clone();
                    crate::set_accent_color(s, &c);
                },
                |s| crate::set_accent_color(s, ""),
            ),
        ))
        .child(card_box(
            p,
            "inf-pers-look",
            "Your look",
            "Save every look setting to a file, load one, or go back to the defaults. The background file itself is not copied.",
            col()
                .w_full()
                .gap(8.0)
                .child(
                    row()
                        .gap(8.0)
                        .wrap()
                        .center_y()
                        .child(
                            button("Export…", ButtonVariant::Ghost)
                                .on_press(|_s: &mut H, tx: &mut Tx| {
                                    let options = FileDialogOptions {
                                        title: "Save look".into(),
                                        file_name: Some("opencode-look.json".into()),
                                        ..Default::default()
                                    }
                                    .filter("Look", &["json"]);
                                    tx.save_file(options, |s: &mut H, result, _| {
                                        if let Ok(Some(path)) = result {
                                            crate::export_look(s, &path);
                                        }
                                    });
                                })
                                .build(&kit(p)),
                        )
                        .child(
                            button("Import…", ButtonVariant::Ghost)
                                .on_press(|_s: &mut H, tx: &mut Tx| {
                                    let options = FileDialogOptions { title: "Load look".into(), ..Default::default() }.filter("Look", &["json"]);
                                    tx.open_file(options, |s: &mut H, result, _| {
                                        if let Ok(Some(path)) = result {
                                            crate::import_look(s, &path);
                                        }
                                    });
                                })
                                .build(&kit(p)),
                        )
                        .child(
                            button("Reset look", ButtonVariant::Ghost)
                                .on_press(|s: &mut H, tx: &mut Tx| {
                                    tx.instant();
                                    crate::reset_look(s);
                                })
                                .build(&kit(p)),
                        ),
                )
                .child(match &st.look_note {
                    Some((ok, msg)) => text(msg.clone()).font(SMALL).color(if *ok { p.muted } else { p.danger }),
                    None => el(),
                }),
        ))
        .child(card_box(
            p,
            "inf-pers-text",
            "Text color",
            "One color for all the text, over any theme.",
            color_row::<H>(
                p,
                "inf-c-text",
                "Text color",
                &look.text_color,
                "The theme's own colors; the Rainbow theme changes them when its target is Text",
                "{color} on every theme",
                &st.text_color_input,
                |s| &mut s.infinite_mut().text_color_input,
                |s, hex| crate::set_look_colors(s, Some(hex), None, None),
                |s| {
                    let c = s.infinite().text_color_input.text.clone();
                    crate::set_look_colors(s, Some(&c), None, None);
                },
                |s| crate::set_look_colors(s, Some(""), None, None),
            ),
        ))
        .child(card_box(
            p,
            "inf-pers-composer",
            "Composer box",
            "Color, outline and transparency of the box where you write messages.",
            col()
                .w_full()
                .gap(8.0)
                .child(color_row::<H>(
                    p,
                    "inf-c-comp",
                    "Composer box color",
                    &look.composer_color,
                    "The theme's own color",
                    "{color} on the composer",
                    &st.composer_color_input,
                    |s| &mut s.infinite_mut().composer_color_input,
                    |s, hex| crate::set_look_colors(s, None, Some(hex), None),
                    |s| {
                        let c = s.infinite().composer_color_input.text.clone();
                        crate::set_look_colors(s, None, Some(&c), None);
                    },
                    |s| crate::set_look_colors(s, None, Some(""), None),
                ))
                .child(color_row::<H>(
                    p,
                    "inf-c-comp-border",
                    "Composer outline",
                    &look.composer_border,
                    "No outline",
                    "{color} outline around the composer",
                    &st.composer_border_input,
                    |s| &mut s.infinite_mut().composer_border_input,
                    |s, hex| crate::set_composer_border(s, hex),
                    |s| {
                        let c = s.infinite().composer_border_input.text.clone();
                        crate::set_composer_border(s, &c);
                    },
                    |s| crate::set_composer_border(s, ""),
                ))
                .child(percent_slider::<H>(p, "inf-sl-comp", "Box opacity", look.composer_opacity, 0, |l| l.composer_opacity, crate::step_composer_opacity)),
        ))
        .child(card_box(
            p,
            "inf-pers-recovery",
            "Changing-IP box",
            "Color and transparency of the notice shown while the exit IP is changing.",
            col()
                .w_full()
                .gap(8.0)
                .child(color_row::<H>(
                    p,
                    "inf-c-rec",
                    "Changing-IP box color",
                    &look.recovery_color,
                    "The theme's danger color",
                    "{color} on the notice",
                    &st.recovery_color_input,
                    |s| &mut s.infinite_mut().recovery_color_input,
                    |s, hex| crate::set_look_colors(s, None, None, Some(hex)),
                    |s| {
                        let c = s.infinite().recovery_color_input.text.clone();
                        crate::set_look_colors(s, None, None, Some(&c));
                    },
                    |s| crate::set_look_colors(s, None, None, Some("")),
                ))
                .child(percent_slider::<H>(p, "inf-sl-rec", "Box opacity", look.recovery_opacity, 0, |l| l.recovery_opacity, crate::step_recovery_opacity)),
        ))
}

const WIN_MIC: rune::Icon = rune::Icon {
    name: "infinite-win-mic",
    view: 16.0,
    body: r#"<path d="M8 1.5C6.89543 1.5 6 2.39543 6 3.5V8C6 9.10457 6.89543 10 8 10C9.10457 10 10 9.10457 10 8V3.5C10 2.39543 9.10457 1.5 8 1.5Z" stroke="currentColor"/><path d="M3.5 7.5V8C3.5 10.4853 5.51472 12.5 8 12.5C10.4853 12.5 12.5 10.4853 12.5 8V7.5" stroke="currentColor" stroke-linecap="square"/><path d="M8 12.5V14.5" stroke="currentColor" stroke-linecap="square"/>"#,
};

/// Notice card shown above the composer while Auto-rotate switches the exit IP.
pub fn recovery_banner<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> Option<El> {
    let st = s.infinite();
    if !st.recovering {
        return None;
    }
    let base_bg = crate::parse_hex_color(&st.look.recovery_color).unwrap_or(p.bg_accent);
    let fill_c = scale_alpha(base_bg, st.look.recovery_opacity);
    let border_c = crate::parse_hex_color(&st.look.recovery_color).unwrap_or(p.danger);
    let detail = if st.recovery_message.is_empty() {
        "Free limit reached. Changing the IP…".to_string()
    } else {
        st.recovery_message.clone()
    };
    let title = match rotation_counter(st) {
        Some(cnt) => format!("Changing exit IP · Attempt {cnt}…"),
        None => "Changing exit IP…".to_string(),
    };
    Some(
        col()
            .key("infinite-recovery-banner")
            .w_full()
            .max_w(720.0)
            .mb(8.0)
            .gap(4.0)
            .child(
                row()
                    .w_full()
                    .center()
                    .gap(6.0)
                    .child(el().size(8.0, 8.0).radius(4.0).fill(p.danger))
                    .child(text(title).font(BODY_MED).color(p.text)),
            )
            .child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .radius(8.0)
                    .center()
                    .fill(fill_c)
                    .border(0.5, border_c)
                    .child(text(detail).font(SMALL).color(p.text).wrap()),
            ),
    )
}

/// Optional Windows Win+H voice-typing button beside Send when enabled in Infinite Basic settings.
pub fn dictate_button<H: InfiniteHost + 'static>(
    s: &H,
    p: &Pal,
    on_before_dictate: impl Fn(&mut H, &mut Tx) + 'static,
) -> Option<El> {
    if !s.infinite().win_dictation || !cfg!(target_os = "windows") {
        return None;
    }
    Some(
        row()
            .key("infinite-win-dictate")
            .role("button")
            .label("Dictate with Windows voice typing")
            .help("Dictate with Win+H, then press Enter to send")
            .help_above()
            .size(28.0, 28.0)
            .radius(6.0)
            .center()
            .focus_inset(p)
            .hover(p.hover)
            .press(p.pressed)
            .on_press(move |s: &mut H, tx: &mut Tx| {
                on_before_dictate(s, tx);
                crate::dictate_now(s);
            })
            .child(icon(&WIN_MIC, 16.0).color(p.icon_muted)),
    )
}

fn agents_md_body<H: InfiniteHost + 'static>(s: &H, p: &Pal) -> El {
    let st = s.infinite();
    let active = st.agents_md_active.clone();
    let bundled = st.agents_md_bundled.clone();
    let presets = st.agents_md_presets.clone();
    let chars = st.agents_md_content.text.chars().count();

    let toggle = toggle_row::<H>(
        p,
        "inf-agents-md-toggle",
        "AGENTS.md",
        "Every request carries the instruction set below while this is on.",
        st.agents_md_enabled,
        |s: &mut H, tx: &mut Tx| {
            tx.instant();
            let next = !s.infinite().agents_md_enabled;
            match infinite_core::agents_md::set_enabled(next) {
                Ok(()) => crate::refresh_agents_md(s),
                Err(e) => s.infinite_mut().agents_md_note = Some((false, e)),
            }
        },
    );

    let mut preset_row = row().w_full().gap(8.0).wrap().child(
        chip::<H>(
            p,
            "inf-agents-md-default",
            "Default",
            active == "default",
            false,
            "The instruction set that ships with OpenCode Infinite.",
        )
        .on_press(|s: &mut H, tx: &mut Tx| {
            tx.instant();
            match infinite_core::agents_md::reset_content() {
                Ok(()) => {
                    s.infinite_mut().agents_md_note = Some((true, "Back on the default set.".into()));
                    crate::refresh_agents_md(s);
                }
                Err(e) => s.infinite_mut().agents_md_note = Some((false, e)),
            }
        }),
    );
    let pick_preset = |id: String| {
        move |s: &mut H, tx: &mut Tx| {
            tx.instant();
            let result = infinite_core::agents_md::preset_content(&id)
                .ok_or_else(|| "That preset is gone.".to_string())
                .and_then(|content| infinite_core::agents_md::set_content(&content));
            match result {
                Ok(()) => crate::refresh_agents_md(s),
                Err(e) => s.infinite_mut().agents_md_note = Some((false, e)),
            }
        }
    };
    for preset in &bundled {
        let id = preset.id.clone();
        let on = active == id;
        let source = if id.starts_with("local:") { "your own agents-md/custom folder" } else { "the repository's shared agents/ folder" };
        let help = format!("From {source}. {} characters.", preset.length);
        preset_row = preset_row.child(
            chip::<H>(p, &format!("inf-agents-md-bundled-{id}"), &preset.name, on, false, &help)
                .on_press(pick_preset(id)),
        );
    }
    for preset in &presets {
        let id = preset.id.clone();
        let on = active == id;
        let help = format!("{} characters.", preset.length);
        preset_row = preset_row.child(
            chip::<H>(p, &format!("inf-agents-md-preset-{id}"), &preset.name, on, false, &help)
                .on_press(pick_preset(id)),
        );
    }

    let editor = TextArea::new(&st.agents_md_content)
        .rows(14)
        .plain()
        .scroll_bar(true)
        .placeholder("The instructions sent with every request while AGENTS.md is on.")
        .on_edit(|s: &mut H| &mut s.infinite_mut().agents_md_content)
        .build(&kit(p));

    let save_btn = chip::<H>(
        p,
        "inf-agents-md-save",
        "Save",
        true,
        false,
        "Keeps what you typed as the instruction set every request carries.",
    )
    .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        let content = s.infinite().agents_md_content.text.clone();
        match infinite_core::agents_md::set_content(&content) {
            Ok(()) => {
                s.infinite_mut().agents_md_note = Some((true, "Saved. Every request carries it from now on.".into()));
                crate::refresh_agents_md(s);
            }
            Err(e) => s.infinite_mut().agents_md_note = Some((false, e)),
        }
    });

    let reset_btn = chip::<H>(
        p,
        "inf-agents-md-reset",
        "Reset",
        false,
        false,
        "Loads the default instruction set back into the editor.",
    )
    .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        match infinite_core::agents_md::reset_content() {
            Ok(()) => {
                s.infinite_mut().agents_md_note = Some((true, "Default set loaded.".into()));
                crate::refresh_agents_md(s);
            }
            Err(e) => s.infinite_mut().agents_md_note = Some((false, e)),
        }
    });

    let mut edit_row = row().w_full().gap(10.0).wrap().center_y().child(save_btn).child(reset_btn);
    // Only a user-saved preset can be deleted; a bundled one from agents/ is read-only.
    if presets.iter().any(|preset| preset.id == active) {
        let id = active.clone();
        edit_row = edit_row.child(
            chip::<H>(
                p,
                "inf-agents-md-delete",
                "Delete preset",
                false,
                false,
                "Removes this preset from the list. The instructions in the editor stay.",
            )
            .on_press(move |s: &mut H, tx: &mut Tx| {
                tx.instant();
                match infinite_core::agents_md::delete_preset(&id) {
                    Ok(_) => {
                        s.infinite_mut().agents_md_note = Some((true, "Preset deleted.".into()));
                        crate::refresh_agents_md(s);
                    }
                    Err(e) => s.infinite_mut().agents_md_note = Some((false, e)),
                }
            }),
        );
    }

    let name_input = TextInput::new(&st.agents_md_name)
        .placeholder("Preset name")
        .label("Preset name")
        .width(Some(220.0))
        .height(34.0)
        .on_edit(|s: &mut H| &mut s.infinite_mut().agents_md_name)
        .build(&kit(p));

    let save_preset_btn = chip::<H>(
        p,
        "inf-agents-md-savepreset",
        "Save preset",
        true,
        false,
        "Adds the instructions in the editor to the list under this name.",
    )
    .on_press(|s: &mut H, tx: &mut Tx| {
        tx.instant();
        let name = s.infinite().agents_md_name.text.clone();
        let content = s.infinite().agents_md_content.text.clone();
        match infinite_core::agents_md::save_preset(&name, &content) {
            Ok(preset) => {
                s.infinite_mut().agents_md_name = TextEdit::new("");
                s.infinite_mut().agents_md_note = Some((true, format!("Saved preset \"{}\".", preset.name)));
                crate::refresh_agents_md(s);
            }
            Err(e) => s.infinite_mut().agents_md_note = Some((false, e)),
        }
    });

    let save_row = row()
        .w_full()
        .gap(10.0)
        .wrap()
        .center_y()
        .child(name_input)
        .child(save_preset_btn);

    let meta = text(format!("{chars} of {} characters", infinite_core::agents_md::MAX_CONTENT))
        .font(SMALL)
        .color(p.faint);

    let local_folder = text(format!("Drop a .md file here for your own preset: {}", infinite_core::agents_md::local_folder()))
        .font(SMALL)
        .color(p.faint);

    let mut body = col()
        .w_full()
        .gap(14.0)
        .child(toggle)
        .child(card_box(
            p,
            "inf-agents-md-presets",
            "Presets",
            "Pick one, or keep what you typed as a new preset. Presets stay on this computer.",
            preset_row,
        ))
        .child(card_box(
            p,
            "inf-agents-md-editor",
            "Instructions",
            "Sent with every request while AGENTS.md is on.",
            col().w_full().gap(10.0).child(editor).child(edit_row).child(meta),
        ))
        .child(card_box(
            p,
            "inf-agents-md-new",
            "Save as preset",
            "Everything in the editor becomes a preset under this name.",
            save_row,
        ))
        .child(local_folder);
    if let Some((ok, msg)) = &st.agents_md_note {
        body = body.child(status_dot_note(p, *ok, msg));
    }
    body
}

#[cfg(test)]
mod counter_tests {
    use super::rotation_counter;
    use crate::InfiniteState;

    #[test]
    fn rotation_counter_formats_budget_and_forever() {
        let mut st = InfiniteState::default();
        assert_eq!(rotation_counter(&st), None);

        st.rotation_attempt = 3;
        st.rotation_budget = 15;
        assert_eq!(rotation_counter(&st).as_deref(), Some("3/15"));

        st.rotate_forever = true;
        assert_eq!(rotation_counter(&st).as_deref(), Some("#3"));
    }
}
