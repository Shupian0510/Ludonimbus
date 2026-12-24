//! Which ways the scenes can go are wrong, and by which known problem
//! (ways.txt).
//!
//! A problem is known by what it takes to come to it ([`super::known`]), and
//! something new that takes much the same passes for it. In a scene it
//! doesn't: the list says at which moments what has to happen there, which
//! rule is broken then, and the ticket of that. A way that goes wrong and isn't
//! in the list is new, however much it looks like one that is, and one in the
//! list that goes right is solved.
//!
//! The list isn't written by hand. `SYNC_MOMENTS=write` does that, and git
//! shows what is different. So that this isn't much, a moment that there are
//! more of by its name goes by the last one before it that there is only one
//! of: when a file is read once more early on, the moments after it keep their
//! names.

use super::known::{self, Past};
use super::scenes::{Scene, Way};
use super::story::{self, Group, When};
use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

const HEAD: &str = "\
// Where the scenes of scenes.txt go wrong, all by problems that are known: the
// ticket and the rule that is broken, at which moments, and what happens then.
// `a > b`: the first b after a. `a .. b`: from a to b. The test writes this
// (SYNC_MOMENTS=write, docs/testing.md), nobody else.
";

/// What a way is wrong by: `#377 Torn`. Nothing, when it goes right.
pub type By = BTreeSet<String>;

pub fn by(past: &Past) -> By {
    past.met.iter().map(|(n, rule)| format!("{} {rule}", known::rows()[*n].ticket)).collect()
}

/// What the list calls the moments of a step.
pub fn names(moments: &[(Group, When)]) -> Vec<String> {
    let name = |when: &When| match when {
        When::Named(name, _) => name.clone(),
        _ => when.to_string(),
    };
    let mut times: HashMap<String, usize> = HashMap::new();
    moments.iter().for_each(|(_, when)| *times.entry(name(when)).or_default() += 1);
    let (mut only, mut since) = (None, HashMap::<String, usize>::new());
    let names = moments.iter().map(|(_, when)| {
        let name = name(when);
        if times[&name] == 1 {
            since.clear();
            return only.insert(name).clone();
        }
        let nth = since.entry(name.clone()).or_default();
        let this = When::Named(name, *nth);
        *nth += 1;
        only.as_ref().map_or(this.to_string(), |only| format!("{only} > {this}"))
    });
    names.collect()
}

/// One thing that happens at some moments in a row, and the same comes of it
/// each time.
struct Span<T> {
    from: usize,
    to: usize,
    /// These are the first moment it can happen at, and the last.
    first: bool,
    last: bool,
    what: String,
    is: T,
}

/// What came of the ways of one scene, put together: first all where the same
/// happened, each with its moments in their order.
fn spans<T: PartialEq + Clone>(ways: &[(&Way, T)]) -> Vec<Span<T>> {
    let mut each: Vec<&str> = Vec::new();
    for (way, _) in ways {
        if !each.contains(&way.what.as_str()) {
            each.push(&way.what);
        }
    }
    let of = |what: &str| {
        let these: Vec<_> = ways.iter().filter(|(way, _)| way.what == what).collect();
        let ends = |these: &[&(&Way, T)]| (these[0].0.moment, these[these.len() - 1].0.moment);
        let (first, last) = ends(&these);
        let same = these.chunk_by(|a, b| a.1 == b.1).map(|these| {
            let (from, to) = ends(these);
            Span { from, to, first: from == first, last: to == last, what: what.to_string(), is: these[0].1.clone() }
        });
        same.collect::<Vec<_>>()
    };
    each.into_iter().flat_map(of).collect()
}

impl<T> Span<T> {
    /// `put version .. swap a.sav: the program ends`.
    fn told(&self, names: &[String]) -> String {
        let (from, to) = (&names[self.from], &names[self.to]);
        let at = match (self.first, self.last) {
            (true, true) => "any moment".to_string(),
            _ if self.from == self.to => from.clone(),
            (true, _) => format!(".. {to}"),
            (_, true) => format!("{from} .."),
            _ => format!("{from} .. {to}"),
        };
        format!("{at}: {}", self.what)
    }

    /// The other way round.
    fn read(told: &str, names: &[String], is: T) -> Result<Span<T>> {
        let (at, what) = told.split_once(": ").context("at which moments, and what happens")?;
        let number = |name: &str| names.iter().position(|n| n == name).with_context(|| format!("there is no such moment any more: {name}"));
        let (from, to) = match at {
            "any moment" => (None, None),
            _ => match at.strip_prefix(".. ") {
                Some(to) => (None, Some(number(to)?)),
                None => match at.strip_suffix(" ..") {
                    Some(from) => (Some(number(from)?), None),
                    None => {
                        let (from, to) = at.split_once(" .. ").unwrap_or((at, at));
                        (Some(number(from)?), Some(number(to)?))
                    }
                },
            },
        };
        let (first, last) = (from.is_none(), to.is_none());
        Ok(Span { from: from.unwrap_or(0), to: to.unwrap_or(names.len() - 1), first, last, what: what.to_string(), is })
    }
}

fn file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sync_checks/ways.txt")
}

/// The scenes in ways.txt, with their lines.
fn listed() -> Result<BTreeMap<String, Vec<String>>> {
    let text = std::fs::read_to_string(file()).context("ways.txt")?;
    let parts = story::parts(&text).into_iter();
    Ok(parts.map(|part| (part[0].to_string(), part[1..].iter().map(|line| line.trim().to_string()).collect())).collect())
}

/// What ways.txt says, scene by scene: what is wrong when nothing happens, and
/// the lines about what does.
pub struct List(Vec<(By, Vec<Span<By>>)>);

/// How a line ends that is about nothing happening.
const PLAIN: &str = " when nothing happens";

impl List {
    pub fn read(scenes: &[Scene]) -> Result<List> {
        let mut listed = listed()?;
        let mut list = Vec::new();
        for scene in scenes {
            let (mut plain, mut spans) = (By::new(), Vec::new());
            for line in listed.remove(&scene.title).unwrap_or_default() {
                let by = |by: &str| by.split(", ").map(str::to_string).collect();
                match (line.strip_suffix(PLAIN), line.split_once(" at ")) {
                    (Some(wrong), _) => plain = by(wrong),
                    (_, Some((wrong, told))) => {
                        spans.push(Span::read(told, &scene.names, by(wrong)).with_context(|| format!("in ways.txt, {}: {line}", scene.title))?);
                    }
                    _ => bail!("in ways.txt, {}: {line} doesn't say when", scene.title),
                }
            }
            list.push((plain, spans));
        }
        match listed.into_keys().next() {
            Some(title) => bail!("ways.txt has a scene that scenes.txt doesn't: {title}"),
            None => Ok(List(list)),
        }
    }

    /// What this way is wrong by.
    pub fn at(&self, way: &Way) -> By {
        let here = |span: &&Span<By>| span.what == way.what && (span.from..=span.to).contains(&way.moment);
        self.0[way.scene].1.iter().find(here).map(|span| span.is.clone()).unwrap_or_default()
    }

    /// Where the ways of a scene, or the scene when nothing happens, came to
    /// something else: what and when, and the first of them. `came` has them
    /// in their order.
    pub fn different<'a>(&self, scenes: &[Scene], came: &[(&'a Way, By)]) -> Vec<(String, Option<&'a Way>)> {
        let told = |by: &By| if by.is_empty() { "goes right".to_string() } else { format!("is wrong by {}", join(by)) };
        let differ = |scene: &Scene, when: &str, now: &By, said: &By| format!("{}{when}\n  It {} now. In the list it {}.", scene.title, told(now), told(said));
        let mut all = Vec::new();
        for (n, these) in by_scene(came) {
            let (scene, plain) = (&scenes[n], by(&scenes[n].past));
            if plain != self.0[n].0 {
                all.push((differ(scene, PLAIN, &plain, &self.0[n].0), None));
            }
            let both: Vec<(&Way, (By, By))> = these.iter().map(|(way, by)| (*way, (by.clone(), self.at(way)))).collect();
            for span in spans(&both).into_iter().filter(|span| span.is.0 != span.is.1) {
                let first = these.iter().map(|(way, _)| *way).find(|way| way.moment == span.from && way.what == span.what);
                all.push((differ(scene, &format!(", at {}", span.told(&scene.names)), &span.is.0, &span.is.1), first));
            }
        }
        all
    }
}

/// The ways of each scene that there are some of, with its number.
fn by_scene<'a, 'b>(came: &'b [(&'a Way, By)]) -> impl Iterator<Item = (usize, &'b [(&'a Way, By)])> {
    came.chunk_by(|a, b| a.0.scene == b.0.scene).map(|these| (these[0].0.scene, these))
}

fn join(by: &By) -> String {
    by.iter().map(String::as_str).collect::<Vec<_>>().join(", ")
}

/// Writes ways.txt anew with what came of these ways, all there are of a
/// scene. What it says of the other scenes stays.
pub fn write(scenes: &[Scene], came: &[(&Way, By)]) -> Result<()> {
    let mut lines = listed()?;
    for (n, these) in by_scene(came) {
        let (scene, plain) = (&scenes[n], by(&scenes[n].past));
        let plain = (!plain.is_empty()).then(|| join(&plain) + PLAIN);
        let wrong = spans(these).into_iter().filter(|span| !span.is.is_empty());
        lines.insert(scene.title.clone(), plain.into_iter().chain(wrong.map(|span| format!("{} at {}", join(&span.is), span.told(&scene.names)))).collect());
    }
    let mut text = HEAD.to_string();
    for scene in scenes {
        match lines.get(&scene.title) {
            Some(lines) if !lines.is_empty() => text += &format!("\n{}\n  {}\n", scene.title, lines.join("\n  ")),
            _ => {}
        }
    }
    std::fs::write(file(), text).context("ways.txt")
}
