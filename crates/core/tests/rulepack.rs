//! Rules that came between releases (`rulepack`): in front of the built-in
//! ones, entry by entry. One test: the pack in use is the process's.

use ludonimbus_core::rulepack::{self, Pack};
use ludonimbus_core::{achievements, adapters, crosssaves, xboxsaves};

#[test]
fn a_packs_entries_go_before_the_built_in_ones() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path());
    let (soh, all) = (adapters::find("soh").unwrap(), adapters::builtin().len());
    let (games, xbox) = (crosssaves::rules().len(), xboxsaves::rules().len());
    assert!(adapters::find("brand-new-recomp").is_none());
    assert_eq!(rulepack::version(), rulepack::built_in());

    // A published file: only with its key, and only when newer.
    let (sealed, key) = (include_bytes!("fixtures/rulepack/rules.json"), include_str!("fixtures/rulepack/test.key.pub"));
    let kept = tmp.path().join("rules").join("rules.json");
    assert!(rulepack::take(sealed, rulepack::PUBLIC_KEY).is_err());
    assert!(!kept.exists() && rulepack::version() == rulepack::built_in());
    assert!(rulepack::take(sealed, key).unwrap());
    assert_eq!((std::fs::read(&kept).unwrap().as_slice(), rulepack::version()), (sealed.as_slice(), 4_000_000_000));
    assert!(!rulepack::take(sealed, key).unwrap(), "the one in use already");
    assert_eq!(rulepack::files_in("rules/games"), [("x.yaml".to_string(), "id: x".to_string())]);
    // What it holds is no rule: the built-in ones are all there.
    assert_eq!((adapters::builtin().len(), crosssaves::rules().len()), (all, games));

    let adapters_yaml = r#"
- key: soh
  name: Changed
  match: { exe: soh.exe }
  saves: ["{install}/NewSave/**"]
- key: brand-new-recomp
  name: Brand New
  match: { exe: brandnew.exe }
  saves: ["{home}/Saved Games/Brand New/**"]
- key: from-the-future
  name: Needs a newer program
  saves: ["{install}/x"]
  hologram: true
- key: climbs-out
  name: Names a place it may not
  saves: ["{install}/../../x"]
"#;
    let game = r#"
id: some-new-game
name: Some New Game
ids: ["name:somenewgame"]
lines:
  - id: main
    platforms: { pc: { saves: Some/Saves }, switch: { saves: "{nxsave}" } }
"#;
    let codec = game.replace("some-new-game", "needs-a-codec").replace("saves: Some/Saves", "saves: Some/Saves, format: hologram");
    let xbox_yaml = "- { name: New Xbox Game, package: New.Game_abc, handler: 1c1f }\n";
    let files = [
        ("adapters/builtin.yaml", adapters_yaml),
        ("rules/games/some-new-game.yaml", game),
        ("rules/games/needs-a-codec.yaml", &codec),
        ("rules/games/below/ignored.yaml", game),
        ("adapters/xbox-saves.yaml", xbox_yaml),
        ("adapters/emulators.yaml", "not a list"),
        ("adapters/achievements/brand-new-recomp.json", r#"{ "name": "Brand New" }"#),
        ("adapters/achievements/zelda-oot-longshot.json", "broken"),
    ];
    let files = files.iter().map(|(p, t)| (p.to_string(), t.to_string())).collect();
    rulepack::use_for_tests(Pack { version: 4_000_000_001, files });
    assert_eq!(rulepack::version(), 4_000_000_001);

    // Replaced, added; what this program can't read or must not use is left
    // out, and everything built in is still there.
    assert_eq!((adapters::find("soh").unwrap().name.as_str(), adapters::find("soh").unwrap().saves[0].as_str()), ("Changed", "{install}/NewSave/**"));
    assert_eq!(adapters::find("brand-new-recomp").unwrap().name, "Brand New");
    assert!(adapters::find("from-the-future").is_none() && adapters::find("climbs-out").is_none());
    assert_eq!(adapters::builtin().len(), all + 1);
    assert!(adapters::find("rpcs3").is_some(), "a file of the pack that is no list counts for nothing");
    // A rule handed out before stays as it was.
    assert_ne!(soh.name, "Changed");

    assert!(crosssaves::rules().iter().any(|r| r.id == "some-new-game"));
    assert!(!crosssaves::rules().iter().any(|r| r.id == "needs-a-codec"));
    assert_eq!(crosssaves::rules().len(), games + 1);
    assert_eq!(xboxsaves::rule_for("New.Game_abc").map(|r| r.name.as_str()), Some("New Xbox Game"));
    assert_eq!(xboxsaves::rules().len(), xbox + 1);
    assert_eq!(achievements::rules::bundled("brand-new-recomp").map(|l| l.name), Some("Brand New".into()));
    assert!(achievements::rules::bundled("zelda-oot-longshot").is_some(), "the built-in list instead of a broken one");
}
