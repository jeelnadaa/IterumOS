// SPDX-License-Identifier: GPL-3.0-or-later
//! `iterumctl`: everything the desktop can do, as a command.

use std::process::ExitCode;

mod about;
mod bluetooth;
mod css;
mod desktop;
mod hyprland;
#[cfg(unix)]
mod kuroko;
#[cfg(not(unix))]
mod kuroko {
    pub fn run(_: &[&str], _: bool) -> Option<Result<(), String>> {
        None
    }
}
mod pads;
mod settings;
mod sound;
mod system;

const HELP: &str = "\
iterumctl: control IterumOS from a terminal or a script

Settings
  list [PART]                 every part, or every setting of one part
  get PART[.SETTING]          show a value and where it comes from
  set PART.SETTING VALUE...   change a value (several values for a list)
  add PART.SETTING VALUE      add to a list, such as a shortcut
  remove PART.SETTING VALUE   take out of a list
  reset PART[.SETTING]        go back to the theme's value
  theme [NAME]                show or change the desktop style
  undo, redo                  take back or repeat the last change
  history                     every change, newest first
  apps                        programs with settings of their own
  Settings of one program or one design: add --app NAME or --design NAME to
  list, get, set, add, remove and reset. The narrowest one wins.
  check                       find mistakes in your config files
  help PART[.SETTING]         explain a part or setting
  looks                       the looks you kept
  looks keep NAME             keeps how everything looks now; also: use NAME, next, forget NAME
  css                         your own CSS in ~/.config/iterum/style.css: which files are in use
  css check [FILE]            finds mistakes in it
  css names [PART]            everything that can be named, and the settings of a part
  css of PART                 how a part is now, as CSS to copy
  css on|off                  uses it or not; Super+Ctrl+Shift+Esc turns it off at once
  kuroko do WORDS             what the assistant shall do; understand WORDS only tells what it means
  kuroko behind WORDS         the same in the background, on a hidden desktop
  kuroko stop, log            stops it; what it did; also: log forget
  kuroko connect SERVICE      takes the key of a service; also: sign-in SERVICE [code], disconnect, models
  kuroko steps FILE           does recorded steps, one in each line as JSON
  import-hyprland [FILE]      bring over a Hyprland config; with --try it only shows the result

Windows and desktops
  windows, desktops, screens  what is open and where
  do ACTION [TO] [NAME=VALUE] do anything a shortcut can do
  actions                     every action, with an explanation
  devices, panels             names to use in your config files
  devices test                what is pressed on controllers for games
  speed [measure]             how fast the desktop draws and opens menus; what one picture costs now
  events                      print everything that happens, for scripts
  screens on|off|main NAME    uses a screen or not, or makes it the main one
  screens place NAME right-of NAME
                              also: left-of, above, below, or a place such as 1920,0
  screens mode NAME 1920x1080@60
                              also: scale NAME 1.25, turn NAME left|right|half|normal, mirror NAME NAME|off
  record [FILE] [screen=NAME | window=NUMBER | area=X,Y,W,H] [--sound] [--microphone]
                              a video, until: record stop
  screenshot FILE [screen=NAME | window=NUMBER | area=X,Y,W,H]

System
  about                       what this PC is and runs, with the logo
  weather [PLACE]             the weather there, or at the place in the settings
  standard [KIND [PROGRAM]]   which program opens the web, mail, music, video, pictures and so on
  load                        how busy the PC is
  privacy [forget]            which program used the camera, the microphone or the screen, and when
  processes                   what runs, busiest first
  end NUMBER [--force]        end a program
  startup [NAME on|off]       what starts by itself at login

Sound. NAME is a number from the list or a part of the name.
  sound                       speakers, microphones, and which program uses which
  sound output|input NAME     choose the standard one; what plays moves along
  sound volume NAME PERCENT   also: mute NAME on|off|toggle, balance NAME -100…100, port NAME PORT
  sound program ID device NAME|standard
                              one program on its own device; also: volume PERCENT, mute on|off
  sound together NAME NAME…   the same sound on several; ends with: together off
  sound noise on [NAME]|off   takes steady noise out of a microphone
  sound hide|show NAME        leaves a device out of the lists on screen
  sound test NAME             a short tone, left and right

Bluetooth. NAME is a part of the name, or the address.
  bluetooth                   whether it is on, and your devices
  bluetooth on|off
  bluetooth find [SECONDS]    new devices near you
  bluetooth connect NAME      pairs it first, if it is new; also: disconnect NAME, forget NAME
  bluetooth rename NAME NEW   how it is called here
  bluetooth send NAME FILE…   to a phone or another PC

Printers. NAME is a part of the name.
  addons                      small extras for the bar, and what each may do
  addons on NAME [--yes]      asks before it gives any rights; also: off NAME
  addons allow|deny NAME KIND [WHAT]
  addons place NAME bar       or: desktop [X Y], from 0 to 100 across and down
  addons add FOLDER           also: remove NAME
  camera [see N | N DIAL VALUE]   the cameras and what can be set
  shortcuts                   every shortcut and what it does; * is yours
  shortcuts set NAME KEYS     gives something other keys; also: reset [NAME]
  shortcuts preset NAME       another set; --unchanged keeps yours, --all replaces them
  gallery [find WORDS]        looks and add-ons of others
  gallery get|remove NAME     a look is used with: set theme.look NAME
  turn off|restart|sleep      waits for nobody, but says no during an update;
                              also: --when-done, --anyway; busy tells what is going on
  power [saver|balanced|fast] speed or a longer battery; also: limit on|off, stops charging at 80 %
  network                     the network, VPNs and the hotspot
  network wifi [on|off]       the Wi-Fi networks around
  network join NAME [--hidden]   asks for the password; network leave|forget NAME
  network share [NAME]        a code with the password, for a guest's phone
  network hotspot on|off      gives the network of this PC to others over Wi-Fi
  network dns auto|quad9|cloudflare|google|ADDRESS...
  network metered|hide on|off
  network vpn NAME on|off     network vpn add FILE
  backup [now | list]         copies of your files on another drive
  backup to FOLDER            begins one; asks for a password
  backup restore ID|latest FOLDER [FILE]
                              gets files back, into a new folder
  remote [password]           seeing and using this PC from another one
  drives                      drives and sticks, and how full they are
  drives connect|remove NAME  opens one, or lets go of it so that it can be pulled out
  drives space                what takes space; also: clean previews
  drives health               how the disks are doing
  drives format NAME exfat|ext4|ntfs [NEW NAME] [--encrypted]
                              makes one empty; asks first
  move-in                     who used Windows, a Mac or Linux on a connected drive
  move-in files|bookmarks|wallpaper NAME [FOLDER]
                              brings them over; nothing here is ever replaced
  printers                    printers near you, and what waits for them
  printers print NAME FILE    also: test NAME, standard NAME, resume NAME, cancel JOB
  printers add NAME ADDRESS   for one that isn't found by itself; also: remove NAME

Add --json for output that programs can read.

Examples
  iterumctl set taskbar.position top
  iterumctl set windows.border-active '#F2B01E' '#C27A00' angle=45
  iterumctl add shortcuts.bind '\"Super+T\" action=\"open\" app=\"foot\"'
  iterumctl remove shortcuts.bind Super+T
  iterumctl do snap left
  iterumctl do move-to-desktop 2 window=5
";

fn main() -> ExitCode {
    // `iterumctl windows | head -1` closes our output early. That is not an error.
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info.to_string().contains("failed printing to stdout") {
            std::process::exit(0);
        }
        usual(info);
    }));
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json = args.iter().position(|a| a == "--json").map(|i| args.remove(i)).is_some();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [] | ["--help" | "-h" | "help"] => {
            print!("{HELP}");
            Ok(())
        }
        ["--version" | "-V"] => {
            println!("iterumctl {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [command, rest @ ..] => settings::run(command, rest, json)
            .or_else(|| desktop::run(command, rest, json))
            .or_else(|| system::run(command, rest, json))
            .or_else(|| (*command == "kuroko").then(|| kuroko::run(rest, json))?)
            .or_else(|| (*command == "css").then(|| css::run(rest, json))?)
            .or_else(|| (*command == "about").then(|| about::run(json)))
            .or_else(|| (*command == "import-hyprland").then(|| hyprland::run(rest))?)
            .or_else(|| (*command == "bluetooth").then(|| bluetooth::run(rest, json))?)
            .or_else(|| (*command == "sound").then(|| sound::run(rest, json))?)
            .unwrap_or_else(|| Err(format!("There is no command \"{command}\". See: iterumctl help"))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // Whoever gives no reason has said it already.
            if !e.is_empty() {
                eprintln!("{e}");
            }
            ExitCode::FAILURE
        }
    }
}
