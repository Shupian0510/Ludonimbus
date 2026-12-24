//! Everything that can happen at every moment of an operation (scenes.txt).
//! A scene is a story with one of its steps marked: it is told again for each
//! moment of that step, with each thing that can happen there. What a walk
//! comes by is luck; of these nothing is left out.

use super::known::{self, Past};
use super::run::{named, run};
use super::story::{self, Act, Group, Step, Story, Trouble, When};
use super::ways;
use anyhow::{bail, ensure, Context, Result};

pub struct Scene {
    pub title: String,
    /// How it goes when nothing happens, past the known problems.
    pub past: Past,
    /// What the moments of the marked step are called ([`ways::names`]).
    pub names: Vec<String>,
    story: Story,
    /// The number of the step that is marked, and its moments.
    at: usize,
    moments: Vec<(Group, When)>,
    /// What somebody does at a moment of it, one at a time.
    meanwhile: Vec<(usize, Act)>,
}

/// One of the ways a scene can go: one thing happens at one of the moments.
pub struct Way {
    /// The number of its scene, and of the moment.
    pub scene: usize,
    pub moment: usize,
    /// What happens, and that with when, as the story says it.
    pub what: String,
    pub trouble: String,
    pub story: Story,
}

/// The scenes of scenes.txt.
pub fn scenes() -> Vec<Scene> {
    let parts = story::parts(include_str!("scenes.txt"));
    parts.iter().map(|part| read(part).with_context(|| format!("in scenes.txt, at {}", part[0])).unwrap()).collect()
}

fn read(lines: &[&str]) -> Result<Scene> {
    let [title, lines @ ..] = lines else { bail!("a scene is a title and a story") };
    let (others, lines): (Vec<&str>, Vec<&str>) = lines.iter().partition(|line| line.starts_with('~'));
    let story = story::read(lines.iter().map(|line| line.trim_start_matches('>')))?;
    let marked = |line: &&&str| line.starts_with('>');
    ensure!(lines.iter().filter(marked).count() == 1, "the one step to try is marked with a >");
    let at = lines.iter().filter(|line| story::is_step(line.trim_start_matches('>'))).position(|line| marked(&line)).context("no step is marked")?;
    let meanwhile = others.iter().map(|line| match story::step(line[1..].trim(), &story.devices)? {
        Step::Do { who, act, trouble: None } => Ok((who, act)),
        _ => bail!("a line with a ~ says what somebody does: {line}"),
    });
    let meanwhile = meanwhile.collect::<Result<_>>()?;
    let plain = run(&named(story.clone(), at));
    let moments = plain.seen[at].clone();
    let names = ways::names(&moments);
    Ok(Scene { title: title.to_string(), past: known::past(known::rows(), plain), names, story, at, moments, meanwhile })
}

impl Scene {
    /// The scene, the one with the number `scene`, once for each moment of the
    /// marked step, with one thing that can happen there: with the next of
    /// them each time, or once with each (`all`).
    pub fn ways(&self, scene: usize, all: bool) -> Vec<Way> {
        let mut ways = Vec::new();
        for (moment, (group, when)) in self.moments.iter().enumerate() {
            let goes_on: &[Trouble] = if *group == Group::Requests { &[Trouble::Offline, Trouble::Refused] } else { &[Trouble::Held] };
            let others = self.meanwhile.iter().map(|(who, act)| Trouble::Meanwhile(*who, act.clone()));
            let can: Vec<Trouble> = [Trouble::Ends, Trouble::Fails].iter().chain(goes_on).cloned().chain(others).collect();
            let these = match all {
                true => can,
                false => vec![can[moment % can.len()].clone()],
            };
            ways.extend(these.into_iter().map(|happens| {
                let mut story = self.story.clone();
                if let Step::Do { trouble, .. } = &mut story.steps[self.at] {
                    *trouble = Some((when.clone(), happens));
                }
                let told = story::told(&story.steps[self.at], &story.devices);
                let trouble = told.split_once("; at ").map_or("", |(_, trouble)| trouble).to_string();
                let what = trouble.split_once(": ").map_or("", |(_, what)| what).to_string();
                Way { scene, moment, what, trouble, story }
            }));
        }
        ways
    }
}
