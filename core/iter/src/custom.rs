// SPDX-License-Identifier: GPL-3.0-or-later
//! Your own version of a package.
//!
//! The recipe is a git repository with the original on one side and your changes
//! as commits on top. An update gets the new original and puts your changes on
//! top again. If they don't fit any more, your working version stays installed.
//!
//! Building runs in a sandbox: it sees the system read-only, none of your files,
//! and no network once the sources are there.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::system::{Done, Root, as_root, is_root, run};

const SOURCES: &str = "https://gitlab.archlinux.org/archlinux/packaging/packages";
/// Where finished packages go, so `pacman` treats them like any other.
const REPOSITORY: &str = "/var/lib/iterum/packages";
/// Names of packages with changes, for tools that run as root.
const LIST: &str = "/var/lib/iterum/own.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Own {
    pub name: String,
    /// Whose recipe it is, to build as that user.
    pub user: String,
    pub folder: PathBuf,
    /// The official version it was made from.
    pub base: String,
    /// The changes don't fit the newest version.
    pub conflict: bool,
}

fn home() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    data.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("iterum/packages")
}

fn check(name: &str) -> Done {
    if name.is_empty() || name.starts_with(['-', '.']) || !name.chars().all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c)) {
        return Err(format!("\"{name}\" can't be the name of a package."));
    }
    Ok(())
}

pub fn all(root: &Root) -> Vec<Own> {
    root.read(LIST).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn names() -> Vec<String> {
    all(&Root::default()).into_iter().map(|o| o.name).collect()
}

fn git(folder: &Path, args: &[&str]) -> Done<String> {
    let f = folder.to_string_lossy();
    // Its own identity, so it works before the user ever set one up for git.
    let mut all = vec![
        "-C",
        &*f,
        "-c",
        "user.name=iter",
        "-c",
        "user.email=iter@localhost",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "core.hooksPath=/dev/null",
    ];
    all.extend(args);
    run("git", &all)
}

/// The name of the package a part belongs to: `gtk4-demos` is made by `gtk4`.
fn base_of(name: &str) -> String {
    let info = run("pacman", &["--sync", "--info", name]).unwrap_or_default();
    let field = |k: &str| info.lines().find_map(|l| Some(l.strip_prefix(k)?.split_once(':')?.1.trim().to_string()));
    // expac isn't always there, but the list of files names the recipe.
    field("Base").filter(|b| !b.is_empty() && b != "None").unwrap_or_else(|| name.into())
}

/// GitLab doesn't allow every letter that a package name may have.
fn project(name: &str) -> String {
    let n = name.replace("+-", "-").replace('+', "plus");
    if name == "tree" { "unix-tree".into() } else { n }
}

fn tag(version: &str) -> String {
    version.replacen(':', "-", 1)
}

fn official(name: &str) -> Done<String> {
    let t = run("pacman", &["--sync", "--print", "--print-format", "%v", "--nodeps", "--nodeps", name])
        .map_err(|_| format!("There is no package {name}."))?;
    t.lines().next().map(|l| l.trim().to_string()).filter(|v| !v.is_empty()).ok_or_else(|| format!("There is no package {name}."))
}

/// Gets the recipe and makes it ready for changes. Returns the folder.
pub fn edit(name: &str) -> Done<PathBuf> {
    check(name)?;
    if is_root() {
        return Err("Do this as yourself, not as root. The recipe belongs to you.".into());
    }
    let base = base_of(name);
    let folder = home().join(&base);
    if folder.join("PKGBUILD").exists() {
        return Ok(folder);
    }
    let version = official(name)?;
    std::fs::create_dir_all(home()).map_err(|e| e.to_string())?;
    let f = folder.to_string_lossy();
    run("git", &["clone", "--quiet", &format!("{SOURCES}/{}.git", project(&base)), &f])
        .map_err(|e| format!("The recipe of {base} can't be downloaded. {e}"))?;
    // The newest recipe can be ahead of what is tested here.
    git(&folder, &["checkout", "--quiet", "-B", "mine", &format!("refs/tags/{}", tag(&version))])
        .or_else(|_| git(&folder, &["checkout", "--quiet", "-B", "mine"]))?;
    git(&folder, &["tag", "--force", "iter-original"])?;
    Ok(folder)
}

fn mine(name: &str) -> Done<PathBuf> {
    check(name)?;
    let f = home().join(base_of(name));
    if f.join("PKGBUILD").exists() { Ok(f) } else { Err(format!("You have no changes to {name}. Start with: iter edit {name}")) }
}

/// Every change to the original, as text.
pub fn diff(name: &str) -> Done<String> {
    let f = mine(name)?;
    git(&f, &["add", "--intent-to-add", "."])?;
    git(&f, &["diff", "iter-original", "--", "."])
}

fn set_number(recipe: &str, number: u32) -> String {
    // 1 becomes 1.1: newer than the original of this version, older than its next one.
    recipe
        .lines()
        .map(|l| match l.strip_prefix("pkgrel=") {
            Some(n) => format!("pkgrel={}.{number}", n.trim().trim_matches(['"', '\'']).split('.').next().unwrap_or("1")),
            None => l.into(),
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// The command that builds inside the sandbox. `online` only while sources are fetched.
fn sandbox(folder: &Path, out: &Path, keys: Option<&Path>, online: bool, args: &[&str]) -> Command {
    let mut c = Command::new("bwrap");
    c.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--tmpfs", "/run"]);
    // An empty folder over each that has something of people. One that isn't there can't be covered.
    for f in ["/home", "/root", "/mnt", "/media", "/srv"].iter().filter(|f| Path::new(f).is_dir()) {
        c.args(["--tmpfs", f]);
    }
    c.args(["--unshare-all", "--die-with-parent", "--new-session", "--clearenv"]);
    if is_root() {
        // `makepkg` builds for nobody who may do everything. Inside it is a user without any rights.
        c.args(["--unshare-user", "--uid", "1000", "--gid", "1000"]);
    }
    if online {
        c.args(["--share-net", "--ro-bind-try", "/run/systemd/resolve", "/run/systemd/resolve"]);
        // Where the name servers stand can be a link into a folder that is hidden here.
        if let Ok(real) = std::fs::canonicalize("/etc/resolv.conf") {
            c.arg("--ro-bind-try").arg(&real).arg(&real);
        }
    }
    c.arg("--bind").arg(folder).arg("/tmp/build").arg("--bind").arg(out).arg("/tmp/out");
    if let Some(k) = keys {
        c.arg("--bind").arg(k).arg("/tmp/keys").args(["--setenv", "GNUPGHOME", "/tmp/keys"]);
    }
    for (k, v) in [
        ("HOME", "/tmp"),
        ("PATH", "/usr/bin:/usr/bin/core_perl"),
        ("LANG", "C.UTF-8"),
        ("PKGDEST", "/tmp/out"),
        ("SRCDEST", "/tmp/build"),
        ("PACKAGER", "iter on this PC <iter@localhost>"),
        ("PKGEXT", ".pkg.tar.zst"),
    ] {
        c.args(["--setenv", k, v]);
    }
    c.args(["--chdir", "/tmp/build", "makepkg"]).args(args);
    c
}

/// Builds the changed package and installs it.
pub fn build(name: &str, ask: bool) -> Done {
    let folder = mine(name)?;
    let base = folder.file_name().and_then(|n| n.to_str()).unwrap_or(name).to_string();
    keep_changes(&folder)?;
    let files = make(&folder)?;
    let user = std::env::var("USER").unwrap_or_default();
    let version = git(&folder, &["describe", "--tags", "--exact-match", "--exclude", "iter-original", "iter-original"])
        .map_or_else(|_| official(name).unwrap_or_default(), |t| t.trim().to_string());
    let own = Own { name: base, user, folder, base: version, conflict: false };
    let own = serde_json::to_string(&own).map_err(|e| e.to_string())?;
    let mut args = vec!["add-own", own.as_str()];
    if !ask {
        args.push("--yes");
    }
    let paths: Vec<String> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
    args.extend(paths.iter().map(String::as_str));
    as_root("iter", &args)
}

fn keep_changes(folder: &Path) -> Done {
    git(folder, &["add", "--all", "."])?;
    // Nothing new to keep is fine.
    let _ = git(folder, &["commit", "--quiet", "--message", "My changes"]);
    Ok(())
}

/// Builds a recipe from elsewhere exactly as it was at one point. Its name is made from all that is in it, so nobody can
/// change it afterwards, and the recipe has a checksum for everything it downloads.
pub fn build_fixed(url: &str, commit: &str) -> Done<Vec<PathBuf>> {
    let folder = std::env::temp_dir().join(format!("iter-recipe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let f = folder.to_string_lossy().into_owned();
    run("git", &["clone", "--quiet", "--no-checkout", url, &f]).map_err(|e| format!("The recipe can't be downloaded. {e}"))?;
    git(&folder, &["checkout", "--quiet", "--detach", commit])?;
    if git(&folder, &["rev-parse", "HEAD"])?.trim() != commit {
        return Err("The recipe isn't the one that was tested.".into());
    }
    let made = make_as(&folder, None);
    let _ = std::fs::remove_dir_all(&folder);
    made
}

/// Builds in the sandbox and returns the packages.
fn make(folder: &Path) -> Done<Vec<PathBuf>> {
    let changes = git(folder, &["rev-list", "--count", "iter-original..HEAD"]).ok().and_then(|n| n.trim().parse().ok()).unwrap_or(1);
    make_as(folder, Some(changes))
}

fn make_as(folder: &Path, number: Option<u32>) -> Done<Vec<PathBuf>> {
    for (tool, package) in [("bwrap", "bubblewrap"), ("makepkg", "pacman"), ("gcc", "base-devel"), ("git", "git")] {
        if !Path::new("/usr/bin").join(tool).exists() {
            return Err(format!("Building needs {package}. Add it with: iter install {package}"));
        }
    }
    let work = std::env::temp_dir().join(format!("iter-build-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let (build, out) = (work.join("build"), work.join("out"));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    // A copy, so a build never leaves anything in the recipe.
    run("cp", &["-a", &folder.to_string_lossy(), &build.to_string_lossy()])?;
    if let Some(n) = number {
        let recipe = std::fs::read_to_string(build.join("PKGBUILD")).map_err(|e| e.to_string())?;
        std::fs::write(build.join("PKGBUILD"), set_number(&recipe, n)).map_err(|e| e.to_string())?;
    }
    let clean = || {
        let _ = std::fs::remove_dir_all(&work);
    };
    let go = |online: bool, args: &[&str]| -> Done {
        let s = sandbox(&build, &out, None, online, args).status().map_err(|e| format!("The sandbox didn't start: {e}"))?;
        if s.success() {
            Ok(())
        } else {
            clean();
            Err("The build failed. What it said is above. Your installed version is untouched.".into())
        }
    };
    // For packages that are only made here, and not built against, what they need later doesn't count.
    let needs = missing(&build, number.is_none())?;
    if !needs.is_empty() {
        println!("Needed for building: {}", needs.join(" "));
        crate::system::package_lists()?;
        let mut args = vec!["--sync", "--needed", "--asdeps"];
        if number.is_none() {
            args.push("--noconfirm");
        }
        args.extend(needs.iter().map(String::as_str));
        as_root("pacman", &args)?;
    }
    // The checksums in the recipe are checked. Signatures would need the key of each author.
    go(true, &["--nodeps", "--skippgpcheck", "--nobuild", "--noprepare"])?;
    go(false, &["--nodeps", "--skippgpcheck", "--noconfirm", "--holdver"])?;
    let made: Vec<PathBuf> = std::fs::read_dir(&out)
        .map_err(|e| e.to_string())?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.to_string_lossy().contains(".pkg.tar.") && !p.to_string_lossy().contains("-debug-"))
        .collect();
    if made.is_empty() { Err("The build gave no package.".into()) } else { Ok(made) }
}

/// What the recipe needs and isn't installed.
fn missing(build: &Path, only_to_build: bool) -> Done<Vec<String>> {
    let text = sandbox(build, build, None, false, &["--printsrcinfo"]).output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    let needs = needs(&text, only_to_build);
    if needs.is_empty() {
        return Ok(vec![]);
    }
    let mut args = vec!["--deptest"];
    args.extend(needs.iter().map(String::as_str));
    let out = Command::new("pacman").args(&args).output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

fn needs(srcinfo: &str, only_to_build: bool) -> Vec<String> {
    // A recipe can make several packages that need each other. Those don't exist yet.
    let own: Vec<&str> = srcinfo.lines().filter_map(|l| l.trim().strip_prefix("pkgname = ")).collect();
    let mut all: Vec<String> = srcinfo
        .lines()
        .filter_map(|l| l.trim().split_once(" = "))
        .filter(|(k, _)| {
            matches!(*k, "makedepends" | "checkdepends" | "makedepends_x86_64")
                || (!only_to_build && matches!(*k, "depends" | "depends_x86_64"))
        })
        .filter(|(_, v)| !own.contains(&v.split(['=', '<', '>']).next().unwrap_or_default()))
        .map(|(_, v)| v.to_string())
        .collect();
    all.sort();
    all.dedup();
    all
}

/// The part that needs root: puts packages into the local repository and installs them.
pub fn add(root: &Root, own: &str, files: &[&str], ask: bool) -> Done {
    let own: Own = serde_json::from_str(own).map_err(|e| e.to_string())?;
    check(&own.name)?;
    let to = root.at(REPOSITORY);
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    let mut kept = Vec::new();
    for f in files {
        let name = Path::new(f).file_name().ok_or("That isn't a file.")?;
        let new = to.join(name);
        std::fs::copy(f, &new).map_err(|e| format!("{f}: {e}"))?;
        kept.push(new.to_string_lossy().into_owned());
    }
    let db = to.join("iterum-own.db.tar.gz").to_string_lossy().into_owned();
    let mut args = vec!["--quiet", "--remove", &db];
    args.extend(kept.iter().map(String::as_str));
    run("repo-add", &args)?;
    // Only those that are installed, or the one that was asked for. A recipe often makes several.
    let have = run("pacman", &["--query", "--quiet"]).unwrap_or_default();
    let mut install = Vec::new();
    for k in &kept {
        let n = run("pacman", &["--query", "--file", "--quiet", k])?.trim().to_string();
        if have.lines().any(|h| h == n) || n == own.name {
            install.push(k.as_str());
        }
    }
    let mut args = vec!["--upgrade"];
    if !ask {
        args.push("--noconfirm");
    }
    args.extend(install);
    crate::system::show("pacman", &args)?;
    let mut list = all(root);
    list.retain(|o| o.name != own.name);
    list.push(own);
    save(root, &list)
}

fn save(root: &Root, list: &[Own]) -> Done {
    root.write(LIST, &(serde_json::to_string_pretty(list).map_err(|e| e.to_string())? + "\n"))
}

/// Back to the original.
pub fn reset(name: &str, ask: bool) -> Done {
    let folder = mine(name)?;
    let base = folder.file_name().and_then(|n| n.to_str()).unwrap_or(name).to_string();
    let mut args = vec!["drop-own", &base];
    if !ask {
        args.push("--yes");
    }
    as_root("iter", &args)?;
    // The changes stay in reach, in case this was a mistake.
    let aside = folder.with_file_name(format!("{base}.old"));
    let _ = std::fs::remove_dir_all(&aside);
    std::fs::rename(&folder, &aside).map_err(|e| e.to_string())?;
    println!("Your changes are still in {}", aside.display());
    Ok(())
}

/// The part of `reset` that needs root.
pub fn drop_own(root: &Root, name: &str, ask: bool) -> Done {
    check(name)?;
    let mut list = all(root);
    list.retain(|o| o.name != name);
    save(root, &list)?;
    let files: Vec<PathBuf> = std::fs::read_dir(root.at(REPOSITORY)).into_iter().flatten().filter_map(|e| Some(e.ok()?.path())).collect();
    let mut names = Vec::new();
    for f in files.iter().filter(|f| f.to_string_lossy().contains(".pkg.tar.")) {
        let path = f.to_string_lossy().into_owned();
        let info = run("pacman", &["--query", "--file", "--info", &path]).unwrap_or_default();
        let n = info.lines().find_map(|l| Some(l.strip_prefix("Name")?.split_once(':')?.1.trim().to_string())).unwrap_or_default();
        if n == name || base_of(&n) == name {
            names.push(n);
            let _ = std::fs::remove_file(f);
        }
    }
    if names.is_empty() {
        names.push(name.into());
    }
    let have = run("pacman", &["--query", "--quiet"]).unwrap_or_default();
    names.retain(|n| have.lines().any(|h| h == n));
    crate::system::package_lists()?;
    let mut args = vec!["--sync"];
    if !ask {
        args.push("--noconfirm");
    }
    args.extend(names.iter().map(String::as_str));
    crate::system::show("pacman", &args)
}

/// Puts the changes on top of a new original. `Ok(false)` when they don't fit.
fn carry_over(folder: &Path, version: &str) -> Done<bool> {
    keep_changes(folder)?;
    git(folder, &["fetch", "--quiet", "--tags", "origin"])?;
    let new = format!("refs/tags/{}", tag(version));
    if git(folder, &["rev-parse", "--verify", "--quiet", &new]).is_err() {
        return Err(format!("The recipe for version {version} isn't there yet."));
    }
    if git(folder, &["rebase", "--quiet", "--onto", &new, "iter-original", "mine"]).is_err() {
        // As it was before, so the working recipe is never half changed.
        git(folder, &["rebase", "--abort"])?;
        return Ok(false);
    }
    git(folder, &["tag", "--force", "iter-original", &new])?;
    Ok(true)
}

/// Marks a finished package between everything else a build prints.
const MARK: &str = "ITER-PACKAGE ";

/// After the rest was updated: brings changed packages to the new version too. Runs as root.
pub fn after_update(root: &Root) -> Done {
    for own in all(root) {
        let Ok(version) = official(&own.name) else { continue };
        if tag(&version) == tag(&own.base) {
            continue;
        }
        println!("Your changes to {}: from {} to {version}", own.name, own.base);
        // As the user: a recipe is a program, and it must not run as root.
        let made = run("runuser", &["--user", &own.user, "--", "iter", "carry-over", &own.name, &version]);
        let added = made.and_then(|text| {
            let files: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix(MARK)).collect();
            let new = Own { base: version.clone(), conflict: false, ..own.clone() };
            add(root, &serde_json::to_string(&new).map_err(|e| e.to_string())?, &files, false)
        });
        if let Err(e) = added {
            println!("  They don't fit the new version, so your working one stays. {e}");
            println!("  Look at it with: iter diff {0}   Give up your changes with: iter reset {0}", own.name);
            let mut list = all(root);
            list.iter_mut().filter(|o| o.name == own.name).for_each(|o| o.conflict = true);
            save(root, &list)?;
        }
    }
    Ok(())
}

/// One step of an update, as the user: change the recipe, build, and hand the result over.
pub fn carry_and_build(name: &str, version: &str) -> Done {
    let folder = mine(name)?;
    if !carry_over(&folder, version)? {
        return Err("There is a conflict.".into());
    }
    let files = make(&folder)?;
    for f in files {
        println!("{MARK}{}", f.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_names() {
        assert_eq!(set_number("pkgver=1\npkgrel=3\narch=(any)\n", 2), "pkgver=1\npkgrel=3.2\narch=(any)\n");
        assert_eq!(set_number("pkgrel='1.4'\n", 5), "pkgrel=1.5\n");
        assert_eq!(
            (project("gtk4"), project("libsigc++"), project("tree"), tag("1:2.3-1")),
            ("gtk4".into(), "libsigcplusplus".into(), "unix-tree".into(), "1-2.3-1".into())
        );
        for bad in ["../x", "-S", "", "a b", "a/b"] {
            assert!(check(bad).is_err(), "{bad}");
        }
        assert_eq!(
            needs("pkgbase = x\n\tmakedepends = meson\n\tdepends = glibc\n\tdepends = glibc\n\tsource = y\n", false),
            ["glibc", "meson"]
        );
        let two = "pkgbase = x\n\tmakedepends = meson\npkgname = x-utils\n\tdepends = glibc\npkgname = x-dkms\n\tdepends = x-utils=5\n\tdepends = dkms\n";
        assert_eq!(needs(two, false), ["dkms", "glibc", "meson"], "what the recipe makes itself isn't asked for");
        assert_eq!(needs(two, true), ["meson"]);
    }

    /// Plays Arch's recipe server with a local repository.
    #[cfg(target_os = "linux")]
    #[test]
    fn changes_survive_an_update_and_conflicts_keep_the_old_recipe() {
        let d = std::env::temp_dir().join(format!("iter-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let up = d.join("up");
        std::fs::create_dir_all(&up).unwrap();
        let put = |f: &Path, t: &str| std::fs::write(f.join("PKGBUILD"), t).unwrap();
        let commit = |f: &Path, m: &str| {
            git(f, &["add", "."]).unwrap();
            git(f, &["commit", "--quiet", "-m", m]).unwrap();
        };
        let recipe =
            |v: &str, extra: &str| format!("pkgname=hello\npkgver={v}\npkgrel=1\n\n# a\n# b\n# c\n\nbuild() {{\n  make{extra}\n}}\n");
        run("git", &["init", "--quiet", "-b", "main", &up.to_string_lossy()]).unwrap();
        put(&up, &recipe("1.0", ""));
        commit(&up, "1.0");
        git(&up, &["tag", "1.0-1"]).unwrap();
        let me = d.join("me");
        run("git", &["clone", "--quiet", &up.to_string_lossy(), &me.to_string_lossy()]).unwrap();
        git(&me, &["checkout", "--quiet", "-B", "mine"]).unwrap();
        git(&me, &["tag", "--force", "iter-original"]).unwrap();
        put(&me, &recipe("1.0", " FAST=1"));

        put(&up, &recipe("2.0", ""));
        commit(&up, "2.0");
        git(&up, &["tag", "2.0-1"]).unwrap();
        assert_eq!(carry_over(&me, "2.0-1"), Ok(true));
        assert_eq!(std::fs::read_to_string(me.join("PKGBUILD")).unwrap(), recipe("2.0", " FAST=1"), "new version, own change");

        put(&up, &recipe("3.0", " SLOW=1"));
        commit(&up, "3.0");
        git(&up, &["tag", "3.0-1"]).unwrap();
        assert_eq!(carry_over(&me, "3.0-1"), Ok(false));
        assert_eq!(std::fs::read_to_string(me.join("PKGBUILD")).unwrap(), recipe("2.0", " FAST=1"), "a conflict changes nothing");
        assert!(git(&me, &["status", "--porcelain"]).unwrap().is_empty());
        assert!(carry_over(&me, "9.9-9").is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
