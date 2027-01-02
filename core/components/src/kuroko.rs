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
pub enum KurokoDoes {
    /// Does what you ask for. Where something is, it shows.
    Work,
    /// Points at things and explains, and never touches anything.
    Show,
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
    /// The model for talking in real time, if it has one. It hears you and sees the window as a film, and answers by voice.
    #[setting(child, default = "")]
    pub live: String,
    /// The model that turns speech into text, if this service shall hear you.
    #[setting(child, default = "")]
    pub hears: String,
    /// The model that speaks, if this service shall read the answers out.
    #[setting(child, default = "")]
    pub speaks: String,
    /// The voice, by its name there. Empty for the usual one.
    #[setting(child, default = "")]
    pub voice: String,
    /// Whether the model can look at pictures. Then it also sees programs that say nothing about themselves, such as games.
    #[setting(child, default = true)]
    pub sees: bool,
    /// What a million words (tokens) cost that are sent, in your money. It is needed for the limits.
    #[setting(child, default = 0.0, range = 0.0..=10_000.0, title = "Price for what is sent")]
    pub price_sent: f64,
    /// What a million words (tokens) cost that come back.
    #[setting(child, default = 0.0, range = 0.0..=10_000.0, title = "Price for what comes back")]
    pub price_received: f64,
    /// What a minute of speech costs that it hears.
    #[setting(child, default = 0.0, range = 0.0..=100.0, title = "Price for a minute heard")]
    pub price_heard: f64,
    /// What a million letters cost that it reads out.
    #[setting(child, default = 0.0, range = 0.0..=10_000.0, title = "Price for what is read out")]
    pub price_spoken: f64,
}

/// Other programs that give the assistant more to work with, such as a calendar. They speak MCP.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct ToolService {
    /// What you call it.
    #[setting(positional, identity)]
    pub name: String,
    /// The command that starts it, or its address with `https://`.
    #[setting(child)]
    pub from: String,
    /// The tools that may be used without a question, with commas between them. `iterumctl kuroko tools` lists them. All others are asked about each time.
    #[setting(child, default = "")]
    pub allow: String,
}

/// Several steps with a name. Say or write the name, and they are done again, without any model.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Routine {
    /// What you call it, such as Morning.
    #[setting(positional, identity)]
    pub name: String,
    /// The steps, one after the other. "Remember this as Morning" writes them for you.
    #[setting(child, node = "step", default = Vec::new())]
    pub steps: Vec<String>,
}

impl ToolService {
    pub fn allows(&self, tool: &str) -> bool {
        self.allow.split(',').any(|t| t.trim() == tool)
    }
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
    /// Listens when you press the key for talking, or the microphone in its field. What you say becomes text on this PC.
    #[setting(default = false)]
    pub listens: bool,
    /// Wakes up when you say its name: "Kuroko, open Files". For that the microphone is on all the time, except while the screen is locked. What it hears before its name stays on this PC and is forgotten within seconds.
    #[setting(default = false)]
    pub wakes: bool,
    /// Talks in real time with the service that thinks, if it has a model for that. Your voice and the picture of the window in use then go to that service for as long as the talk lasts.
    #[setting(default = false)]
    pub live: bool,
    /// The languages you speak. This PC hears `en`, `de` and `es`, and all others need a service under "Hears with". None means the one of the desktop.
    #[setting(node = "language", default = Vec::new(), title = "You speak")]
    pub languages: Vec<String>,
    /// The service that hears what this PC doesn't understand by itself. Your voice then goes there, and only for such sentences. Empty for this PC.
    #[setting(default = "", advanced, title = "Hears with")]
    pub hears_with: String,
    /// Reads its answers out.
    #[setting(default = false)]
    pub speaks: bool,
    /// The service that reads the answers out. Empty for the voice of this PC.
    #[setting(default = "", advanced, title = "Speaks with")]
    pub speaks_with: String,
    /// Nothing leaves this PC, whatever else is chosen.
    #[setting(default = false)]
    pub only_here: bool,
    /// Whether it does things, or only shows you how.
    #[setting(default = KurokoDoes::Work, title = "What it does")]
    pub does: KurokoDoes,
    /// What you are asked about before it is done.
    #[setting(default = AsksFor::Usual, title = "Asks before")]
    pub ask: AsksFor,
    /// A small companion flies to each thing that is used, so that you can follow.
    #[setting(default = true)]
    pub companion: bool,
    /// How fast the companion flies. 1 is normal, and 2 twice as fast.
    #[setting(default = 1.0, range = 0.2..=5.0)]
    pub companion_speed: f64,
    /// The colour of everything it draws and of its words. `accent` is the accent colour.
    #[setting(default = "accent", kind = "Color", suggest = "accent")]
    pub color: String,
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
    /// Chains of steps with a name. After Kuroko did something well, say "remember this as Morning".
    #[setting(node = "routine", records, advanced)]
    pub routines: Vec<Routine>,
    /// More tools, from other programs.
    #[setting(node = "tools", records, advanced)]
    pub tools: Vec<ToolService>,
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
    tr_later("Another program does this."),
    tr_later("It can't be said what this does."),
    tr_later("The PC is locked."),
    tr_later("This program is left out in the settings."),
    tr_later("The question for the administrator's password is answered only by you."),
    tr_later("Passwords are typed only by you."),
    tr_later("You want to be shown how, so I don't do it myself."),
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
    tr_later("There is nothing to remember yet."),
    tr_later("Remembered. Say its name to do it again."),
    tr_later("There is no such number on the screen."),
    tr_later("You may not look into this window."),
    tr_later("No window is in use."),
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
    tr_later("It doesn't listen. That can be switched on in Settings."),
    tr_later("The model for \"{}\" isn't there yet. Settings fetches it."),
    tr_later("What came isn't what it should be, so it was deleted."),
    tr_later("Nobody signed in, so it was ended."),
    tr_later("The password store was not opened."),
];

impl Kuroko {
    pub fn service(&self, name: &str) -> Option<&ModelService> {
        self.services.iter().find(|s| s.name == name)
    }
}
