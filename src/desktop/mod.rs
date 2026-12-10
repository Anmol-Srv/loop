//! The native macOS app.
//!
//! Feature-gated behind `app` so the server binary does not carry a GUI stack:
//!   cargo build --features app --bin acp-app

pub mod design;
pub mod menu;
pub mod net;
pub mod notify;
pub mod views;

// One credential store, shared with the CLI.
pub use crate::cli::creds;
use net::Net;

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Tab {
    Inbox,
    Home,
    MyTasks,
    AllTasks,
    Projects,
    Agents,
    Todo,
    Settings,
}

pub struct App {
    pub net: Option<Net>,
    pub tab: Tab,
    /// Set when a project is opened; `None` shows the project list.
    pub project: Option<String>,
    /// Set when a task is opened; takes over the central panel.
    pub task: Option<String>,
    pub scopes: Vec<String>,
    pub login: views::login::State,
    pub board: views::board::State,
    pub palette: views::palette::State,
    pub settings: views::settings::State,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        design::theme::install(&cc.egui_ctx);
        menu::install(&cc.egui_ctx, views::chrome::VERSION);
        notify::listen(cc.egui_ctx.clone());
        // The type scale is tuned for a comfortable reading size on a Mac's
        // scaled display, where egui's default points come out small. This is
        // one knob instead of nudging every token.
        cc.egui_ctx.set_zoom_factor(1.15);

        let mut app = Self {
            net: None,
            tab: Tab::Inbox,
            project: None,
            task: None,
            scopes: Vec::new(),
            login: views::login::State::default(),
            board: views::board::State::default(),
            palette: views::palette::State::default(),
            settings: views::settings::State::default(),
        };

        if let Some(token) = creds::load() {
            app.connect(token, &cc.egui_ctx);
        }
        app
    }

    pub fn connect(&mut self, token: String, ctx: &egui::Context) {
        let net = Net::spawn(creds::base_url(), token, ctx.clone());
        self.net = Some(net);
        // `whoami` doubles as the credential check: the server rejects a bad
        // token before we show anything.
        if let Some(n) = self.net.as_mut() {
            n.get("__me", "/api/user/me");
        }
    }

    pub fn can_write(&self) -> bool {
        self.scopes.iter().any(|s| s == "write")
    }

    pub fn sign_out(&mut self) {
        // Only this workspace: the others keep their sign-in.
        let _ = creds::forget(&creds::base_url());
        let _ = creds::clear();
        self.net = None;
        self.scopes.clear();
        self.project = None;
        self.task = None;
        self.board = views::board::State::default();
        // Reset the whole login screen, error text included, so the next sign-in
        // does not open on the last one's failure.
        self.login = views::login::State::default();
    }

    /// Make `w` the workspace on screen. Everything page-level is dropped so
    /// nothing from the last workspace shows in this one; a workspace with no
    /// sign-in lands on the sign-in screen with its server filled in.
    pub fn switch_workspace(&mut self, w: &creds::Workspace, ctx: &egui::Context) {
        // A private workspace with no sign-in cannot be signed back in to from
        // the login screen — its account has no password. Stay put and show
        // where to reconnect it instead of a login it cannot pass.
        if w.private && w.token.is_none() {
            views::settings::open_section(self, views::settings::Section::Account);
            design::widgets::toast(ctx, format!("{} needs reconnecting \u{2014} see Settings \u{203a} Account.", w.name), true);
            return;
        }
        let from = creds::active().filter(|a| a.token.is_some() && a.server != w.server);
        if let Err(e) = creds::activate(w) {
            views::chrome::switch_failed(ctx, &e);
            return;
        }
        self.net = None;
        self.scopes.clear();
        self.tab = Tab::Inbox;
        self.project = None;
        self.task = None;
        self.board = views::board::State::default();
        self.palette = views::palette::State::default();
        self.settings = views::settings::State::default();
        self.login = views::login::State::default();
        // Per-page filters and layouts belong to the last workspace.
        design::theme::reset_page_state(ctx);
        match &w.token {
            Some(token) => self.connect(token.clone(), ctx),
            None => {
                self.login.server = w.server.clone();
                self.login.back = from;
            }
        }
    }

    /// Leave for the sign-in screen to add another workspace, remembering the
    /// one on screen so the screen can offer the way back.
    pub fn add_workspace(&mut self) {
        self.net = None;
        self.scopes.clear();
        self.project = None;
        self.task = None;
        self.board = views::board::State::default();
        let mut login = views::login::State::default();
        login.server.clear();
        login.back = creds::active().filter(|w| w.token.is_some());
        self.login = login;
    }

    fn guard_close(&self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        let dialog = ctx.memory(|m| m.top_modal_layer().is_some());
        let attaching = views::task::attaching() || views::new_task::attaching(self);
        if !dialog && !attaching {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        if dialog {
            let escape = |pressed| egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            ctx.input_mut(|i| i.events.extend([escape(true), escape(false)]));
        } else {
            design::widgets::toast(ctx, "Loop is still attaching files. Close it once they\u{2019}re up.", true);
        }
    }

    fn absorb_identity(&mut self) {
        let Some(net) = self.net.as_mut() else { return };
        net.get_once("__me", "/api/user/me");

        if let Some(data) = net.data("__me") {
            if self.scopes.is_empty() {
                self.scopes = data
                    .get("scopes")
                    .and_then(|s| s.as_array())
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
            }
        }

        // Any 401, from whichever view asked: the stored credential is no
        // longer good. Sign out first, since it clears the login screen, and
        // this one message is worth carrying back to it.
        if net.session_ended {
            self.sign_out();
            self.login.error = Some("Your session ended \u{2014} sign in again.".into());
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        menu::deliver(ui.ctx());
        self.frame(ui);
        design::widgets::secure_input(ui.ctx());
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        menu::route(raw_input);
    }
}

impl App {
    /// One frame of the whole app. Public so `tests/page_render.rs` can drive
    /// the real app — real views, real fetches against a real server —
    /// without an `eframe::Frame`, which only a native window can make.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        self.guard_close(ui.ctx());
        design::theme::follow(ui.ctx());
        if let Some(net) = self.net.as_mut() {
            net.pump();
        }
        views::task::pump_uploads(self, ui.ctx());

        if self.net.is_none() {
            views::login::ui(self, ui);
            return;
        }

        self.absorb_identity();
        if self.net.is_none() {
            views::login::ui(self, ui);
            return;
        }

        views::chrome::ui(self, ui);
        if let Some(net) = self.net.as_mut() {
            net.tick(ui.ctx());
        }
    }
}
