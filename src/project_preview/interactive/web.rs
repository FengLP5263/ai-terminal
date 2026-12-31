//! Web tabs share the WebView2 lifecycle, never the project resource handler.
use super::{tool, unobstructed};
use crate::{chrome, control::actions::WEB_ZOOM, i18n};
use egui::{Context, Rect, Ui};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use url::Url;

mod local;
pub(crate) use local::local_input;
pub(super) use local::{allow_local, local_path};

const MAX_URL: usize = 8192;
const ADDRESS_FILL: egui::Color32 = egui::Color32::from_gray(44);
const ADDRESS_RADIUS: u8 = 6;
pub(super) fn web_url(s: &str) -> bool {
    s.len() <= MAX_URL
        && !s.contains(['\\', '\0'])
        && Url::parse(s).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
        })
}

fn unsafe_character(c: char) -> bool {
    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}

pub(crate) fn address(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty()
        || s.len() > MAX_URL
        || s.starts_with(['/', '\\'])
        || s.chars().any(unsafe_character)
    {
        return None;
    }
    if local_input(s) {
        return local::address(s);
    }
    let full = if let Some((scheme, rest)) = s.split_once("://")
        && !scheme.contains(['/', '?', '#'])
    {
        if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
            || rest.starts_with('/')
        {
            return None;
        }
        s.to_owned()
    } else {
        let authority = s.split(['/', '?', '#']).next()?;
        // A bare URL may include a port. Never reinterpret a scheme as a host.
        let host = authority.split(':').next()?;
        let local = host.eq_ignore_ascii_case("localhost")
            || authority.starts_with("[::1]")
            || host.parse::<std::net::Ipv4Addr>().is_ok();
        if authority.contains(':') && !local && !host.contains('.') && !authority.starts_with('[') {
            return None;
        }
        let scheme = if local { "http" } else { "https" };
        format!("{scheme}://{s}")
    };
    if !web_url(&full) {
        return None;
    }
    let url = Url::parse(&full).ok()?;
    (url.as_str().len() <= MAX_URL).then(|| url.into())
}

pub(super) struct Navigation {
    ctx: Context,
    pub url: RefCell<String>,
    local: RefCell<Option<std::path::PathBuf>>,
    pub title: RefCell<String>,
    pub follow: RefCell<Option<String>>,
    loading: Cell<bool>,
    error: Cell<bool>,
    current: Cell<Option<u64>>,
    pub zoom: Cell<u16>,
    pub zoom_pending: Cell<bool>,
}
impl Navigation {
    pub fn new(ctx: &Context, url: Option<String>) -> Rc<Self> {
        let blank = url.is_none();
        Rc::new(Self {
            ctx: ctx.clone(),
            local: RefCell::new(url.as_deref().and_then(local_path)),
            url: RefCell::new(url.unwrap_or_default()),
            title: Default::default(),
            follow: Default::default(),
            loading: Cell::new(!blank),
            error: Cell::default(),
            current: Cell::default(),
            zoom: Cell::new(100),
            zoom_pending: Cell::new(false),
        })
    }
    pub fn set_url(&self, url: String) {
        self.local.replace(local_path(&url));
        self.url.replace(url);
    }

    // Preserve URL semantics for query strings and anchors. Plain files
    // round-trip through Explorer paths, including literal # and % signs.
    fn sync_address(&self, draft: &mut String) {
        let url = self.url.borrow();
        if let Some(path) = self.local.borrow().as_ref().and_then(|p| p.to_str())
            && !url.contains(['?', '#'])
        {
            path.clone_into(draft);
        } else {
            draft.clone_from(&url);
        }
    }

    pub fn wake(&self) {
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
    pub fn set_zoom(&self, percent: u16) -> bool {
        if !WEB_ZOOM.contains(&percent) {
            return false;
        }
        if self.zoom.replace(percent) != percent {
            self.zoom_pending.set(true);
            self.wake();
        }
        true
    }
    pub fn zoom_step(&self, direction: i8) {
        const LEVELS: [u16; 17] = [
            25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500,
        ];
        let now = self.zoom.get();
        self.set_zoom(match direction.cmp(&0) {
            std::cmp::Ordering::Less => LEVELS.into_iter().rev().find(|p| *p < now).unwrap_or(now),
            std::cmp::Ordering::Greater => LEVELS.into_iter().find(|p| *p > now).unwrap_or(now),
            std::cmp::Ordering::Equal => 100,
        });
    }
    pub fn started(&self, id: u64) {
        self.current.set(Some(id));
        self.loading.set(true);
        self.error.set(false);
        self.wake();
    }
    pub fn completed(&self, id: u64, ok: bool) -> bool {
        if self.current.get() != Some(id) {
            return false;
        }
        self.error.set(!ok);
        self.loading.set(false);
        true
    }
}

pub(crate) struct Page {
    pub id: uuid::Uuid,
    nav: Rc<Navigation>,
    draft: String,
    focus: bool,
    editing: bool,
    invalid: bool,
    area: Option<Rect>,
    region: Option<Rect>,
    unavailable: bool,
    #[cfg(windows)]
    host: Option<super::native::Host>,
}

// Tab identity must remain stable across redirects, history and title changes.
impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.id.fmt(f)
    }
}
impl std::hash::Hash for Page {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}
impl PartialEq for Page {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Page {}

impl Page {
    pub fn new(ctx: &Context, url: Option<String>) -> Self {
        let blank = url.is_none();
        let nav = Navigation::new(ctx, url);
        Self {
            id: uuid::Uuid::new_v4(),
            nav,
            draft: String::new(),
            focus: blank,
            editing: false,
            invalid: false,
            area: None,
            region: None,
            unavailable: false,
            #[cfg(windows)]
            host: None,
        }
    }
    pub fn label(&self) -> String {
        let title = self.nav.title.borrow();
        if (title.trim().is_empty() || self.nav.error.get())
            && let Some(path) = self.nav.local.borrow().as_ref()
            && let Some(name) = path.file_name()
        {
            return name.to_string_lossy().into_owned();
        }
        if !title.trim().is_empty() {
            return title.clone();
        }
        Url::parse(&self.nav.url.borrow())
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| i18n::tr(&self.nav.ctx, "新网页", "New web tab").to_owned())
    }
    pub fn url(&self) -> String {
        self.nav.url.borrow().clone()
    }
    fn history(&self) -> (bool, bool) {
        #[cfg(windows)]
        if let Some(host) = &self.host {
            return (host.can_go_back(), host.can_go_forward());
        }
        (false, false)
    }
    pub fn status(&self) -> serde_json::Value {
        let state = if self.unavailable {
            "unavailable"
        } else if self.nav.url.borrow().is_empty() {
            "blank"
        } else if self.nav.loading.get() {
            "loading"
        } else if self.nav.error.get() {
            "failed"
        } else {
            "ready"
        };
        let (back, forward) = self.history();
        serde_json::json!({"id":self.id,"title":self.label(),"url":self.url(),"state":state,"address_empty":if self.editing {self.draft.is_empty()} else {self.nav.url.borrow().is_empty()},"zoom_percent":self.nav.zoom.get(),"can_go_back":back,"can_go_forward":forward})
    }
    pub fn set_zoom(&self, percent: u16) -> bool {
        self.nav.set_zoom(percent)
    }
    fn address_id(&self) -> egui::Id {
        egui::Id::new(("web-address", self.id))
    }
    // The child handles native input. Route shortcuts delivered to the parent
    // before window-wide zoom, leaving other controls and modal dialogs alone.
    pub fn shortcuts(&self, ctx: &Context, input: &mut egui::RawInput) {
        let Some(region) = self.region else { return };
        if input.events.is_empty() || !unobstructed(ctx, region) {
            return;
        }
        let keyboard = ctx.memory(|m| m.focused().is_none_or(|id| id == self.address_id()));
        let mut pointer = ctx.pointer_hover_pos();
        input.events.retain(|event| {
            match event {
                egui::Event::PointerMoved(pos) => pointer = Some(*pos),
                egui::Event::PointerGone => pointer = None,
                egui::Event::MouseWheel {
                    delta, modifiers, ..
                } if modifiers.ctrl
                    && !modifiers.alt
                    && !modifiers.shift
                    && delta.y != 0.
                    && pointer.is_some_and(|p| region.contains(p)) =>
                {
                    self.nav.zoom_step(if delta.y > 0. { 1 } else { -1 });
                    return false;
                }
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed,
                    ..
                } if keyboard && modifiers.ctrl && !modifiers.alt => {
                    let step = match key {
                        egui::Key::Plus | egui::Key::Equals => 1,
                        egui::Key::Minus => -1,
                        egui::Key::Num0 => 0,
                        _ => return true,
                    };
                    if *pressed {
                        self.nav.zoom_step(step);
                    }
                    return false;
                }
                _ => {}
            }
            true
        });
    }
    pub fn hide(&mut self) {
        self.area = None;
        self.region = None;
        #[cfg(windows)]
        if let Some(host) = &self.host {
            host.hide();
        }
    }
    pub fn clear_address(&mut self) {
        self.draft.clear();
        self.editing = true;
        self.invalid = false;
        self.focus = true;
        self.nav.wake();
    }

    pub fn navigate(&mut self, url: String) {
        self.invalid = false;
        self.editing = false;
        self.focus = false;
        self.unavailable = false;
        self.nav.title.borrow_mut().clear();
        self.nav.set_url(url.clone());
        self.nav.sync_address(&mut self.draft);
        self.nav.current.set(None);
        self.nav.loading.set(true);
        self.nav.error.set(false);
        self.nav.follow.take();
        #[cfg(windows)]
        if let Some(host) = &self.host
            && host.navigate(&url).is_err()
        {
            self.host = None;
        }
        self.nav.wake();
    }
    pub fn go(&mut self, back: bool) -> bool {
        #[cfg(windows)]
        if let Some(host) = &self.host {
            if back && host.can_go_back() {
                host.back();
            } else if !back && host.can_go_forward() {
                host.forward();
            } else {
                return false;
            }
            self.editing = false;
            self.focus = false;
            self.invalid = false;
            return true;
        }
        false
    }
    pub fn reload(&mut self) -> bool {
        if self.nav.url.borrow().is_empty() {
            return false;
        }
        self.invalid = false;
        self.editing = false;
        self.focus = false;
        #[cfg(windows)]
        if let Some(host) = &self.host {
            host.reload();
            return true;
        }
        self.navigate(self.url());
        true
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let locale = i18n::locale(&ctx);
        self.region = Some(ui.available_rect_before_wrap().intersect(ui.clip_rect()));
        if let Some(url) = self.nav.follow.take() {
            self.navigate(url);
        }
        let (back, forward) = self.history();
        let h = chrome::CONTROL;
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), h + 8.),
            egui::Sense::hover(),
        );
        ui.painter()
            .rect_filled(rect, 0, egui::Color32::from_gray(28));
        let mut bar = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(self.id)
                .max_rect(rect.shrink2(egui::vec2(6., 4.)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        bar.spacing_mut().item_spacing.x = 3.;
        if bar.available_width() > h * 3. + 105. {
            if tool(
                &mut bar,
                "web-back",
                "\u{ea9b}",
                locale.text("后退", "Back"),
                back,
            ) {
                self.go(true);
            }
            if tool(
                &mut bar,
                "web-forward",
                "\u{ea9c}",
                locale.text("前进", "Forward"),
                forward,
            ) {
                self.go(false);
            }
        }
        self.address_bar(&mut bar);
        if self.invalid {
            ui.colored_label(
                chrome::FAILED,
                locale.text(
                    "请输入有效的 HTTP(S) 网址或本地 HTML 文件的完整路径",
                    "Enter a valid HTTP(S) URL or an absolute local HTML path",
                ),
            );
        } else if self.nav.error.get() && self.nav.local.borrow().is_some() {
            ui.colored_label(
                chrome::FAILED,
                locale.text(
                    "无法打开本地 HTML，请检查文件路径和访问权限。",
                    "Could not open local HTML. Check the path and file permissions.",
                ),
            );
        }
        if self.unavailable {
            chrome::document_placeholder(
                ui,
                locale.text(
                    "无法启动 WebView2，请检查运行时后刷新。",
                    "WebView2 is unavailable. Check the runtime and reload.",
                ),
                chrome::SECONDARY,
                None,
            );
        } else if !self.nav.url.borrow().is_empty() {
            let rect = ui.available_rect_before_wrap().intersect(ui.clip_rect());
            self.area = Some(rect);
            ui.allocate_rect(rect, egui::Sense::hover());
            if self.nav.loading.get() {
                ui.painter().hline(
                    rect.x_range(),
                    rect.top(),
                    egui::Stroke::new(2., chrome::WORKING),
                );
            }
        }
    }

    fn address_bar(&mut self, bar: &mut Ui) {
        let ctx = bar.ctx().clone();
        let locale = i18n::locale(&ctx);
        let shell = bar.available_rect_before_wrap();
        bar.painter()
            .rect_filled(shell, ADDRESS_RADIUS, ADDRESS_FILL);
        let mut bar = bar.new_child(
            egui::UiBuilder::new()
                .id_salt("url")
                .max_rect(shell.shrink2(egui::vec2(3., 2.)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        bar.spacing_mut().item_spacing.x = 1.;
        let slot = bar.max_rect().height() + bar.spacing().item_spacing.x;
        let width = bar.available_width();
        let show_reload = width >= 2. * slot + 85.;
        let show_clear = width >= 3. * slot + 105.;
        let show_icon = width >= 3. * slot + 135.;
        let id = self.address_id();
        if !self.editing {
            self.nav.sync_address(&mut self.draft);
        }
        const PERCENT_WIDTH: f32 = 54.;
        let zoom_width = PERCENT_WIDTH + bar.spacing().item_spacing.x;
        let actions = slot * (1 + u8::from(show_reload) + u8::from(show_clear)) as f32;
        let show_zoom = self.nav.zoom.get() != 100 && width >= actions + zoom_width + 110.;
        let reserve = if show_zoom { zoom_width } else { 0. };
        let w = (width - actions - reserve).max(1.);
        let margin = egui::Margin {
            left: if show_icon { 29 } else { 6 },
            right: 4,
            top: 2,
            bottom: 2,
        };
        crate::appearance::text_input_style(&mut bar);
        let field = bar.add_sized(
            [w, bar.max_rect().height()],
            egui::TextEdit::singleline(&mut self.draft)
                .margin(margin)
                .frame(egui::Frame::NONE.inner_margin(margin))
                .id(id)
                .vertical_align(egui::Align::Center)
                .hint_text(locale.text(
                    "输入网址或本地 HTML 路径，按回车打开",
                    "Enter a web address or local HTML path",
                ))
                .char_limit(MAX_URL + 1),
        );
        if show_icon {
            chrome::codicon(
                bar.painter(),
                egui::pos2(shell.left() + 17., shell.center().y),
                "\u{eb01}",
                chrome::SECONDARY,
            );
        }
        // A CLI request can arrive while Windows has another app in front.
        // Wait for foreground focus before treating a blur as cancellation.
        if self.focus && bar.input(|i| i.focused) {
            field.request_focus();
            self.focus = false;
        }
        let focus = bar.visuals().selection.stroke;
        let border = if field.has_focus() {
            focus
        } else {
            let hover = bar.rect_contains_pointer(shell);
            egui::Stroke::new(
                focus.width,
                egui::Color32::from_gray(if hover { 100 } else { 73 }),
            )
        };
        bar.painter()
            .rect_stroke(shell, ADDRESS_RADIUS, border, egui::StrokeKind::Inside);
        let enter = field.lost_focus() && bar.input(|i| i.key_pressed(egui::Key::Enter));
        if field.changed() {
            self.editing = true;
            self.invalid = false;
        }
        if show_zoom {
            let percent = self.nav.zoom.get();
            let (rect, _) = bar.allocate_exact_size(
                egui::vec2(PERCENT_WIDTH, bar.max_rect().height()),
                egui::Sense::hover(),
            );
            let font = egui::TextStyle::Body.resolve(bar.style());
            if chrome::navigation_action(
                &mut bar,
                rect,
                egui::Id::new("web-zoom-reset"),
                locale.text("恢复网页缩放至 100%", "Reset page zoom to 100%"),
                |p, color| {
                    p.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("{percent}%"),
                        font,
                        color,
                    );
                },
            )
            .clicked()
            {
                self.nav.zoom_step(0);
            }
        }
        if show_reload
            && tool(
                &mut bar,
                "web-reload",
                "\u{eb37}",
                locale.text("刷新", "Reload"),
                !self.nav.url.borrow().is_empty(),
            )
        {
            self.reload();
        }
        let go = tool(
            &mut bar,
            "web-go",
            "\u{ea9c}",
            locale.text("转到", "Go"),
            !self.draft.trim().is_empty(),
        );
        if show_clear
            && tool(
                &mut bar,
                "web-clear-address",
                "\u{ea76}",
                locale.text("清空地址栏", "Clear address"),
                !self.draft.is_empty(),
            )
        {
            self.clear_address();
            field.request_focus();
        } else if go || enter {
            if let Some(url) = address(&self.draft) {
                self.navigate(url);
            } else {
                self.invalid = true;
                self.editing = true;
                field.request_focus();
            }
        } else if self.editing
            && !self.focus
            && !field.has_focus()
            && !bar.input(|i| i.pointer.any_down())
        {
            // Clicking Go blurs the field on press. Keep its draft until release.
            self.editing = false;
            self.invalid = false;
            ctx.request_repaint();
        }
    }

    pub fn finish(&mut self, ctx: &Context, window: &impl HasWindowHandle) {
        let Some(area) = self.area.take().filter(|r| r.is_positive()) else {
            #[cfg(windows)]
            if let Some(host) = &self.host {
                host.hide();
            }
            return;
        };
        #[cfg(windows)]
        {
            if self.host.is_none() && !self.unavailable {
                self.host = window
                    .window_handle()
                    .ok()
                    .and_then(|handle| match handle.as_raw() {
                        RawWindowHandle::Win32(win) => {
                            super::native::Host::website(ctx, win.hwnd, self.nav.clone()).ok()
                        }
                        _ => None,
                    });
            }
            if let Some(host) = &self.host
                && host.update(ctx, area, unobstructed(ctx, area)).is_ok()
            {
                return;
            }
            self.host = None;
        }
        self.unavailable = true;
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;
    use egui::{Event, Id, Modifiers, PointerButton, Pos2, RawInput, vec2};

    #[test]
    fn address_supports_local_servers_and_web_but_never_script_schemes() {
        for (input, url) in [
            ("example.com", "https://example.com/"),
            (
                " localhost:8080/index.html ",
                "http://localhost:8080/index.html",
            ),
            ("127.0.0.1:3000", "http://127.0.0.1:3000/"),
            ("[::1]:8000", "http://[::1]:8000/"),
            (
                "HTTPS://EXAMPLE.COM/a b?q=1#test",
                "https://example.com/a%20b?q=1#test",
            ),
            (
                "example.com/a?next=https://example.org",
                "https://example.com/a?next=https://example.org",
            ),
        ] {
            assert_eq!(address(input).as_deref(), Some(url), "{input}");
        }
        for input in [
            "",
            "//bad.com",
            "file:///C:/data.txt",
            "http:///foo",
            "http://",
            "about:blank",
            "https://user:pass@example.com",
            r"C:\data\index.txt",
            "javascript:alert(1)",
            "localhost:65536",
            "data:text/html,hi",
            "mailto:foo@bar.com",
            "a\nb",
            "https://example.com/\u{202e}foo",
        ] {
            assert_eq!(address(input), None, "{input}");
        }
        assert!(address(&"a".repeat(MAX_URL + 1)).is_none());
    }

    #[test]
    fn superseded_navigation_cannot_finish_a_new_request() {
        let mut page = Page::new(&Context::default(), None);
        page.nav.started(1);
        page.navigate("https://example.com/".into());
        assert!(!page.nav.completed(1, false));
        page.nav.started(2);
        assert!(!page.nav.completed(1, true));
        assert_eq!(page.status()["state"], "loading");
        assert!(page.nav.completed(2, false));
        assert_eq!(page.status()["state"], "failed");
    }

    #[test]
    fn clicking_an_existing_address_after_loading_allows_typing_and_navigation() {
        let ctx = Context::default();
        crate::appearance::setup(&ctx);
        ctx.set_zoom_factor(1.10);
        let mut page = Page::new(&ctx, Some("https://example.com/sign_in".into()));
        page.nav.started(1);
        page.nav.completed(1, true);
        let frame = |page: &mut Page, events| {
            let _ = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 720.))),
                    events,
                    ..Default::default()
                },
                |ui| page.show(ui),
            );
        };
        for _ in 0..3 {
            frame(&mut page, vec![]);
        }
        let go = ctx.read_response(Id::new("web-go")).unwrap().rect;
        let pos = egui::pos2(180., go.center().y);
        frame(&mut page, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &mut page,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(
            &mut page,
            vec![key(egui::Key::A, Modifiers::COMMAND | Modifiers::CTRL)],
        );
        frame(&mut page, vec![Event::Text("localhost:8765".into())]);
        assert_eq!(page.draft, "localhost:8765");
        frame(&mut page, vec![key(egui::Key::Enter, Modifiers::NONE)]);
        assert_eq!(page.url(), "http://localhost:8765/");
    }

    #[test]
    fn web_zoom_and_address_style_stay_local_to_the_tab() {
        for language in [Language::ZhCn, Language::En] {
            for scale in [1., 1.1, 1.33] {
                let ctx = Context::default();
                crate::appearance::setup(&ctx);
                i18n::apply(&ctx, language);
                ctx.set_zoom_factor(scale);
                let mut page = Page::new(&ctx, None);
                let other = Page::new(&ctx, None);
                let frame = |page: &mut Page, events| {
                    ctx.run_ui(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(850., 440.))),
                            events,
                            ..Default::default()
                        },
                        |ui| page.show(ui),
                    )
                };
                frame(&mut page, vec![]);
                let output = frame(&mut page, vec![]);
                assert!(
                    output
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                    if r.stroke.color == crate::appearance::INPUT_FOCUS && r.stroke.width <= 0.8))
                );
                assert!(
                    !output
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                     if t.galley.text().contains("example.com")))
                );
                for (key, expected) in [
                    (egui::Key::Plus, 110),
                    (egui::Key::Minus, 100),
                    (egui::Key::Num0, 100),
                ] {
                    let mut input = RawInput {
                        events: vec![Event::Key {
                            key,
                            modifiers: Modifiers::CTRL,
                            pressed: true,
                            physical_key: None,
                            repeat: false,
                        }],
                        ..Default::default()
                    };
                    page.shortcuts(&ctx, &mut input);
                    assert!(input.events.is_empty());
                    assert_eq!(page.nav.zoom.get(), expected);
                }
                page.navigate("https://example.com/".into());
                frame(&mut page, vec![]);
                let button = |name| ctx.read_response(Id::new(name)).map(|r| r.rect);
                assert!(button("web-zoom-reset").is_none());
                let go = button("web-go").unwrap();
                let mut wheel = RawInput {
                    events: vec![
                        Event::PointerMoved(egui::pos2(220., 180.)),
                        Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Line,
                            delta: vec2(0., 3.),
                            modifiers: Modifiers::CTRL,
                            phase: egui::TouchPhase::Move,
                        },
                    ],
                    ..Default::default()
                };
                page.shortcuts(&ctx, &mut wheel);
                assert_eq!(page.nav.zoom.get(), 110);
                assert_eq!(wheel.events.len(), 1);
                assert_eq!(crate::zoom::input(&mut wheel, scale), None);
                assert!(page.set_zoom(125));
                frame(&mut page, vec![]);
                let reset = button("web-zoom-reset").unwrap();
                assert!(reset.right() <= go.left());
                let pos = reset.center();
                frame(&mut page, vec![Event::PointerMoved(pos)]);
                assert_eq!(button("web-zoom-reset"), Some(reset));
                for pressed in [true, false] {
                    frame(
                        &mut page,
                        vec![Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        }],
                    );
                    assert_eq!(button("web-zoom-reset"), Some(reset));
                    assert_eq!(button("web-go"), Some(go));
                }
                frame(&mut page, vec![Event::PointerMoved(Pos2::ZERO)]);
                assert_eq!(button("web-go"), Some(go));
                // read_response can fall back to last frame's hit targets.
                frame(&mut page, vec![]);
                assert!(button("web-zoom-reset").is_none());
                assert_eq!(page.status()["zoom_percent"], 100);
                assert_eq!(other.nav.zoom.get(), 100);
                assert_eq!(ctx.zoom_factor(), scale);
                assert!(!page.set_zoom(501));
                assert!(page.set_zoom(500));
                page.nav.zoom_step(1);
                assert_eq!(page.nav.zoom.get(), 500);
                assert!(page.set_zoom(25));
                page.nav.zoom_step(-1);
                assert_eq!(page.nav.zoom.get(), 25);
            }
        }
    }

    #[test]
    fn clear_address_in_background_survives_until_the_window_regains_focus() {
        for language in [Language::ZhCn, Language::En] {
            let ctx = Context::default();
            crate::appearance::setup(&ctx);
            i18n::apply(&ctx, language);
            ctx.set_zoom_factor(1.1);
            let url = "https://example.com/".to_string();
            let mut page = Page::new(&ctx, Some(url.clone()));
            let frame = |page: &mut Page, focused, events| {
                let _ = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540., 300.))),
                        focused,
                        events,
                        ..Default::default()
                    },
                    |ui| page.show(ui),
                );
            };
            frame(&mut page, false, vec![]);
            page.clear_address();
            for focused in [false, false, true, true] {
                frame(&mut page, focused, vec![]);
                assert_eq!(page.status()["address_empty"], true);
                assert_eq!(page.url(), url);
            }
            frame(&mut page, true, vec![Event::Text("localhost:3001".into())]);
            assert_eq!(page.draft, "localhost:3001");
            ctx.memory_mut(|m| m.surrender_focus(page.address_id()));
            frame(&mut page, true, vec![]);
            assert_eq!(page.status()["address_empty"], false);
            assert_eq!(page.url(), url);
        }
    }

    #[test]
    fn clearing_address_keeps_page_and_toolbar_stable() {
        for language in [Language::ZhCn, Language::En] {
            for scale in [1.0, 1.1, 1.33] {
                let ctx = Context::default();
                crate::appearance::setup(&ctx);
                i18n::apply(&ctx, language);
                ctx.set_zoom_factor(scale);
                let url = format!("https://example.com/{}", "a".repeat(200));
                let mut page = Page::new(&ctx, Some(url.clone()));
                let frame = |page: &mut Page, events| {
                    let output = ctx.run_ui(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540., 300.))),
                            events,
                            ..Default::default()
                        },
                        |ui| page.show(ui),
                    );
                    let shell = output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(r) if r.fill == ADDRESS_FILL => Some(r.rect),
                            _ => None,
                        })
                        .unwrap();
                    let actions = ["web-reload", "web-go", "web-clear-address"]
                        .map(|name| ctx.read_response(Id::new(name)).map(|r| r.rect));
                    (shell, actions)
                };
                // Allow the pending zoom and the previous frame's hit targets to settle.
                for _ in 0..3 {
                    frame(&mut page, vec![]);
                }
                let before = frame(&mut page, vec![]);
                let rects = before.1.map(Option::unwrap);
                assert!(
                    rects.iter().all(|r| before.0.contains_rect(*r)),
                    "layout {before:?} scale {scale}"
                );
                assert!(rects.windows(2).all(|p| p[0].right() <= p[1].left()));
                for btn in rects {
                    assert_eq!(
                        frame(&mut page, vec![Event::PointerMoved(btn.center())]),
                        before
                    );
                    assert_eq!(
                        frame(&mut page, vec![Event::PointerMoved(Pos2::ZERO)]),
                        before
                    );
                }
                let pos = rects[2].center();
                frame(&mut page, vec![Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    assert_eq!(
                        frame(
                            &mut page,
                            vec![Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            }]
                        ),
                        before
                    );
                }
                assert_eq!(page.status()["address_empty"], true);
                assert_eq!(page.url(), url);
                assert!(ctx.memory(|m| m.has_focus(page.address_id())));
                assert_eq!(
                    frame(&mut page, vec![Event::PointerMoved(Pos2::ZERO)]).0,
                    before.0
                );
                frame(&mut page, vec![Event::Text("localhost:3001".into())]);
                assert_eq!(page.draft, "localhost:3001");
                ctx.memory_mut(|m| m.surrender_focus(page.address_id()));
                frame(&mut page, vec![]);
                assert_eq!(frame(&mut page, vec![]), before);
                assert_eq!(page.draft, url);
            }
        }
    }

    #[test]
    fn address_go_and_enter_are_stable_across_focus_changes_and_redirects() {
        for language in [Language::ZhCn, Language::En] {
            for zoom in [1.0, 1.33] {
                let ctx = Context::default();
                crate::appearance::setup(&ctx);
                i18n::apply(&ctx, language);
                ctx.set_zoom_factor(zoom);
                let mut page = Page::new(&ctx, None);
                let frame = |page: &mut Page, events| {
                    let _ = ctx.run_ui(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(850., 440.))),
                            events,
                            ..Default::default()
                        },
                        |ui| page.show(ui),
                    );
                };
                frame(&mut page, vec![]);
                frame(&mut page, vec![Event::Text("localhost:3000".into())]);
                let rect = || ctx.read_response(Id::new("web-go")).unwrap().rect;
                let before = rect();
                let pos = before.center();
                frame(&mut page, vec![Event::PointerMoved(pos)]);
                assert_eq!(rect(), before);
                for pressed in [true, false] {
                    frame(
                        &mut page,
                        vec![Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        }],
                    );
                    assert_eq!(rect(), before);
                }
                assert_eq!(page.url(), "http://localhost:3000/");
                frame(&mut page, vec![Event::PointerMoved(Pos2::ZERO)]);
                assert_eq!(rect(), before);
                let mut page = Page::new(&ctx, None);
                frame(&mut page, vec![]);
                frame(&mut page, vec![Event::Text("example.com".into())]);
                frame(
                    &mut page,
                    vec![Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                );
                assert_eq!(page.url(), "https://example.com/");
                page.nav.set_url("https://example.org/".into());
                frame(&mut page, vec![]);
                assert_eq!(page.draft, "https://example.org/");
                page.clear_address();
                frame(&mut page, vec![]);
                frame(
                    &mut page,
                    vec![Event::Paste("C:/demo/%E8%81%9A%E5%90%88.html".into())],
                );
                frame(
                    &mut page,
                    vec![Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                );
                assert_eq!(page.url(), "file:///C:/demo/%E8%81%9A%E5%90%88.html");
                assert_eq!(page.label(), "聚合.html");
                frame(&mut page, vec![]);
                assert_eq!(page.draft, r"C:\demo\聚合.html");
                assert_eq!(address(&page.draft), Some(page.url()));
                page.nav.set_url("file:///C:/test.htm?a=b#s".into());
                frame(&mut page, vec![]);
                assert_eq!(page.draft, page.url());
                page.nav.set_url("https://example.org/".into());
                frame(&mut page, vec![]);
                assert_eq!(page.draft, page.url());
            }
        }
    }
}
