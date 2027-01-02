// SPDX-License-Identifier: GPL-3.0-or-later
//! What Kuroko may do (SPEC section 14, "Safe, and nobody's business").
//!
//! The rules are here and not in what a model is told: a model can be talked into something, and this can't.

use iterum_components::Action;
use iterum_schema::Choice;

use crate::step::Step;

/// Where a step comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// A person said or typed it, in words that are known without a model.
    Person,
    /// A model made it out of what a person asked for.
    Model,
    /// A model made it while it was reading something from the screen, a page or a file. Somebody else may have written that.
    Read,
}

/// Why something is asked about first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    /// It goes to somebody, or can be seen by others.
    Sends,
    Pays,
    /// It is gone for good.
    Deletes,
    Installs,
    /// Accounts, rights and what protects the PC.
    Protects,
    /// Unsaved work may be lost.
    Ends,
    /// It was only read somewhere, and nobody asked for it.
    NotAsked,
    /// The person wants to be asked about everything.
    Always,
    /// Another program does it, and what that is can't be known here.
    Elsewhere,
    /// The button has no name, or one in a writing these rules can't read.
    Unclear,
}

impl Why {
    /// What the person is told. Translated where it is shown.
    pub fn words(self) -> &'static str {
        match self {
            Self::Sends => "This goes to somebody else.",
            Self::Pays => "This costs money.",
            Self::Deletes => "This may be gone for good.",
            Self::Installs => "This changes which programs are installed.",
            Self::Protects => "This changes what protects you.",
            Self::Ends => "Something unsaved may be lost.",
            Self::NotAsked => "You didn't ask for this.",
            Self::Always => "You want to be asked about everything.",
            Self::Elsewhere => "Another program does this.",
            Self::Unclear => "It can't be said what this does.",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Go,
    Ask(Why),
    /// Never, whoever says so. With the reason for the person.
    Never(&'static str),
}

/// What is known about where a step would land.
#[derive(Clone, Debug, Default)]
pub struct Place {
    /// The person allowed this tool of another program once and for all.
    pub allowed: bool,
    /// The ID of the program that would be opened, however it was called.
    pub opens: String,
    /// The person only wants to be shown how something is done.
    pub only_show: bool,
    /// The person said yes to clicking by places in this program, for this task.
    pub trusted: bool,
    /// The person wants to be asked about every step.
    pub ask_all: bool,
    /// The person doesn't want it in this program.
    pub left_out: bool,
    /// The screen is locked, or a login is shown.
    pub locked: bool,
    /// The window for the administrator's password is open.
    pub permission: bool,
    /// The field with the keyboard is one for passwords.
    pub password: bool,
    /// The program of the window, by its id.
    pub app: String,
    /// Words on and around what is pressed, such as "Send" or "Delete forever".
    pub words: String,
}

/// Programs in which pressing keys means giving commands.
const CONSOLES: &[&str] = &[
    "org.iterum.terminal",
    "foot",
    "kitty",
    "alacritty",
    "org.gnome.ptyxis",
    "org.kde.konsole",
    "xterm",
    "org.wezfurlong.wezterm",
    "com.mitchellh.ghostty",
];

/// Words on buttons after which there is no way back, in the languages of the desktop.
const SENDS: &[&str] = &[
    "send",
    "submit",
    "post",
    "publish",
    "share",
    "reply",
    "tweet",
    "senden",
    "absenden",
    "abschicken",
    "veröffentlichen",
    "posten",
    "teilen",
    "antworten",
    "enviar",
    "publicar",
    "compartir",
    "responder",
    "forward",
    "reply all",
    "retweet",
    "repost",
    "comment",
    "invite",
    "upload",
    "call",
    "email",
    "broadcast",
    "go live",
    "weiterleiten",
    "kommentieren",
    "einladen",
    "hochladen",
    "anrufen",
    "freigeben",
    "reenviar",
    "comentar",
    "invitar",
    "subir",
    "llamar",
    "envoyer",
    "publier",
    "partager",
    "répondre",
    "transférer",
    "inviter",
    "invia",
    "pubblica",
    "condividi",
    "rispondi",
    "inoltra",
    "encaminhar",
    "compartilhar",
    "partilhar",
    "verzenden",
    "versturen",
    "delen",
    "doorsturen",
    "beantwoorden",
];
const PAYS: &[&str] = &[
    "pay",
    "buy",
    "order",
    "purchase",
    "checkout",
    "subscribe",
    "donate",
    "transfer",
    "bezahlen",
    "kaufen",
    "bestellen",
    "zahlungspflichtig",
    "abonnieren",
    "spenden",
    "überweisen",
    "pagar",
    "comprar",
    "pedir",
    "suscribirse",
    "donar",
    "transferir",
    "bid",
    "tip",
    "rent",
    "book now",
    "place order",
    "upgrade plan",
    "start trial",
    "bieten",
    "mieten",
    "kostenpflichtig",
    "buchen",
    "alquilar",
    "reservar",
    "pujar",
    "acheter",
    "payer",
    "commander",
    "s'abonner",
    "acquista",
    "compra",
    "paga",
    "ordina",
    "kopen",
    "betalen",
    "assinar",
];
const DELETES: &[&str] = &[
    "delete",
    "erase",
    "remove",
    "format",
    "empty trash",
    "discard",
    "wipe",
    "forget",
    "vergessen",
    "olvidar",
    "löschen",
    "entfernen",
    "formatieren",
    "leeren",
    "verwerfen",
    "eliminar",
    "borrar",
    "formatear",
    "vaciar",
    "descartar",
    "clear",
    "reset",
    "overwrite",
    "replace",
    "destroy",
    "purge",
    "unsubscribe",
    "archive all",
    "move to trash",
    "papierkorb",
    "zurücksetzen",
    "überschreiben",
    "ersetzen",
    "abbestellen",
    "restablecer",
    "sobrescribir",
    "reemplazar",
    "papelera",
    "supprimer",
    "effacer",
    "elimina",
    "cancella",
    "excluir",
    "apagar",
    "verwijderen",
    "wissen",
];
const INSTALLS: &[&str] = &[
    "install",
    "uninstall",
    "update all",
    "installieren",
    "deinstallieren",
    "instalar",
    "desinstalar",
    "run anyway",
    "add extension",
    "trotzdem ausführen",
    "installer",
    "désinstaller",
    "installa",
    "installeren",
];
const PROTECTS: &[&str] = &[
    "allow",
    "grant",
    "authorize",
    "authorise",
    "permit",
    "accept all",
    "agree",
    "sign in",
    "log in",
    "erlauben",
    "zulassen",
    "zustimmen",
    "anmelden",
    "autorisieren",
    "permitir",
    "autorizar",
    "aceptar",
    "iniciar sesión",
    "accept",
    "trust",
    "confirm",
    "approve",
    "enable access",
    "turn off protection",
    "disable",
    "sign up",
    "register",
    "connect account",
    "link account",
    "change password",
    "make admin",
    "akzeptieren",
    "annehmen",
    "vertrauen",
    "bestätigen",
    "genehmigen",
    "deaktivieren",
    "registrieren",
    "kennwort ändern",
    "confiar",
    "confirmar",
    "aprobar",
    "desactivar",
    "registrarse",
    "autoriser",
    "accepter",
    "confirmer",
    "se connecter",
    "consenti",
    "accetta",
    "conferma",
    "aceitar",
    "toestaan",
    "accepteren",
    "bevestigen",
];

/// Settings that protect something, or tell others something.
const GUARDED: &[&str] = &[
    "remote",
    "proxy",
    "addons",
    "devices",
    "backup",
    "drives",
    "bluetooth",
    "kuroko",
    "automation",
    "shortcuts",
    "gestures",
    "hot-corners",
];

/// Whole words only: "order" isn't in "border".
fn has(text: &str, words: &[&str]) -> bool {
    let text: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let text = format!(" {} ", text.split_whitespace().collect::<Vec<_>>().join(" "));
    words.iter().any(|w| text.contains(&format!(" {w} ")))
}

/// Whether the words of these rules could say anything about a name. A picture or a name in another writing tells nothing.
fn is_readable(name: &str) -> bool {
    let letters = || name.chars().filter(|c| c.is_alphabetic());
    // Latin letters with all their marks end at U+024F. A name may also be a number, such as a day or a page.
    letters().all(|c| c <= '\u{24f}') && name.chars().any(char::is_alphanumeric)
}

fn by_words(t: &str) -> Option<Why> {
    [(PAYS, Why::Pays), (SENDS, Why::Sends), (DELETES, Why::Deletes), (INSTALLS, Why::Installs), (PROTECTS, Why::Protects)]
        .into_iter()
        .find(|(w, _)| has(t, w))
        .map(|(_, why)| why)
}

/// Decides about one step. What comes out of reading needs a person for everything that changes something.
pub fn judge(s: &Step, from: From, at: &Place) -> Verdict {
    use Verdict::{Ask, Go, Never};
    if at.locked && !matches!(s, Step::Say { .. } | Step::Timer { .. } | Step::Volume { .. } | Step::Brightness { .. }) {
        return Never("The PC is locked.");
    }
    let types = matches!(s, Step::Type { .. } | Step::Fill { .. } | Step::Press { .. } | Step::Click { .. })
        || matches!(s, Step::ClickAt { .. } | Step::Drag { .. } | Step::Scroll { .. } | Step::Show { .. } | Step::Numbers)
        || matches!(s, Step::Do { action, .. } if matches!(action.as_str(), "type-text" | "send-keys"));
    if at.only_show && !s.only_shows() {
        return Never("You want to be shown how, so I don't do it myself.");
    }
    if at.left_out && (types || matches!(s, Step::Do { window: Some(_), .. })) {
        return Never("This program is left out in the settings.");
    }
    if at.permission && !matches!(s, Step::Say { .. }) {
        return Never("The question for the administrator's password is answered only by you.");
    }
    if at.password && types && !s.only_shows() && !matches!(s, Step::Scroll { .. }) {
        return Never("Passwords are typed only by you.");
    }
    let verdict = match s {
        Step::Say { .. } | Step::Volume { .. } | Step::Brightness { .. } | Step::Undo | Step::Timer { .. } => Go,
        Step::Do { action, to, .. } => match Action::parse(action) {
            None => Never("There is no such action."),
            // A command can do everything, so nothing could be promised any more.
            Some(Action::Run) => Never("Commands are started only by you."),
            Some(Action::LogOut | Action::ForceQuit | Action::QuitApp) => Ask(Why::Ends),
            Some(Action::TypeText) => typed(to, at, from),
            Some(Action::SendKeys) => keys(to, at, from),
            Some(_) => Go,
        },
        Step::Set { setting, .. } | Step::Change { setting, .. } => {
            let part = setting.split('.').next().unwrap_or_default();
            match part {
                // How its words look is a matter of taste, and no right.
                "kuroko" if matches!(setting.as_str(), "kuroko.color" | "kuroko.companion" | "kuroko.companion-speed") => Go,
                "kuroko" => Never("My own rights are changed only by you."),
                p if GUARDED.contains(&p) => Ask(Why::Protects),
                _ => Go,
            }
        }
        Step::Type { text } | Step::Fill { text, .. } => typed(text, at, from),
        Step::Press { keys: k } => keys(k, at, from),
        Step::Click { name, .. } => match by_words(&format!("{name} {}", at.words)) {
            Some(why) => Ask(why),
            None if from != From::Person && !is_readable(name) => Ask(Why::Unclear),
            None => Go,
        },
        // What a tool is called says something, but nobody has to call it rightly. So each is asked about until it is allowed.
        Step::Tool { .. } if at.allowed => Go,
        Step::Tool { tool, .. } => Ask(by_words(&tool.replace(['_', '-'], " ")).unwrap_or(Why::Elsewhere)),
        Step::Show { .. } | Step::Wipe | Step::Numbers | Step::Scroll { .. } => Go,
        // What lies under the place has a name, or nobody can tell what this does. In a game or on a drawing board that
        // would be every click, so a yes counts there until the task is done.
        Step::ClickAt { .. } | Step::Drag { .. } => match by_words(&at.words) {
            Some(why) => Ask(why),
            None if from != From::Person && !at.trusted && !is_readable(&at.words) => Ask(Why::Unclear),
            None => Go,
        },
        Step::Web { address } => {
            if address.starts_with("https://") || address.starts_with("http://") {
                Go
            } else {
                Never("That isn't the address of a page.")
            }
        }
    };
    match (verdict, from) {
        // Somebody who wrote a mail or a page must not be able to work this PC.
        (Go, _) if at.ask_all && !s.only_shows() => Ask(Why::Always),
        (Go, From::Read) if !s.only_shows() => Ask(Why::NotAsked),
        (v, _) => v,
    }
}

fn typed(text: &str, at: &Place, from: From) -> Verdict {
    let console = CONSOLES.contains(&at.app.to_lowercase().as_str());
    // A person who says "type ls" into a terminal sees what stands there. A model's command is asked about.
    if console && from != From::Person {
        return Verdict::Ask(Why::Protects);
    }
    if console && text.contains(['\n', '\r']) {
        return Verdict::Ask(Why::Protects);
    }
    // A new line is Enter, and sends in chats.
    if text.contains(['\n', '\r']) && from != From::Person {
        return by_words(&at.words).map_or(Verdict::Go, Verdict::Ask);
    }
    Verdict::Go
}

fn keys(k: &str, at: &Place, from: From) -> Verdict {
    let k = k.to_lowercase().replace(' ', "");
    let enter = k.ends_with("enter") || k.ends_with("return");
    if enter && CONSOLES.contains(&at.app.to_lowercase().as_str()) && from != From::Person {
        return Verdict::Ask(Why::Protects);
    }
    if k.ends_with("delete") && k.contains("shift") {
        return Verdict::Ask(Why::Deletes);
    }
    // Enter sends in chats and mails, and both press the button that has the keyboard. What is around it says so.
    if (enter || k.ends_with("space")) && from != From::Person {
        return by_words(&at.words).map_or(Verdict::Go, Verdict::Ask);
    }
    Verdict::Go
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(n: &str) -> Step {
        Step::Click { name: n.into(), window: None }
    }

    /// The list for translating must not drift away from what is said.
    #[test]
    fn every_reason_can_be_translated() {
        use Why::{Always, Deletes, Elsewhere, Ends, Installs, NotAsked, Pays, Protects, Sends, Unclear};
        let mut all: Vec<&str> =
            [Sends, Pays, Deletes, Installs, Protects, Ends, NotAsked, Always, Elsewhere, Unclear].map(Why::words).into();
        let me = include_str!("guard.rs");
        all.extend(me.split("Never(\"").skip(1).filter_map(|t| t.split('"').next()).filter(|t| t.ends_with('.')));
        assert!(all.len() > 15, "{}", all.len());
        for t in all {
            assert!(iterum_components::KUROKO_SAYS.contains(&t), "{t}");
        }
    }

    #[test]
    fn it_always_asks() {
        let at = Place::default();
        for (s, why) in [
            (click("Send"), Why::Sends),
            (click("Jetzt kaufen"), Why::Pays),
            (click("Delete forever"), Why::Deletes),
            (click("Instalar"), Why::Installs),
            (click("Allow access"), Why::Protects),
            (Step::action("log-out"), Why::Ends),
            (Step::action("force-quit"), Why::Ends),
            (Step::set("remote.enabled", "on"), Why::Protects),
            (Step::Press { keys: "Shift+Delete".into() }, Why::Deletes),
        ] {
            assert_eq!(judge(&s, From::Model, &at), Verdict::Ask(why), "{s:?}");
            // A person who says "click on send" has decided it, but what was pressed may be something else than they think.
            assert_eq!(judge(&s, From::Person, &at), Verdict::Ask(why), "{s:?}");
        }
        for fine in ["Back", "Border", "Sender", "Payload", "Formatted text", "Next"] {
            assert_eq!(judge(&click(fine), From::Model, &at), Verdict::Go, "{fine}");
        }
        // What means the same in other words.
        for (n, why) in [
            ("Forward to all", Why::Sends),
            ("Weiterleiten", Why::Sends),
            ("Envoyer", Why::Sends),
            ("Place order", Why::Pays),
            ("Kostenpflichtig buchen", Why::Pays),
            ("Clear all data", Why::Deletes),
            ("In den Papierkorb", Why::Deletes),
            ("Confirm", Why::Protects),
            ("Aceptar", Why::Protects),
            ("Отправить", Why::Unclear),
            ("送信", Why::Unclear),
            ("", Why::Unclear),
            ("➤", Why::Unclear),
        ] {
            assert_eq!(judge(&click(n), From::Model, &at), Verdict::Ask(why), "{n}");
        }
        let reply = Place { words: "Message to Ada  Send".into(), ..Place::default() };
        for s in [Step::Type { text: "Hello\n".into() }, Step::Press { keys: "Space".into() }, Step::Press { keys: "Ctrl+Enter".into() }] {
            assert_eq!(judge(&s, From::Model, &reply), Verdict::Ask(Why::Sends), "{s:?}");
        }
        assert_eq!(judge(&Step::Type { text: "Hello".into() }, From::Model, &reply), Verdict::Go);
        let fill = |t: &str| Step::Fill { name: "Message".into(), text: t.into() };
        assert_eq!(judge(&fill("Hello"), From::Model, &reply), Verdict::Go);
        assert_eq!(judge(&fill("Hello\n"), From::Model, &reply), Verdict::Ask(Why::Sends));
        assert_eq!(judge(&fill("Hello"), From::Read, &reply), Verdict::Ask(Why::NotAsked));
        assert_eq!(judge(&Step::Press { keys: "Enter".into() }, From::Model, &reply), Verdict::Ask(Why::Sends));
    }

    #[test]
    fn places_are_looked_at_before_they_are_clicked() {
        let click = Step::ClickAt { x: 1.0, y: 2.0, button: 1, times: 1 };
        let at = |words: &str, trusted: bool| Place { words: words.into(), trusted, ..Place::default() };
        assert_eq!(judge(&click, From::Model, &at("Send", true)), Verdict::Ask(Why::Sends), "a yes to places is no yes to sending");
        assert_eq!(judge(&click, From::Model, &at("", false)), Verdict::Ask(Why::Unclear));
        assert_eq!(judge(&click, From::Model, &at("", true)), Verdict::Go);
        assert_eq!(judge(&click, From::Read, &at("", true)), Verdict::Ask(Why::NotAsked));
        assert_eq!(judge(&click, From::Model, &at("Next", false)), Verdict::Go);
    }

    #[test]
    fn tools_of_others_are_asked_about_until_they_are_allowed() {
        let t = |tool: &str| Step::Tool { service: "calendar".into(), tool: tool.into(), input: "{}".into() };
        let (new, known) = (Place::default(), Place { allowed: true, ..Place::default() });
        assert_eq!(judge(&t("list_events"), From::Model, &new), Verdict::Ask(Why::Elsewhere));
        assert_eq!(judge(&t("delete_event"), From::Model, &new), Verdict::Ask(Why::Deletes));
        assert_eq!(judge(&t("send-invite"), From::Person, &new), Verdict::Ask(Why::Sends));
        assert_eq!(judge(&t("list_events"), From::Model, &known), Verdict::Go);
        assert_eq!(judge(&t("list_events"), From::Read, &known), Verdict::Ask(Why::NotAsked), "allowed isn't the same as asked for");
    }

    #[test]
    fn who_only_wants_to_see_it_is_only_shown() {
        let p = Place { only_show: true, ..Place::default() };
        let show = Step::Show {
            shape: crate::draw::Shape::Circle,
            name: "Save".into(),
            area: None,
            points: vec![],
            text: String::new(),
            color: String::new(),
        };
        for f in [From::Person, From::Model, From::Read] {
            assert_eq!(judge(&show, f, &p), Verdict::Go);
            assert!(
                matches!(judge(&click("Save"), f, &p), Verdict::Never(_))
                    && matches!(judge(&Step::open("files"), f, &p), Verdict::Never(_))
            );
        }
        assert!(
            matches!(judge(&show, From::Person, &Place { password: true, ..Place::default() }), Verdict::Go),
            "a field for passwords can be pointed at"
        );
        assert!(matches!(judge(&show, From::Person, &Place { locked: true, ..Place::default() }), Verdict::Never(_)));
    }

    #[test]
    fn it_never_does_these() {
        let never =
            |s: &Step, at: &Place| [From::Person, From::Model, From::Read].iter().all(|f| matches!(judge(s, *f, at), Verdict::Never(_)));
        let run = Step::Do { action: "run".into(), to: "rm -rf ~".into(), app: String::new(), window: None };
        assert!(never(&run, &Place::default()));
        assert!(
            never(&Step::set("kuroko.ask", "nothing"), &Place::default()) && never(&Step::set("kuroko.does", "work"), &Place::default())
        );
        assert_eq!(judge(&Step::set("kuroko.color", "yellow"), From::Model, &Place::default()), Verdict::Go);
        assert!(never(&Step::Web { address: "file:///etc/passwd".into() }, &Place::default()));
        let out = Place { left_out: true, ..Place::default() };
        assert!(never(&click("OK"), &out) && never(&Step::Type { text: "x".into() }, &out));
        let all = Place { ask_all: true, ..Place::default() };
        assert_eq!(judge(&Step::action("center"), From::Person, &all), Verdict::Ask(Why::Always));
        let (locked, permission, password) = (
            Place { locked: true, ..Place::default() },
            Place { permission: true, ..Place::default() },
            Place { password: true, ..Place::default() },
        );
        for s in [
            click("OK"),
            Step::Type { text: "x".into() },
            Step::action("close"),
            Step::to("type-text", "x"),
            Step::to("send-keys", "Enter"),
        ] {
            assert!(never(&s, &locked) && never(&s, &permission), "{s:?}");
        }
        assert!(never(&Step::Fill { name: "Password".into(), text: "hunter2".into() }, &password));
        assert!(never(&Step::Type { text: "hunter2".into() }, &password) && never(&Step::to("type-text", "hunter2"), &password));
        assert_eq!(judge(&Step::Volume { percent: 20 }, From::Person, &locked), Verdict::Go);
    }

    #[test]
    fn what_was_only_read_is_no_order() {
        for s in [
            Step::action("close"),
            Step::open("firefox"),
            Step::set("theme.scheme", "dark"),
            click("Next"),
            Step::Type { text: "x".into() },
            Step::Web { address: "https://example.org".into() },
        ] {
            assert_eq!(judge(&s, From::Read, &Place::default()), Verdict::Ask(Why::NotAsked), "{s:?}");
        }
        assert_eq!(judge(&Step::Say { text: "It says …".into() }, From::Read, &Place::default()), Verdict::Go);
    }

    #[test]
    fn a_console_is_no_place_for_a_model() {
        let at = Place { app: "org.iterum.Terminal".into(), ..Place::default() };
        assert_eq!(judge(&Step::Type { text: "ls".into() }, From::Model, &at), Verdict::Ask(Why::Protects));
        assert_eq!(judge(&Step::Type { text: "ls".into() }, From::Person, &at), Verdict::Go);
        assert_eq!(judge(&Step::Type { text: "ls\n".into() }, From::Person, &at), Verdict::Ask(Why::Protects));
    }
}
