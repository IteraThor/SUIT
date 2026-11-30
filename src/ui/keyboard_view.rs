//! SUIT Keyboard page: on/off and every keyboard setting. Each change is saved at once to osk.json, which the
//! keyboard extension watches, so the keyboard changes while it is open (try it in the field at the top).
use super::camera_widgets::{opts, segmented};
use super::helpers::{alert, ask, esc, group, icon_button, page_shell, run_async, switch_row, top_clamp, view_switcher};
use super::{Page, Win};
use crate::core::desktop;
use crate::core::i18n::tr;
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// One-line state for the System page row.
pub fn summarize_suit_keyboard(enabled: bool, relogin: bool, cfg: &Value) -> String {
    tr(if !enabled {
        "Off. GNOME's own keyboard is used."
    } else if relogin {
        "On. Log out and back in once to use it."
    } else if cfg["edge_swipe"].as_bool().unwrap_or(true) {
        "On. Opens when you tap a text field or swipe up from the bottom edge."
    } else {
        "On. Opens when you tap a text field, in every app."
    })
}

pub struct KeyboardView {
    nav: adw::NavigationPage,
    win: Win,
    updating: Cell<bool>,
    config: RefCell<Value>,
    row_enabled: adw::SwitchRow,
    row_screen: adw::ComboRow,
    /// connector for each entry of the screen list ("" = the touched screen)
    screens: RefCell<Vec<String>>,
    flags: RefCell<Vec<(adw::SwitchRow, &'static str)>>,
    langs: RefCell<Vec<(adw::SwitchRow, &'static str)>>,
    segs: RefCell<Vec<(adw::ToggleGroup, &'static str)>>,
    scales: RefCell<Vec<(gtk::Scale, &'static str)>>,
    save_ids: RefCell<HashMap<&'static str, glib::SourceId>>,
    /// Snippets tab: the list and its rows (rebuilt on each change)
    snip_group: adw::PreferencesGroup,
    snip_add: gtk::Button,
    snip_rows: RefCell<Vec<gtk::Widget>>,
}

impl Page for KeyboardView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }
    fn refresh(self: Rc<Self>) {
        let m = self.clone();
        run_async(
            || (desktop::is_suit_keyboard_enabled(), desktop::suit_keyboard_needs_relogin(), desktop::get_osk_settings(), desktop::osk_screens()),
            move |(en, rl, cfg, screens)| {
                *m.config.borrow_mut() = cfg;
                m.load_into_widgets(en, rl, &screens);
            },
        );
    }
}

impl KeyboardView {
    pub fn new(win: Win) -> Rc<dyn Page> {
        let gtop = group(&tr("Keyboard"), "");
        let btn_reset = icon_button("edit-undo-symbolic", "Reset", "secondary-btn compact-btn", 36, false);
        btn_reset.set_tooltip_text(Some(&tr("Reset every keyboard setting to its default")));
        gtop.set_header_suffix(Some(&btn_reset));
        let row_enabled = switch_row("Use SUIT Keyboard", "Checking...");
        let exp = gtk::Label::new(Some(&tr("EXPERIMENTAL")));
        exp.add_css_class("status-pill-experimental");
        exp.set_valign(gtk::Align::Center);
        row_enabled.add_suffix(&exp);
        gtop.add(&row_enabled);
        // A field to try the settings on: tapping it opens the keyboard, which follows every change
        let row_try = adw::EntryRow::new();
        row_try.set_title(&tr("Tap here to try the keyboard"));
        gtop.add(&row_try);

        let (sk, keys) = page_shell();
        let (sp, place) = page_shell();
        let (st, typing) = page_shell();
        let (ss, snips) = page_shell();
        let stack = adw::ViewStack::new();
        stack.set_vexpand(true);
        stack.add_titled(&sk, Some("keys"), &tr("Keys"));
        stack.add_titled(&sp, Some("placement"), &tr("Placement"));
        stack.add_titled(&st, Some("typing"), &tr("Typing"));
        stack.add_titled(&ss, Some("snippets"), &tr("Snippets"));
        let pb = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pb.append(&top_clamp(&gtop));
        pb.append(&view_switcher(&stack, 4));
        pb.append(&stack);
        let nav = adw::NavigationPage::builder().title(tr("SUIT Keyboard")).tag("keyboard").child(&pb).build();

        let row_screen = adw::ComboRow::new();
        row_screen.set_title(&tr("Screen"));
        row_screen.set_subtitle(&tr("Where the keyboard opens."));
        let snip_group = group(&tr("Snippets"), &tr("Texts and commands you type often. The snippet key on the keyboard types one with a single tap."));
        let snip_add = icon_button("list-add-symbolic", "Add", "secondary-btn compact-btn", 36, false);
        snip_group.set_header_suffix(Some(&snip_add));
        snips.append(&snip_group);
        let me = Rc::new(KeyboardView {
            nav,
            win,
            updating: Cell::new(false),
            config: RefCell::new(desktop::get_osk_settings()),
            row_enabled,
            row_screen,
            screens: RefCell::new(vec![]),
            flags: RefCell::new(vec![]),
            langs: RefCell::new(vec![]),
            segs: RefCell::new(vec![]),
            scales: RefCell::new(vec![]),
            save_ids: RefCell::new(HashMap::new()),
            snip_group,
            snip_add,
            snip_rows: RefCell::new(vec![]),
        });

        // Keys
        let gk = adw::PreferencesGroup::new();
        keys.append(&gk);
        me.add_flag(&gk, "Number Row", "Digits in a row of their own. Off: hold a key of the top letter row for its digit.", "number_row");
        me.add_flag(&gk, "Symbol Hints", "Symbols on the other letter keys too. Hold a key to type its symbol.", "symbol_hints");
        me.add_choice(&gk, "Key Style", "key_style", opts(&[("tiles", "Tiles"), ("flat", "Flat")]));
        me.add_flag(&gk, "Technician Mode Key", "A key on the docked keyboard switches to a full PC keyboard with Esc, F1–F12, Ctrl, Alt, Super and the arrow keys, and one-tap shortcuts, to service this machine without a real keyboard or mouse.", "technician");
        let gl = group(&tr("Languages"), &tr("The globe key switches between them. One always stays on."));
        keys.append(&gl);
        for (id, name) in desktop::OSK_LAYOUTS {
            me.add_language(&gl, name, id);
        }

        // Placement
        let gp = adw::PreferencesGroup::new();
        place.append(&gp);
        me.add_percent(&gp, "Docked Key Height", "height");
        me.add_percent(&gp, "Docked Key Width", "dock_width");
        me.add_percent(&gp, "Floating Key Height", "float_height");
        me.add_percent(&gp, "Floating Width", "float_width");
        me.add_flag(&gp, "Minimal Mode", "No row above the keys: a settings key takes the globe's place (hold the space bar to switch languages), and hide, float, technician mode and snippets are in its settings.", "minimal");
        me.add_flag(&gp, "Lift Windows", "Slide the window up so the text field stays above the keyboard.", "lift_window");
        gp.add(&me.row_screen);
        me.add_flag(&gp, "Swipe Up to Open", "Swipe up from the bottom edge to open the keyboard, also without a text field.", "edge_swipe");
        me.add_flag(&gp, "Use on the Lock Screen", "Off: GNOME's own keyboard shows there.", "lock_screen");

        // Typing
        let gt = adw::PreferencesGroup::new();
        typing.append(&gt);
        me.add_flag(&gt, "Swipe Typing", "Glide a finger over the letters of a word instead of tapping each one.", "glide");
        me.add_flag(&gt, "Word Suggestions", "Words to finish or follow the one you type, above the keys. Tap one to use it.", "suggestions");
        me.add_flag(&gt, "Autocorrect", "A misspelt word is corrected when you type a space or a period. Backspace right after it brings back what you typed.", "autocorrect");
        me.add_flag(&gt, "Capital at Sentence Start", "Shift turns on by itself at the start of a text and of each sentence.", "auto_caps");
        me.add_flag(&gt, "Key Preview", "Show the letter above your finger while you type.", "preview");
        me.add_choice(&gt, "Long-Press Delay", "long_press", opts(&[("short", "Short"), ("medium", "Medium"), ("long", "Long")]));
        me.add_flag(&gt, "Space Bar Moves Cursor", "Slide along the space bar to move the text cursor.", "space_cursor");
        me.add_flag(&gt, "Backspace Deletes Words", "Holding Backspace speeds up to whole words.", "backspace_words");

        let m = Rc::downgrade(&me);
        me.row_screen.connect_selected_notify(move |r| {
            let Some(m) = m.upgrade() else { return };
            let connector = m.screens.borrow().get(r.selected() as usize).cloned();
            if let Some(c) = connector {
                m.set("monitor", json!(c));
            }
        });
        let m = me.clone();
        btn_reset.connect_clicked(move |_| {
            // (snippets are the user's own texts, not a setting: a reset keeps them)
            let snippets = m.config.borrow()["snippets"].clone();
            let mut cfg = desktop::reset_osk_settings();
            if snippets.as_array().is_some_and(|a| !a.is_empty()) {
                cfg = desktop::set_osk_setting("snippets", snippets);
            }
            *m.config.borrow_mut() = cfg;
            m.win.show_toast("Keyboard settings reset to defaults.");
            m.changed();
            m.clone().refresh();
        });
        let m = me.clone();
        me.row_enabled.connect_active_notify(move |r| m.on_enabled_toggled(r));
        let m = Rc::downgrade(&me);
        me.snip_add.connect_clicked(move |_| {
            if let Some(m) = m.upgrade() {
                m.edit_snippet(None);
            }
        });
        me.fill_snippets();
        me
    }

    // ---- snippets ---------------------------------------------------------------------------
    fn snippets(&self) -> Vec<Value> {
        self.config.borrow()["snippets"].as_array().cloned().unwrap_or_default()
    }

    /// One row per snippet, in the keyboard's order: tap to edit, arrows to move
    fn fill_snippets(self: &Rc<Self>) {
        for r in self.snip_rows.borrow_mut().drain(..) {
            self.snip_group.remove(&r);
        }
        let list = self.snippets();
        self.snip_add.set_sensitive(list.len() < desktop::OSK_SNIPPETS_MAX);
        let mut rows: Vec<gtk::Widget> = vec![];
        if list.is_empty() {
            let row = adw::ActionRow::new();
            row.set_title(&esc(&tr("No snippets yet")));
            row.set_subtitle(&esc(&tr("Add a text or a command you type often, such as a server address or a service restart.")));
            rows.push(row.upcast());
        }
        for (i, sn) in list.iter().enumerate() {
            let name = sn["name"].as_str().unwrap_or_default();
            let text = sn["text"].as_str().unwrap_or_default();
            let row = adw::ActionRow::new();
            row.set_title(&esc(if name.is_empty() { text } else { name }));
            row.set_title_lines(1);
            let mut sub: Vec<String> = vec![];
            if !name.is_empty() {
                sub.push(text.to_string());
            }
            if sn["enter"].as_bool() == Some(true) {
                sub.push(tr("Enter after it"));
            }
            if !sub.is_empty() {
                row.set_subtitle(&esc(&sub.join(" · ")));
                row.set_subtitle_lines(1);
            }
            row.set_activatable(true);
            for (icon, tip, dir, ok) in [("go-up-symbolic", "Move up", -1i32, i > 0), ("go-down-symbolic", "Move down", 1, i + 1 < list.len())] {
                let b = gtk::Button::from_icon_name(icon);
                b.add_css_class("flat");
                b.set_valign(gtk::Align::Center);
                b.set_tooltip_text(Some(&tr(tip)));
                b.set_sensitive(ok);
                let m = Rc::downgrade(self);
                b.connect_clicked(move |_| {
                    if let Some(m) = m.upgrade() {
                        m.move_snippet(i, dir);
                    }
                });
                row.add_suffix(&b);
            }
            row.add_suffix(&gtk::Image::from_icon_name("document-edit-symbolic"));
            let m = Rc::downgrade(self);
            row.connect_activated(move |_| {
                if let Some(m) = m.upgrade() {
                    m.edit_snippet(Some(i));
                }
            });
            rows.push(row.upcast());
        }
        for r in &rows {
            self.snip_group.add(r);
        }
        *self.snip_rows.borrow_mut() = rows;
    }

    fn save_snippets(self: &Rc<Self>, list: Vec<Value>) {
        self.set("snippets", json!(list));
        self.fill_snippets();
    }

    fn move_snippet(self: &Rc<Self>, i: usize, dir: i32) {
        let mut list = self.snippets();
        let j = i as i32 + dir;
        if j < 0 || j as usize >= list.len() || i >= list.len() {
            return;
        }
        list.swap(i, j as usize);
        self.save_snippets(list);
    }

    /// The dialog for a new snippet (None) or the one at `index`: name, text, Enter after it
    fn edit_snippet(self: &Rc<Self>, index: Option<usize>) {
        let cur = index.and_then(|i| self.snippets().get(i).cloned());
        let heading = tr(if cur.is_some() { "Edit Snippet" } else { "New Snippet" });
        let (cancel, delete, save) = (tr("Cancel"), tr("Delete"), tr("Save"));
        let mut responses = vec![("cancel", cancel.as_str())];
        if cur.is_some() {
            responses.push(("delete", delete.as_str()));
        }
        responses.push(("save", save.as_str()));
        let body = tr("The keyboard types the text exactly as written. The name shows on its key instead of the text.");
        let d = alert(&heading, &body, &responses, Some("save"), cur.as_ref().map(|_| "delete"));
        d.set_prefer_wide_layout(true);
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        let e_name = adw::EntryRow::new();
        e_name.set_title(&tr("Name (optional)"));
        let e_text = adw::EntryRow::new();
        e_text.set_title(&tr("Text or command"));
        e_text.add_css_class("monospace");
        let s_enter = switch_row("Press Enter After It", "Runs a command or sends the text right away.");
        if let Some(c) = &cur {
            e_name.set_text(c["name"].as_str().unwrap_or_default());
            e_text.set_text(c["text"].as_str().unwrap_or_default());
            s_enter.set_active(c["enter"].as_bool() == Some(true));
        }
        e_name.set_activates_default(true);
        e_text.set_activates_default(true);
        list.append(&e_name);
        list.append(&e_text);
        list.append(&s_enter);
        d.set_extra_child(Some(&list));
        let has_text = |e: &adw::EntryRow| !e.text().trim().is_empty();
        d.set_response_enabled("save", has_text(&e_text));
        let dd = d.clone();
        e_text.connect_changed(move |e| dd.set_response_enabled("save", has_text(e)));
        let m = Rc::downgrade(self);
        let (en, et, se) = (e_name.clone(), e_text.clone(), s_enter.clone());
        ask(&self.win.window, d, move |r| {
            let Some(m) = m.upgrade() else { return };
            let mut list = m.snippets();
            match (r, index) {
                ("save", _) => {
                    let sn = json!({"name": en.text().trim(), "text": et.text().to_string(), "enter": se.is_active()});
                    match index.filter(|i| *i < list.len()) {
                        Some(i) => list[i] = sn,
                        None => list.push(sn),
                    }
                }
                ("delete", Some(i)) if i < list.len() => {
                    list.remove(i);
                }
                _ => return,
            }
            m.save_snippets(list);
        });
        if cur.is_none() {
            e_text.grab_focus();
        }
    }

    fn add_flag(self: &Rc<Self>, g: &adw::PreferencesGroup, title: &str, sub: &str, key: &'static str) {
        let row = switch_row(title, sub);
        row.set_active(self.config.borrow()[key].as_bool().unwrap_or(false));
        let m = Rc::downgrade(self);
        row.connect_active_notify(move |r| {
            if let Some(m) = m.upgrade() {
                m.set(key, json!(r.is_active()));
            }
        });
        g.add(&row);
        self.flags.borrow_mut().push((row, key));
    }

    fn add_language(self: &Rc<Self>, g: &adw::PreferencesGroup, name: &str, id: &'static str) {
        // Language names stay in their own language
        let row = adw::SwitchRow::new();
        row.set_title(&esc(name));
        let m = Rc::downgrade(self);
        row.connect_active_notify(move |r| {
            let Some(m) = m.upgrade() else { return };
            if m.updating.get() {
                return;
            }
            let mut layouts: Vec<String> = m.config.borrow()["layouts"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
            layouts.retain(|l| l != id);
            if r.is_active() {
                layouts.push(id.into());
            }
            if layouts.is_empty() {
                // the last language stays on
                m.updating.set(true);
                r.set_active(true);
                m.updating.set(false);
                m.win.show_toast("One language always stays on.");
                return;
            }
            m.set("layouts", json!(layouts));
        });
        g.add(&row);
        self.langs.borrow_mut().push((row, id));
    }

    fn add_choice(self: &Rc<Self>, g: &adw::PreferencesGroup, title: &str, key: &'static str, options: Vec<(String, String)>) {
        let row = adw::ActionRow::new();
        row.set_title(&esc(&tr(title)));
        let cur = self.config.borrow()[key].as_str().unwrap_or_default().to_string();
        let m = Rc::downgrade(self);
        let seg = segmented(
            &options,
            &cur,
            Rc::new(move |v: String| {
                if let Some(m) = m.upgrade() {
                    m.set(key, json!(v));
                }
            }),
        );
        row.add_suffix(&seg);
        g.add(&row);
        self.segs.borrow_mut().push((seg, key));
    }

    fn add_percent(self: &Rc<Self>, g: &adw::PreferencesGroup, title: &str, key: &'static str) {
        let row = adw::ActionRow::new();
        row.set_title(&esc(&tr(title)));
        let (lo, hi) = desktop::osk_percent_range(key);
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, lo as f64, hi as f64, 5.0);
        scale.set_size_request(240, -1);
        scale.set_valign(gtk::Align::Center);
        scale.set_draw_value(true);
        scale.set_value_pos(gtk::PositionType::Left);
        scale.set_format_value_func(|_, v| format!("{:.0} %", v));
        scale.set_value(self.config.borrow()[key].as_f64().unwrap_or(100.0));
        // Back to 100 %: hard to hit exactly by dragging
        let reset = gtk::Button::from_icon_name("edit-undo-symbolic");
        reset.add_css_class("flat");
        reset.set_valign(gtk::Align::Center);
        reset.set_tooltip_text(Some(&tr("Reset to 100 %")));
        reset.set_sensitive(scale.value().round() != 100.0);
        let s2 = scale.clone();
        reset.connect_clicked(move |_| s2.set_value(100.0));
        let m = Rc::downgrade(self);
        let r2 = reset.clone();
        scale.connect_value_changed(move |s| {
            r2.set_sensitive(s.value().round() != 100.0);
            let Some(m) = m.upgrade() else { return };
            if m.updating.get() {
                return;
            }
            // Dragging fires many changes: save once the slider settles (the keyboard follows live)
            if let Some(id) = m.save_ids.borrow_mut().remove(key) {
                id.remove();
            }
            let (m2, s) = (m.clone(), s.clone());
            let id = super::helpers::once(200, move || {
                m2.save_ids.borrow_mut().remove(key);
                m2.set(key, json!(s.value().round() as i64));
            });
            m.save_ids.borrow_mut().insert(key, id);
        });
        row.add_suffix(&scale);
        row.add_suffix(&reset);
        g.add(&row);
        self.scales.borrow_mut().push((scale, key));
    }

    fn load_into_widgets(self: &Rc<Self>, enabled: bool, relogin: bool, screens: &[(String, String)]) {
        self.updating.set(true);
        let cfg = self.config.borrow().clone();
        self.row_enabled.set_active(enabled);
        self.row_enabled.set_subtitle(&esc(&summarize_suit_keyboard(enabled, relogin, &cfg)));
        for (row, key) in self.flags.borrow().iter() {
            row.set_active(cfg[*key].as_bool().unwrap_or(false));
        }
        let layouts = cfg["layouts"].as_array().cloned().unwrap_or_default();
        for (row, id) in self.langs.borrow().iter() {
            row.set_active(layouts.iter().any(|l| l.as_str() == Some(id)));
        }
        for (seg, key) in self.segs.borrow().iter() {
            seg.set_active_name(cfg[*key].as_str());
        }
        for (scale, key) in self.scales.borrow().iter() {
            if !self.save_ids.borrow().contains_key(key) {
                scale.set_value(cfg[*key].as_f64().unwrap_or(100.0));
            }
        }
        // Screens: the touched one, every connected one, and a chosen one that is unplugged now
        let current = cfg["monitor"].as_str().unwrap_or_default().to_string();
        let mut connectors = vec![String::new()];
        let mut labels = vec![tr("Where You Touch")];
        for (c, l) in screens {
            connectors.push(c.clone());
            labels.push(l.clone());
        }
        if !current.is_empty() && !connectors.contains(&current) {
            connectors.push(current.clone());
            labels.push(format!("{} ({})", current, tr("not connected")));
        }
        let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
        self.row_screen.set_model(Some(&gtk::StringList::new(&refs)));
        self.row_screen.set_selected(connectors.iter().position(|c| *c == current).unwrap_or(0) as u32);
        *self.screens.borrow_mut() = connectors;
        self.fill_snippets();
        self.updating.set(false);
    }

    fn set(&self, key: &str, v: Value) {
        if self.updating.get() || self.config.borrow()[key] == v {
            return;
        }
        let saved = desktop::set_osk_setting(key, v);
        *self.config.borrow_mut() = saved;
        self.changed();
    }

    /// The System page's row shows a summary of these settings
    fn changed(&self) {
        if let Some(s) = self.win.cached("system") {
            s.refresh();
        }
    }

    fn on_enabled_toggled(self: &Rc<Self>, row: &adw::SwitchRow) {
        if self.updating.get() {
            return;
        }
        let a = row.is_active();
        row.set_sensitive(false);
        let (m, r) = (self.clone(), row.clone());
        run_async(move || desktop::set_suit_keyboard(a), move |(_, msg)| {
            r.set_sensitive(true);
            m.win.show_toast(&msg);
            m.clone().refresh();
            m.changed();
        });
    }
}
