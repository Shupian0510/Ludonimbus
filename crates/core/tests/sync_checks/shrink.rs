//! Makes a story that went wrong as short and as plain as it can be while
//! it still goes wrong the same way.

use super::rules::Rule;
use super::run::{run, Ran};
use super::story::{Act, Kind, Side, Step, Story, Trouble, NAMES};
use super::world::{files_of, looks};

/// The shortest story found for what went wrong in `ran`: with one step less,
/// or with anything in it made plainer, the same rule wouldn't be broken.
/// `counts`: whether a story that breaks the rule is still about the same
/// problem.
pub fn shrink(ran: &Ran, counts: &dyn Fn(&Ran) -> bool) -> Ran {
    let Some((wrong, at)) = &ran.wrong else { return ran.clone() };
    let mut best = ran.clone();
    // Nothing after it counts.
    best.story.steps.truncate(at + 1);
    loop {
        let before = weight(&best.story);
        without_steps(&mut best, wrong.rule, counts);
        for story in plainer(&best.story) {
            attempt(&mut best, story, wrong.rule, counts);
        }
        if weight(&best.story) == before {
            break;
        }
    }
    let named = in_order(&best.story);
    if named != best.story {
        let ran = run(&named);
        if ran.wrong.as_ref().is_some_and(|(w, _)| w.rule == wrong.rule) && counts(&ran) && ran.end == 0 {
            best = ran;
        }
    }
    best
}

/// Takes `story` for the best one if it goes wrong the same way.
fn attempt(best: &mut Ran, story: Story, rule: Rule, counts: &dyn Fn(&Ran) -> bool) {
    if weight(&story) >= weight(&best.story) {
        return;
    }
    let mut ran = run(&story);
    let Some((wrong, at)) = &ran.wrong else { return };
    let same = wrong.rule == rule;
    ran.story.steps.truncate(at + 1);
    // What the end did is told too, so it can come out longer.
    if same && weight(&ran.story) < weight(&best.story) && counts(&ran) {
        *best = ran;
    }
}

/// Leaves out as many steps as possible, many at once first.
fn without_steps(best: &mut Ran, rule: Rule, counts: &dyn Fn(&Ran) -> bool) {
    let mut size = best.story.steps.len().div_ceil(2);
    while size > 0 {
        let mut end = best.story.steps.len();
        while end > 0 {
            let start = end.saturating_sub(size);
            let mut story = best.story.clone();
            story.steps.drain(start..end);
            attempt(best, story, rule, counts);
            end = start.min(best.story.steps.len());
        }
        size /= 2;
    }
}

/// How much there is to a story: fewer devices are less, then fewer steps,
/// then plainer ones.
fn weight(story: &Story) -> (usize, usize, usize) {
    let act = |act: &Act| match act {
        Act::Play(save) => files_of(save).len() - 1 + 2 * (looks(save) != save) as usize,
        Act::Exit => 1,
        Act::Launch(None) => 2,
        Act::Look => 3,
        Act::Launch(Some(_)) => 4,
        Act::Sync(None) | Act::SyncAll => 5,
        Act::Sync(Some(_)) | Act::Answer(_) => 6,
        _ => 7,
    };
    let steps = story.steps.iter().map(|step| match step {
        Step::Days(_) => 70,
        Step::Do { act: does, trouble, .. } => {
            10 * act(does)
                + trouble.as_ref().map_or(0, |(_, trouble)| match trouble {
                    Trouble::Offline => 4,
                    Trouble::Fails => 5,
                    Trouble::Refused | Trouble::Held => 6,
                    Trouble::Ends => 7,
                    Trouble::Meanwhile(_, other) => 8 + act(other),
                })
        }
    });
    let devices = story.devices.iter().map(|w| 2 * (w.kind == Kind::Ryujinx) as usize + (w.key != "sky") as usize + w.synced as usize);
    let marks = [story.new_cloud, story.tidy, story.same.is_some()].iter().filter(|m| **m).count();
    (story.devices.len(), story.steps.len(), steps.sum::<usize>() + devices.sum::<usize>() + marks)
}

/// The same story, each time with one thing made plainer.
fn plainer(story: &Story) -> Vec<Story> {
    let mut all = Vec::new();
    let mut with = |change: &dyn Fn(&mut Story)| {
        let mut new = story.clone();
        change(&mut new);
        if new != *story {
            all.push(new);
        }
    };
    with(&|s| s.same = None);
    with(&|s| s.tidy = false);
    with(&|s| s.new_cloud = false);
    for n in (0..story.devices.len()).rev() {
        with(&|s| without_device(s, n));
        with(&|s| s.devices[n].key = "sky".into());
        with(&|s| s.devices[n].synced = false);
        if story.devices[n].kind == Kind::Ryujinx {
            with(&|s| s.devices[n].kind = Kind::Eden);
        }
    }
    with(&|s| renumber(s, |_| 2));
    // One that came out like another doesn't.
    let alike = story.acts().filter_map(|act| if let Act::Play(save) = act { save.split_once('=') } else { None });
    for (own, like) in alike {
        with(&|s| rename(s, &format!("{own}={like}"), own));
    }
    for n in 0..story.steps.len() {
        let Step::Do { act, trouble, .. } = &story.steps[n] else { continue };
        if trouble.is_some() {
            with(&|s| {
                if let Step::Do { trouble, .. } = &mut s.steps[n] {
                    *trouble = None;
                }
            });
        }
        let instead: &[Act] = match act {
            Act::Launch(Some(_)) => &[Act::Launch(None)],
            Act::Sync(side) => &[Act::Exit, Act::Launch(None), Act::Launch(*side), Act::Sync(None)],
            Act::Answer(side) => &[Act::Launch(Some(*side))],
            Act::SyncAll | Act::Background | Act::Keep | Act::Checkpoint => &[Act::Exit, Act::Launch(None), Act::Sync(None), Act::SyncAll],
            // Steam brings saves then, too.
            Act::Sleep => &[Act::Launch(None)],
            // It begins with the list of versions.
            Act::Restore(_) | Act::Learn => &[Act::Look],
            Act::Import => &[Act::Look, Act::Launch(None), Act::Launch(Some(Side::Cloud)), Act::AddAgain],
            _ => &[],
        };
        for new in instead {
            with(&|s| {
                if let Step::Do { act, .. } = &mut s.steps[n] {
                    *act = new.clone();
                }
            });
        }
    }
    all
}

/// Without the device with this number and all it did.
fn without_device(story: &mut Story, gone: usize) {
    if story.devices.len() < 2 {
        return;
    }
    story.devices.remove(gone);
    let number = |n: &mut usize| *n -= (*n > gone) as usize;
    story.steps.retain_mut(|step| {
        let Step::Do { who, trouble, .. } = step else { return true };
        if *who == gone {
            return false;
        }
        number(who);
        if matches!(trouble, Some((_, Trouble::Meanwhile(other, _))) if *other == gone) {
            *trouble = None;
        }
        if let Some((_, Trouble::Meanwhile(other, _))) = trouble {
            number(other);
        }
        true
    });
}

/// Every act of a story, those done in between too.
fn acts(story: &mut Story) -> impl Iterator<Item = (usize, &mut Act)> {
    story.steps.iter_mut().flat_map(|step| {
        let Step::Do { who, act, trouble } = step else { return vec![] };
        let other = trouble.as_mut().and_then(|(_, t)| match t {
            Trouble::Meanwhile(who, act) => Some((*who, act)),
            _ => None,
        });
        [Some((*who, act)), other].into_iter().flatten().collect()
    })
}

/// Another name for a save, wherever it is done something with.
fn rename(story: &mut Story, old: &str, new: &str) {
    for (_, act) in acts(story) {
        if let Act::Play(save) | Act::Restore(save) | Act::Bring(save) | Act::Pick(save) = act {
            if save == old {
                *save = new.to_string();
            }
        }
    }
}

/// Calls the saves by whose they are and the order they were made in. `files`:
/// how many files the save of this name is to have ([`files_of`]). Of those that
/// came out the same the first has the plain name, and the others that one in
/// theirs.
fn renumber(story: &mut Story, files: impl Fn(&str) -> usize) {
    let letters: Vec<String> = story.devices.iter().map(|w| w.name[..1].to_lowercase()).collect();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut numbers = 1..;
    for (who, act) in acts(story) {
        if let Act::Play(save) = act {
            let like = names.iter().find(|(old, _)| looks(old) == looks(save)).map(|(_, new)| new.clone());
            let number = numbers.find(|n| like.is_some() || files_of(&format!("a{n}")).len() == files(save)).unwrap();
            let new = format!("{}{number}{}", letters[who], like.map_or(String::new(), |like| format!("={}", looks(&like))));
            names.push((std::mem::replace(save, new.clone()), new));
        }
    }
    for (_, act) in acts(story) {
        if let Act::Restore(save) | Act::Bring(save) = act {
            if let Some((_, new)) = names.iter().find(|(old, _)| old == save) {
                *save = new.clone();
            }
        }
    }
}

#[test]
fn saves_that_came_out_the_same_still_do_with_other_names() {
    let told = |steps: &str| super::story::read(["Ann: Pc sky", "Bob: Pc sky"].into_iter().chain(steps.split("; "))).unwrap();
    let mut story = told("Bob plays b4=a2; Ann plays a7; Ann plays a9=a2; Bob restores a9=a2; Ann plays a2; Ann brings b4=a2 by hand");
    renumber(&mut story, |save| files_of(save).len());
    assert_eq!(story, told("Bob plays b1; Ann plays a2; Ann plays a3=b1; Bob restores a3=b1; Ann plays a4=b1; Ann brings b1 by hand"));
    rename(&mut story, "a3=b1", "a3");
    assert_eq!(story, told("Bob plays b1; Ann plays a2; Ann plays a3; Bob restores a3; Ann plays a4=b1; Ann brings b1 by hand"));
}

/// The devices in the order they come in, called Ann, Bob and so on; the ids
/// `sky` and `sky-9` when there are two.
fn in_order(story: &Story) -> Story {
    let mut story = story.clone();
    let mut order: Vec<usize> = Vec::new();
    for (who, _) in acts(&mut story) {
        if !order.contains(&who) {
            order.push(who);
        }
    }
    order.extend((0..story.devices.len()).filter(|n| !order.contains(n)).collect::<Vec<_>>());
    let new = |n: usize| order.iter().position(|&o| o == n).unwrap();
    for step in &mut story.steps {
        if let Step::Do { who, trouble, .. } = step {
            *who = new(*who);
            if let Some((_, Trouble::Meanwhile(other, _))) = trouble {
                *other = new(*other);
            }
        }
    }
    story.devices = order.iter().map(|&n| story.devices[n].clone()).collect();
    let first = story.devices[0].key.clone();
    let others: Vec<String> = story.devices.iter().map(|w| w.key.clone()).filter(|k| *k != first).collect();
    for (who, name) in story.devices.iter_mut().zip(NAMES) {
        who.name = name.into();
        who.key = match others.iter().position(|k| *k == who.key) {
            None => "sky".into(),
            Some(n) => format!("sky-{}", 9 - n),
        };
    }
    renumber(&mut story, |save| files_of(save).len());
    story
}
