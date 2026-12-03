//! Where Steam games save, by app id (`adapters/steam-games.yaml`): for the
//! ones Ludusavi's database doesn't know, or has under another edition's
//! folder. Newer ones come between releases ([`crate::rulepack`]).

use crate::rulepack;
use serde::Deserialize;

/// One game in `adapters/steam-games.yaml`. Unknown fields are refused, so a
/// misspelt one fails the tests.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub name: String,
    /// Its app ids.
    pub steam: Vec<u32>,
    #[serde(default)]
    pub saves: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    /// Without `saves`: its title in Ludusavi's database.
    #[serde(default)]
    pub ludusavi: Option<String>,
}

/// Whether it says where the saves are, and only places it may.
fn sound(r: &Rule) -> bool {
    let somewhere = !r.saves.is_empty() || r.ludusavi.as_deref().is_some_and(|t| !t.trim().is_empty());
    somewhere && !r.steam.is_empty() && r.saves.iter().chain(&r.exclude).all(|p| rulepack::stays_below(p))
}

/// The rules: newer ones that came since the release, then the built-in ones.
pub fn rules() -> &'static [Rule] {
    static R: rulepack::Cached<Vec<Rule>> = rulepack::Cached::new();
    R.get(|| {
        let built_in: Vec<Rule> = serde_yaml::from_str(include_str!("../../../adapters/steam-games.yaml")).expect("adapters/steam-games.yaml must be valid");
        rulepack::entries("adapters/steam-games.yaml", sound).into_iter().chain(built_in).collect()
    })
}

/// The rule for the app `appid`.
pub fn of(appid: u32) -> Option<&'static Rule> {
    rules().iter().find(|r| r.steam.contains(&appid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_rules_are_sound() {
        let mut seen = std::collections::HashSet::new();
        for r in rules() {
            assert!(sound(r), "{r:?}");
            assert!(!r.name.trim().is_empty(), "{r:?}");
            for id in &r.steam {
                assert!(seen.insert(*id), "{id} twice");
            }
        }
        assert_eq!(of(1450080).map(|r| r.saves.clone()), Some(vec!["{home}/Saved Games/Falcom/Sen_no_Kiseki_III/*.{bmp,dat}".to_string()]));
        assert!(of(991270).is_none());
    }
}
