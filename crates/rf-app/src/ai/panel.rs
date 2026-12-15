//! The assistant panel: a docked column at the right edge of the window. It knows
//! the open folder and the selection, shows the model's words as they arrive, and
//! turns its write calls into one plan the user applies.

use std::path::PathBuf;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_agent::{Action, Plan};
use rf_core::Location;

use crate::folder_view::FolderView;
use crate::theme::{self, Palette};
use crate::t;

use super::config::{self, AiSettings};
use super::run::{self, Event};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Who {
    User,
    Assistant,
    Tool,
}

struct Line {
    who: Who,
    text: String,
}

/// One folder's conversation: its lines, the plan the model made, and the undo entry
/// of the plan that was applied. Switching folders carries all three.
#[derive(Default)]
struct Chat {
    lines: Vec<Line>,
    plan: Option<Plan>,
    applied: Option<String>,
    undo_id: Option<u64>,
}

/// One panel per window: two windows may show two folders, and each assistant
/// must keep its own chat, plan and focus.
struct Host(Vec<(AnyWindowHandle, Entity<Panel>, Option<FocusHandle>)>);
impl Global for Host {}

fn panel_in(cx: &App, handle: AnyWindowHandle) -> Option<(Entity<Panel>, Option<FocusHandle>)> {
    let host = cx.try_global::<Host>()?;
    host.0.iter().find(|(h, _, _)| *h == handle).map(|(_, p, r)| (p.clone(), r.clone()))
}

/// Opens the panel for a folder view. `prefill` comes from the address bar's `?`.
pub fn open(view: Entity<FolderView>, prefill: Option<String>, window: &mut Window, cx: &mut App) {
    open_with(view, prefill, false, window, cx);
}

/// Opens the panel, optionally sending `prefill` at once (the context menu's rows).
pub fn open_with(view: Entity<FolderView>, prefill: Option<String>, send_now: bool, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    if let Some((panel, _)) = panel_in(cx, handle) {
        if let Some(q) = prefill.filter(|q| !q.trim().is_empty()) {
            panel.update(cx, |p, cx| {
                p.input.update(cx, |s, cx| s.set_value(q, window, cx));
                cx.notify();
            });
        }
        panel.update(cx, |p, cx| {
            p.input.update(cx, |s, cx| s.focus(window, cx));
            if send_now {
                p.send(window, cx);
            }
        });
        return;
    }
    let Location::Path(_) = view.read(cx).location().clone() else {
        crate::prompt::notice(t!("Filewarden"), t!("Önce bir klasör açın.").to_string(), window, cx);
        return;
    };
    let ai = cx.global::<crate::settings::Settings>().ai.clone();
    let restore = window.focused(cx);
    let panel = cx.new(|cx| Panel::new(view.downgrade(), ai, window, cx));
    if let Some(q) = prefill.filter(|q| !q.trim().is_empty()) {
        panel.update(cx, |p, cx| p.input.update(cx, |s, cx| s.set_value(q, window, cx)));
    }
    panel.update(cx, |p, cx| {
        p.input.update(cx, |s, cx| s.focus(window, cx));
        if send_now {
            p.send(window, cx);
        }
    });
    let mut all = cx.try_global::<Host>().map(|h| h.0.clone()).unwrap_or_default();
    all.retain(|(h, _, _)| *h != handle);
    all.push((handle, panel, restore));
    cx.set_global(Host(all));
    window.refresh();
}

/// The panel for the window's context menu.
pub fn open_for_view(_v: &mut FolderView, window: &mut Window, cx: &mut Context<FolderView>) {
    let entity = cx.entity();
    open(entity, None, window, cx);
}

/// A context-menu row: opens the panel with `prompt`, and sends it when `send_now`.
pub fn open_for_view_with(
    _v: &mut FolderView,
    prompt: Option<String>,
    send_now: bool,
    window: &mut Window,
    cx: &mut Context<FolderView>,
) {
    let entity = cx.entity();
    open_with(entity, prompt, send_now, window, cx);
}

/// The context menu's "Options…": opens the panel with its settings showing.
pub fn open_settings_for_view(_v: &mut FolderView, window: &mut Window, cx: &mut Context<FolderView>) {
    let entity = cx.entity();
    open_with(entity, None, false, window, cx);
    let handle = window.window_handle();
    if let Some((panel, _)) = panel_in(cx, handle) {
        panel.update(cx, |p, cx| {
            p.settings = true;
            p.error = None;
            cx.notify();
        });
    }
}

pub fn close(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let mut all = cx.try_global::<Host>().map(|h| h.0.clone()).unwrap_or_default();
    let Some(pos) = all.iter().position(|(h, _, _)| *h == handle) else { return };
    let (_, _, restore) = all.remove(pos);
    cx.set_global(Host(all));
    if let Some(f) = restore {
        window.focus(&f, cx);
    }
    window.refresh();
}

/// Whether this window shows the panel (the toolbar's AI button asks).
pub fn is_open(window: &Window, cx: &App) -> bool {
    panel_in(cx, window.window_handle()).is_some()
}

/// What the workspace paints over its last child.
pub fn overlay(window: &Window, cx: &App) -> Option<AnyElement> {
    panel_in(cx, window.window_handle()).map(|(p, _)| p.into_any_element())
}

struct Panel {
    view: WeakEntity<FolderView>,
    ai: AiSettings,
    input: Entity<InputState>,
    endpoint: Entity<InputState>,
    model: Entity<InputState>,
    key: Entity<InputState>,
    /// The conversation of the folder shown now.
    chat: Chat,
    /// The conversations of the other folders this panel was used in. Memory only.
    chats: std::collections::HashMap<PathBuf, Chat>,
    chat_path: Option<PathBuf>,
    error: Option<String>,
    busy: bool,
    settings: bool,
    tools: bool,
    menu: bool,
    documents: bool,
    ocr: bool,
    writes: bool,
    /// How many earlier chat lines go with a new question (0 to 20).
    history: u8,
    vision: bool,
    remote: bool,
    /// What `GET /v1/models` named for the endpoint typed now.
    models: Vec<String>,
    models_note: Option<String>,
    loading_models: bool,
    current_line: Option<usize>,
    focus: FocusHandle,
    _sub: Subscription,
}

impl Panel {
    fn new(view: WeakEntity<FolderView>, ai: AiSettings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Sor veya planla…")));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.send(window, cx);
            }
        });
        let endpoint = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("http://127.0.0.1:8080/v1")
                .default_value(ai.endpoint.clone())
        });
        let model = cx.new(|cx| InputState::new(window, cx).placeholder("qwen3.5-2b").default_value(ai.model.clone()));
        let key = cx.new(|cx| {
            let hint = if ai.key_present() { t!("Kayıtlı anahtar (değiştirmek için yazın)") } else { t!("API anahtarı") };
            InputState::new(window, cx).placeholder(hint).masked(true)
        });
        let focus = cx.focus_handle();
        input.update(cx, |s, cx| s.focus(window, cx));
        Self {
            view,
            tools: ai.tools,
            menu: ai.menu,
            documents: ai.read_documents,
            ocr: ai.ocr,
            writes: ai.allow_writes,
            history: ai.history.clamp(0, 20),
            vision: ai.vision,
            remote: ai.send_remote,
            models: Vec::new(),
            models_note: None,
            loading_models: false,
            ai,
            input,
            endpoint,
            model,
            key,
            chat: Chat::default(),
            chats: std::collections::HashMap::new(),
            chat_path: None,
            error: None,
            busy: false,
            settings: false,
            current_line: None,
            focus,
            _sub: sub,
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        if !self.ai.configured() {
            self.settings = true;
            self.error = Some(t!("Uç nokta henüz ayarlanmadı.").into());
            cx.notify();
            return;
        }
        if !self.ai.may_send() {
            self.error = Some(t!("Uzak uç noktaya göndermek için ayarlarda izin verin.").into());
            cx.notify();
            return;
        }
        // The live tab, not the folder it had when the panel opened: navigating or
        // selecting another file changes what the assistant may see and touch.
        let Some(view) = self.view.upgrade() else {
            self.error = Some(t!("Önce bir klasör açın.").into());
            cx.notify();
            return;
        };
        let (current, selection) = {
            let view = view.read(cx);
            match view.location().clone() {
                Location::Path(p) => (p, view.selection_paths()),
                _ => {
                    self.error = Some(t!("Öffnen Sie einen Ordner, um Filewarden zu fragen.").into());
                    cx.notify();
                    return;
                }
            }
        };
        // One chat per folder: a question about Downloads does not sit under the lines
        // about Pictures, and coming back to a folder finds its conversation again.
        if self.chat_path.as_ref() != Some(&current) {
            if let Some(old) = self.chat_path.take() {
                self.chats.insert(old, std::mem::take(&mut self.chat));
            }
            self.chat = self.chats.remove(&current).unwrap_or_default();
            self.chat_path = Some(current.clone());
            self.current_line = None;
        }
        self.input.update(cx, |s, cx| s.set_value("", window, cx));
        self.chat.lines.push(Line { who: Who::User, text: text.clone() });
        self.busy = true;
        self.chat.plan = None;
        self.chat.applied = None;
        self.error = None;
        self.current_line = None;
        self.chat.undo_id = None;
        cx.notify();

        let history: Vec<(bool, String)> = self
            .chat
            .lines
            .iter()
            .filter(|l| matches!(l.who, Who::User | Who::Assistant))
            .rev()
            .skip(1)
            .take(usize::from(self.ai.history.clamp(0, 20)))
            .map(|l| (l.who == Who::User, l.text.clone()))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let mut roots = vec![current.clone()];
        for p in &selection {
            if let Some(parent) = p.parent() {
                roots.push(parent.to_path_buf());
            }
        }
        let language = if crate::i18n::active().code().starts_with("de") { "de" } else { "en" };
        let spec = run::RunSpec {
            ai: self.ai.clone(),
            key: config::get_key(),
            roots,
            current,
            selection,
            history,
            message: text,
            language: language.to_string(),
        };
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        std::thread::Builder::new()
            .name("filewarden-ai".into())
            .spawn(move || run::run(spec, tx))
            .ok();
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt;
            while let Some(ev) = rx.next().await {
                let _ = this.update_in(cx, |panel, window, cx| panel.on_event(ev, window, cx));
            }
        })
        .detach();
    }

    fn on_event(&mut self, ev: Event, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            Event::Round => self.current_line = None,
            Event::Delta(piece) => {
                if self.current_line.is_none() {
                    self.chat.lines.push(Line { who: Who::Assistant, text: String::new() });
                    self.current_line = Some(self.chat.lines.len() - 1);
                }
                if let Some(line) = self.current_line.and_then(|i| self.chat.lines.get_mut(i)) {
                    line.text.push_str(&piece);
                }
            }
            Event::Replace(text) => {
                if let Some(index) = self.current_line {
                    if index >= self.chat.lines.len() {
                        self.current_line = None;
                    } else if text.is_empty() {
                        self.chat.lines.remove(index);
                        self.current_line = None;
                    } else if let Some(line) = self.chat.lines.get_mut(index) {
                        line.text = text;
                    }
                } else if !text.is_empty() {
                    self.chat.lines.push(Line { who: Who::Assistant, text });
                    self.current_line = Some(self.chat.lines.len() - 1);
                }
            }
            Event::Tool { name, ok, note } => {
                let mark = if ok { "•" } else { "!" };
                let note: String = note.chars().take(120).collect();
                self.chat.lines.push(Line { who: Who::Tool, text: format!("{mark} {name} · {note}") });
                self.current_line = None;
            }
            Event::Plan(plan) => self.chat.plan = Some(plan),
            Event::Error(e) => self.error = Some(e),
            Event::Done => self.busy = false,
        }
        if self.chat.lines.len() > 200 {
            self.chat.lines.drain(..40);
            self.current_line = self.current_line.and_then(|i| i.checked_sub(40));
        }
        cx.notify();
        let _ = window;
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = self.chat.plan.clone() else { return };
        self.busy = true;
        let view = self.view.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (report, undo_id) = cx.background_spawn(async move { super::exec::apply_recorded(&plan) }).await;
            let note = if report.errors.is_empty() {
                format!("{} {}", t!("Uygulandı:"), report.done)
            } else {
                let first = report.errors.first().cloned().unwrap_or_default();
                format!("{} {} · {} {first}", t!("Uygulandı:"), report.done, t!("Hata:"))
            };
            let _ = view.update(cx, |v, cx| v.refresh(cx));
            let _ = this.update_in(cx, |panel, _window, cx| {
                panel.busy = false;
                panel.chat.plan = None;
                panel.chat.applied = Some(note);
                panel.chat.undo_id = undo_id;
                cx.notify();
            });
        })
        .detach();
    }

    /// Reverses the steps of the plan that was applied last.
    fn undo_plan(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.chat.undo_id.take() else { return };
        self.chat.applied = Some(if crate::undo::undo_plan(id, cx) {
            t!("Geri alındı.").to_string()
        } else {
            t!("Nicht mehr rückgängig: neuere Schritte.").to_string()
        });
        cx.notify();
    }

    /// `GET /v1/models` on the endpoint typed in the fields, on a worker thread.
    fn load_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading_models {
            return;
        }
        let endpoint = self.endpoint.read(cx).value().trim().to_string();
        if endpoint.is_empty() {
            self.error = Some(t!("Uç nokta henüz ayarlanmadı.").into());
            cx.notify();
            return;
        }
        // The same consent the chat needs: a remote endpoint gets no key and no request
        // before the user allowed remote endpoints.
        let mut probe = self.ai.clone();
        probe.endpoint = endpoint.clone();
        probe.send_remote = self.remote;
        if !probe.may_send() {
            self.error = Some(t!("Uzak uç noktaya göndermek için ayarlarda izin verin.").into());
            cx.notify();
            return;
        }
        let typed = self.key.read(cx).value().trim().to_string();
        let key = if typed.is_empty() { config::get_key() } else { Some(typed) };
        self.loading_models = true;
        self.models_note = None;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let list = cx
                .background_spawn(async move { rf_ai::Client::new(endpoint, key.unwrap_or_default()).models().map_err(|e| e.short()) })
                .await;
            let _ = this.update_in(cx, |panel, _window, cx| {
                panel.loading_models = false;
                match list {
                    Ok(models) => {
                        if models.is_empty() {
                            panel.error = Some(t!("Uç nokta hiç model bildirmedi.").into());
                        } else {
                            panel.models_note = Some(format!("{} · {}: {}", t!("Bağlantı tamam"), t!("Modeller"), models.len()));
                            panel.models = models;
                        }
                    }
                    Err(e) => {
                        panel.models.clear();
                        panel.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let endpoint = self.endpoint.read(cx).value().trim().to_string();
        let model = self.model.read(cx).value().trim().to_string();
        let key = self.key.read(cx).value().trim().to_string();
        if !key.is_empty() {
            if let Err(e) = config::set_key(&key) {
                self.error = Some(e);
                cx.notify();
                return;
            }
            self.key.update(cx, |s, cx| s.set_value("", window, cx));
        }
        let mut ai = self.ai.clone();
        ai.endpoint = endpoint;
        ai.model = model;
        ai.tools = self.tools;
        ai.menu = self.menu;
        ai.read_documents = self.documents;
        ai.ocr = self.ocr;
        ai.allow_writes = self.writes;
        ai.history = self.history.clamp(0, 20);
        ai.vision = self.vision;
        ai.send_remote = self.remote;
        let mut s = cx.global::<crate::settings::Settings>().clone();
        s.ai = ai.clone();
        s.save();
        cx.set_global(s);
        self.ai = ai;
        self.settings = false;
        self.error = None;
        cx.notify();
    }

    // ------------------------------------------------------------------ drawing

    fn header(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let status = if self.ai.model.trim().is_empty() {
            if self.ai.configured() { t!("Uç noktanın modeli").to_string() } else { t!("Uç nokta yok").to_string() }
        } else {
            self.ai.model.clone()
        };
        // The folder of the chat shown, not the one the window just moved to: the lines
        // under the header are that folder's, until the next question switches the chat.
        let folder = self.chat_path.clone().or_else(|| {
            let view = self.view.upgrade()?;
            match view.read(cx).location() {
                Location::Path(p) => Some(p.clone()),
                _ => None,
            }
        });
        let folder = folder.and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        let subtitle = if folder.is_empty() { status } else { format!("{folder} · {status}") };
        let gear = |id: &'static str, on: bool, p: &Palette| {
            div()
                .id(id)
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme::RADIUS_SM)
                .cursor_pointer()
                .when(on, |d| d.bg(p.hover))
                .hover(|s| s.bg(p.hover))
                .child(Icon::new(L::Settings).size(px(14.)).text_color(p.text_secondary))
        };
        let close = div()
            .id("fw-ai-close")
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::RADIUS_SM)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(Icon::new(L::X).size(px(14.)).text_color(p.text_secondary))
            .on_click(cx.listener(|_, _, window, cx| close(window, cx)));
        h_flex()
            .w_full()
            .h(px(46.))
            .px_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .child(Icon::new(L::Sparkles).size(px(16.)).text_color(p.accent))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Filewarden"))
                    .child(
                        div().text_xs().text_color(p.text_secondary).truncate().child(subtitle),
                    ),
            )
            .child(gear("fw-ai-gear", self.settings, p).on_click(cx.listener(|this, _, _, cx| {
                this.settings = !this.settings;
                cx.notify();
            })))
            .child(close)
            .into_any_element()
    }

    fn chat(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut log = v_flex().id("fw-ai-log").flex_1().min_h_0().overflow_y_scroll().px_3().py_3().gap_2();
        if self.chat.lines.is_empty() {
            log = log.child(div().text_sm().text_color(p.text_secondary).child(t!(
                "Dosyalar hakkında sorun, klasörleri düzenletin veya yeniden adlandırtın. Değişiklikler önce plan olarak gösterilir."
            )));
            for (i, hint) in [
                t!("Bu klasörde ne var?"),
                t!("İndirilenleri düzenle"),
                t!("Bu dosyaları yeniden adlandır"),
            ]
            .into_iter()
            .enumerate()
            {
                log = log.child(
                    div()
                        .id(("fw-ai-hint", i))
                        .px_2()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.border)
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .child(hint)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.input.update(cx, |s, cx| s.set_value(hint, window, cx));
                            this.send(window, cx);
                        })),
                );
            }
        }
        for line in &self.chat.lines {
            let text = div()
                .text_sm()
                .when(line.who == Who::Tool, |d| d.text_xs().text_color(p.text_secondary))
                .when(line.who == Who::Assistant, |d| d.text_color(p.text))
                .child(line.text.clone());
            log = log.child(match line.who {
                Who::User => div().self_end().max_w(relative(0.9)).px_2().py_1p5().rounded(theme::RADIUS_SM).bg(p.hover).child(text),
                Who::Assistant => div().w_full().child(text),
                Who::Tool => div().w_full().child(text),
            });
        }
        if let Some(plan) = &self.chat.plan {
            log = log.child(self.plan_card(plan, p, cx));
        }
        if let Some(text) = &self.chat.applied {
            log = log.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(L::Check).size(px(14.)).text_color(p.accent))
                    .child(div().flex_1().text_sm().text_color(p.text).child(text.clone()))
                    .when(self.chat.undo_id.is_some(), |d| {
                        d.child(
                            div()
                                .id("fw-ai-undo")
                                .px_2()
                                .py_1()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.border)
                                .text_xs()
                                .cursor_pointer()
                                .hover(|s| s.bg(p.hover))
                                .child(t!("Geri al"))
                                .on_click(cx.listener(|this, _, _, cx| this.undo_plan(cx))),
                        )
                    }),
            );
        }
        if let Some(err) = &self.error {
            log = log.child(div().text_sm().text_color(p.danger).child(err.clone()));
        }
        if self.busy {
            log = log.child(div().text_xs().text_color(p.text_secondary).child(t!("Çalışıyor…")));
        }
        log.into_any_element()
    }

    fn plan_card(&self, plan: &Plan, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut card = v_flex()
            .w_full()
            .p_2()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.accent)
            .bg(p.content_bg)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(L::WandSparkles).size(px(14.)).text_color(p.accent))
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("{} · {} {}", t!("Plan"), plan.actions.len(), t!("adım"))))
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("{} {}", plan.items(), t!("öğe")))),
            );
        for (i, action) in plan.actions.iter().take(30).enumerate() {
            card = card.child(
                h_flex()
                    .id(("fw-ai-step", i))
                    .gap_2()
                    .items_center()
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("{}", i + 1)))
                    .child(div().flex_1().min_w_0().truncate().text_xs().child(action_text(action))),
            );
        }
        if plan.actions.len() > 30 {
            card = card.child(div().text_xs().text_color(p.text_secondary).child(format!("… {}", plan.actions.len() - 30)));
        }
        for warning in plan.warnings.iter().take(4) {
            card = card.child(div().text_xs().text_color(p.danger).child(warning.clone()));
        }
        card.child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .id("fw-ai-apply")
                        .px_3()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.accent)
                        .text_color(p.accent_text)
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .child(t!("Uygula"))
                        .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                )
                .child(
                    div()
                        .id("fw-ai-discard")
                        .px_2()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .child(t!("İptal"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.chat.plan = None;
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
    }

    fn settings_body(&self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let field = |label: SharedString, input: &Entity<InputState>, p: &Palette| {
            v_flex()
                .gap_1()
                .child(div().text_xs().text_color(p.text_secondary).child(label))
                .child(
                    div()
                        .h(px(32.))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.content_bg)
                        .border_1()
                        .border_color(p.border)
                        .child(crate::text_menu::input(input).appearance(false)),
                )
        };
        let toggle = |id: &'static str, label: SharedString, on: bool, p: &Palette| {
            h_flex()
                .id(id)
                .gap_2()
                .items_center()
                .py_1()
                .cursor_pointer()
                .child(
                    div()
                        .size(px(16.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if on { p.accent } else { p.border })
                        .when(on, |d| d.bg(p.accent))
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(on.then(|| Icon::new(L::Check).size(px(12.)).text_color(p.accent_text))),
                )
                .child(div().text_sm().child(label))
        };
        let preset = |id: &'static str, label: &'static str, url: &'static str, p: &Palette| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.border)
                .text_xs()
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.endpoint.update(cx, |s, cx| s.set_value(url, window, cx));
                    cx.notify();
                }))
        };
        let mut body = v_flex()
            .id("fw-ai-settings")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .gap_3()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(t!("AI bağlantısı")))
            .child(field(t!("Uç nokta (OpenAI uyumlu)").into(), &self.endpoint, p))
            .child(field(t!("Model").into(), &self.model, p))
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .id("fw-ai-models")
                                    .px_2()
                                    .py_1()
                                    .rounded(theme::RADIUS_SM)
                                    .border_1()
                                    .border_color(p.border)
                                    .text_xs()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.hover))
                                    .child(if self.loading_models { t!("Modeller getiriliyor…") } else { t!("Modelleri getir") })
                                    .on_click(cx.listener(|this, _, window, cx| this.load_models(window, cx))),
                            )
                            .children(self.models_note.iter().map(|n| {
                                div().text_xs().text_color(p.text_secondary).child(n.clone())
                            })),
                    )
                    .when(!self.models.is_empty(), |d| {
                        d.child(h_flex().flex_wrap().gap_1().children(self.models.iter().take(30).enumerate().map(|(i, name)| {
                            let name = name.clone();
                            let pick = name.clone();
                            div()
                                .id(("fw-ai-m", i))
                                .px_2()
                                .py_1()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.border)
                                .text_xs()
                                .cursor_pointer()
                                .hover(|s| s.bg(p.hover))
                                .child(name)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.model.update(cx, |s, cx| s.set_value(pick.clone(), window, cx));
                                    cx.notify();
                                }))
                        })))
                    })
                    .when(self.models.len() > 30, |d| {
                        d.child(div().text_xs().text_color(p.text_secondary).child(format!("… +{}", self.models.len() - 30)))
                    }),
            )
            .child(field(t!("API anahtarı").into(), &self.key, p))
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_xs().text_color(p.text_secondary).child(t!("Hızlı seçim")))
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .child(preset("fw-ai-p-llama", "llama.cpp", "http://127.0.0.1:8080/v1", p))
                            .child(preset("fw-ai-p-ollama", "Ollama", "http://127.0.0.1:11434/v1", p))
                            .child(preset("fw-ai-p-lmstudio", "LM Studio", "http://127.0.0.1:1234/v1", p))
                            .child(preset("fw-ai-p-openai", "OpenAI", "https://api.openai.com/v1", p))
                            .child(preset("fw-ai-p-openrouter", "OpenRouter", "https://openrouter.ai/api/v1", p)),
                    ),
            )
            .child(div().h(px(1.)).w_full().bg(p.divider))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(t!("Neler kullanılabilir?")))
            .child(toggle("fw-ai-t-tools", t!("Dosya araçlarını kullan").into(), self.tools, p).on_click(cx.listener(|this, _, _, cx| {
                this.tools = !this.tools;
                cx.notify();
            })))
            .child(toggle("fw-ai-t-menu", t!("Sağ tık menüsünde göster").into(), self.menu, p).on_click(cx.listener(|this, _, _, cx| {
                this.menu = !this.menu;
                cx.notify();
            })))
            .child(toggle("fw-ai-t-docs", t!("Belgeleri oku (Office, ODF, RTF)").into(), self.documents, p).on_click(cx.listener(|this, _, _, cx| {
                this.documents = !this.documents;
                cx.notify();
            })))
            .child(toggle("fw-ai-t-ocr", t!("Resimlerdeki metni oku (OCR)").into(), self.ocr, p).on_click(cx.listener(|this, _, _, cx| {
                this.ocr = !this.ocr;
                cx.notify();
            })))
            .child(toggle("fw-ai-t-writes", t!("Değişiklik planlarına izin ver").into(), self.writes, p).on_click(cx.listener(|this, _, _, cx| {
                this.writes = !this.writes;
                cx.notify();
            })))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_sm().child(format!("{}: {}", t!("Geçmiş"), self.history)))
                    .child(
                        div()
                            .id("fw-ai-history-down")
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.border)
                            .text_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(p.hover))
                            .child("−")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.history = this.history.saturating_sub(1);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("fw-ai-history-up")
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.border)
                            .text_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(p.hover))
                            .child("+")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.history = (this.history + 1).min(20);
                                cx.notify();
                            })),
                    ),
            )
            .child(div().h(px(1.)).w_full().bg(p.divider))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(t!("Neler dışarı çıkabilir?")))
            .child(toggle("fw-ai-t-vision", t!("Önizleme resimlerini gör").into(), self.vision, p).on_click(cx.listener(|this, _, _, cx| {
                this.vision = !this.vision;
                cx.notify();
            })))
            .child(toggle("fw-ai-t-remote", t!("Uzak uç noktaya gönder").into(), self.remote, p).on_click(cx.listener(|this, _, _, cx| {
                this.remote = !this.remote;
                cx.notify();
            })))
            .child(div().text_xs().text_color(p.text_secondary).child(t!(
                "Anahtar Windows hesabınız için şifrelenmiş saklanır, settings.toml dosyasında değil. Yerel uç noktalar anahtar istemez."
            )));
        if let Some(e) = &self.error {
            body = body.child(div().text_xs().text_color(p.danger).child(e.clone()));
        }
        body = body.child(
            h_flex()
                .gap_2()
                .mt_2()
                .child(
                    div()
                        .id("fw-ai-save")
                        .px_3()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.accent)
                        .text_color(p.accent_text)
                        .text_xs()
                        .cursor_pointer()
                        .child(t!("Kaydet"))
                        .on_click(cx.listener(|this, _, window, cx| this.save_settings(window, cx))),
                )
                .child(
                    div()
                        .id("fw-ai-cancel")
                        .px_2()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .child(t!("İptal"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings = false;
                            this.error = None;
                            cx.notify();
                        })),
                ),
        );
        let _ = window;
        body.into_any_element()
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let p = &p;
        div()
            .id("fw-ai-layer")
            .absolute()
            .inset_0()
            .child(
                v_flex()
                    .id("fw-ai-panel")
                    .absolute()
                    .top_2()
                    .bottom_2()
                    .right_2()
                    .w(px(440.))
                    .rounded(theme::RADIUS)
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .overflow_hidden()
                    .text_color(p.text)
                    .track_focus(&self.focus)
                    .capture_key_down(cx.listener(|_, ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key.as_str() == "escape" {
                            cx.stop_propagation();
                            close(window, cx);
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(self.header(p, cx))
                    .child(if self.settings { self.settings_body(p, window, cx) } else { self.chat(p, cx) })
                    .child(
                        h_flex()
                            .w_full()
                            .p_2()
                            .gap_2()
                            .items_center()
                            .border_t_1()
                            .border_color(p.divider)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(34.))
                                    .px_2()
                                    .flex()
                                    .items_center()
                                    .rounded(theme::RADIUS_SM)
                                    .bg(p.content_bg)
                                    .border_1()
                                    .border_color(p.border)
                                    .child(crate::text_menu::input(&self.input).appearance(false)),
                            )
                            .child(
                                div()
                                    .id("fw-ai-send")
                                    .size(px(34.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(theme::RADIUS_SM)
                                    .bg(p.accent)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.9))
                                    .child(Icon::new(L::Send).size(px(15.)).text_color(p.accent_text))
                                    .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                            ),
                    ),
            )
    }
}

/// One plan step in the user's words.
fn action_text(action: &Action) -> String {
    let short = |p: &std::path::Path| rf_agent::plan::clean(p);
    match action {
        Action::Mkdir { path } => format!("{}: {}", t!("Klasör oluştur"), short(path)),
        Action::Rename { from, to } => format!(
            "{}: {} → {}",
            t!("Yeniden adlandır"),
            from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        ),
        Action::Move { sources, dest } => format!("{}: {} → {}", t!("Taşı"), sources.len(), short(dest)),
        Action::Copy { sources, dest } => format!("{}: {} → {}", t!("Kopyala"), sources.len(), short(dest)),
        Action::Trash { paths } => format!("{}: {}", t!("Geri dönüşüm kutusuna"), paths.len()),
        Action::WriteText { path, .. } => format!("{}: {}", t!("Metin dosyası oluştur"), short(path)),
    }
}
