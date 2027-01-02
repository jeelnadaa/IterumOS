// SPDX-License-Identifier: GPL-3.0-or-later
//! Kuroko, the assistant (SPEC section 14), and the services it may use.

use iterum_schema::{Choice, Component};

use crate::tr_later;

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsksFor {
    /// What sends, pays, deletes, installs or protects, and everything you didn't ask for.
    Usual,
    /// Every single step.
    Everything,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaks {
    /// The way OpenAI's service is spoken to. Most others understand it too, and so do programs for models on this PC.
    #[choice(title = "OpenAI")]
    Openai,
    /// The way Anthropic's service is spoken to.
    Anthropic,
}

/// A service with models: in the cloud, in your house or on this PC. Its key is never written here, but kept in the password store.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct ModelService {
    /// What you call it.
    #[setting(positional, identity)]
    pub name: String,
    /// The way it is spoken to.
    #[setting(child, default = Speaks::Openai)]
    pub way: Speaks,
    /// Where it is, such as `https://api.example.org/v1` or `http://localhost:11434/v1`.
    #[setting(child)]
    pub address: String,
    /// The model that thinks. `iterumctl kuroko models` lists what there is.
    #[setting(child, default = "")]
    pub model: String,
    /// Further lines for each question, such as `X-Team: home`. Nothing secret belongs here.
    #[setting(child, default = "")]
    pub header: String,
    /// For signing in: the name your program has there (client ID).
    #[setting(child, default = "")]
    pub client: String,
    /// For signing in: the page that opens in the browser.
    #[setting(child, default = "", title = "Page for signing in")]
    pub sign_in_page: String,
    /// For signing in with a code on another device: where the code comes from.
    #[setting(child, default = "", title = "Page for a code")]
    pub code_page: String,
    /// For signing in: where the token comes from.
    #[setting(child, default = "", title = "Page for the token")]
    pub token_page: String,
    /// For signing in: the rights that are asked for.
    #[setting(child, default = "")]
    pub rights: String,
    /// What a million words (tokens) cost that are sent, in your money. It is needed for the limits.
    #[setting(child, default = 0.0, range = 0.0..=10_000.0, title = "Price for what is sent")]
    pub price_sent: f64,
    /// What a million words (tokens) cost that come back.
    #[setting(child, default = 0.0, range = 0.0..=10_000.0, title = "Price for what comes back")]
    pub price_received: f64,
}

/// The assistant. It does what you write, and is off until you switch it on.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System", title = "Kuroko, the assistant")]
pub struct Kuroko {
    /// Switches the assistant on. Simple sentences work at once, without the internet and without a model.
    #[setting(default = false)]
    pub enabled: bool,
    /// What thinks about everything that isn't a simple sentence: the name of a service below. Empty for nothing.
    #[setting(default = "", advanced, title = "Ask first")]
    pub thinking: String,
    /// The service that is used when the first one doesn't answer. Empty for none.
    #[setting(default = "", advanced, title = "If it doesn't answer")]
    pub instead: String,
    /// Nothing leaves this PC, whatever else is chosen.
    #[setting(default = false)]
    pub only_here: bool,
    /// What you are asked about before it is done.
    #[setting(default = AsksFor::Usual, title = "Asks before")]
    pub ask: AsksFor,
    /// Programs it never looks into and never works in, by their ID.
    #[setting(node = "leave-out", default = Vec::new())]
    pub leave_out: Vec<String>,
    /// The most it may cost in a day, in your money. 0 for no limit.
    #[setting(default = 0.0, range = 0.0..=10_000.0, title = "Limit for a day")]
    pub limit_day: f64,
    /// The most it may cost in a month. 0 for no limit.
    #[setting(default = 0.0, range = 0.0..=100_000.0, title = "Limit for a month")]
    pub limit_month: f64,
    /// Services with models.
    #[setting(node = "service", records, advanced)]
    pub services: Vec<ModelService>,
}

/// What the service says to the person. It speaks English, and who shows it translates it: with [`tr_later`] these sentences
/// are in the list of texts. One with a name in it has `{}` there.
pub const KUROKO_SAYS: &[&str] = &[
    tr_later("This goes to somebody else."),
    tr_later("This costs money."),
    tr_later("This may be gone for good."),
    tr_later("This changes which programs are installed."),
    tr_later("This changes what protects you."),
    tr_later("Something unsaved may be lost."),
    tr_later("You didn't ask for this."),
    tr_later("You want to be asked about everything."),
    tr_later("It can't be said what this does."),
    tr_later("The PC is locked."),
    tr_later("This program is left out in the settings."),
    tr_later("The question for the administrator's password is answered only by you."),
    tr_later("Passwords are typed only by you."),
    tr_later("There is no such action."),
    tr_later("Commands are started only by you."),
    tr_later("My own rights are changed only by you."),
    tr_later("That isn't the address of a page."),
    tr_later("You said no."),
    tr_later("Something else is on the screen now."),
    tr_later("It was stopped."),
    tr_later("I don't know these words, and no model is connected."),
    tr_later("There is no program called \"{}\"."),
    tr_later("There is no \"{}\" in this window."),
    tr_later("\"{}\" can't be pressed."),
    tr_later("This window doesn't say what is in it."),
    tr_later("Something else is in front of it."),
    tr_later("There is no speaker."),
    tr_later("This screen has no brightness to set."),
    tr_later("Your time is up."),
    tr_later("There is no service called \"{}\" in the settings."),
    tr_later("\"{}\" isn't on this PC, and nothing may leave it."),
    tr_later("\"{}\" has no key yet. Settings or `iterumctl kuroko connect` takes it."),
    tr_later("There is a limit for the costs, but what \"{}\" costs isn't known. Its price can be entered in Settings."),
    tr_later("The limit for today is reached, so nothing more is sent."),
    tr_later("The limit for this month is reached, so nothing more is sent."),
    tr_later("This task would cost more than you allowed."),
    tr_later("It took too many steps, so it was ended."),
    tr_later("You have to sign in again."),
    tr_later("Nobody signed in, so it was ended."),
    tr_later("The password store was not opened."),
];

impl Kuroko {
    pub fn service(&self, name: &str) -> Option<&ModelService> {
        self.services.iter().find(|s| s.name == name)
    }
}
