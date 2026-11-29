//! The images Steam keeps of the games in an account's library, in
//! `<steam>/appcache/librarycache`: cover, hero (and its blurred copy),
//! logo, header and icon. Steam downloads them for every game it shows, so
//! they are there for installed and uninstalled games alike, without a
//! network request. Read only; Ludonimbus never writes there.
//!
//! Two layouts:
//! - current Steam: a folder per game, `<appid>/library_600x900.jpg`,
//!   `library_hero.jpg`, `library_hero_blur.jpg`, `library_header.jpg`,
//!   `header.jpg`, `logo.png`, and the icon named by its hash
//!   (`<40 hex>.jpg`). Some images sit one folder deeper, in a folder named
//!   by a hash (`<appid>/<40 hex>/library_hero.jpg`), and some carry the
//!   language they are drawn for (`library_600x900_schinese.jpg`);
//! - older Steam: flat files, `<appid>_library_600x900.jpg`,
//!   `<appid>_library_hero.jpg`, `<appid>_header.jpg`, `<appid>_logo.png`,
//!   `<appid>_icon.jpg`.

use std::path::{Path, PathBuf};

/// Steam's CDN for the store's images of each game
/// (`<CDN>/<appid>/library_600x900.jpg` and so on), the same images the
/// library cache keeps.
pub const CDN: &str = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps";

/// The kinds of image Steam keeps of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The tall cover (600×900).
    Cover,
    /// The wide background of the game's page.
    Hero,
    /// The hero, blurred.
    HeroBlur,
    /// The game's name as a transparent image.
    Logo,
    /// The wide banner (460×215).
    Header,
    /// The small square icon.
    Icon,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Cover, Kind::Hero, Kind::HeroBlur, Kind::Logo, Kind::Header, Kind::Icon];

    /// Its name in URLs (`cover`, `hero`, `hero_blur`, `logo`, `header`, `icon`).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Cover => "cover",
            Kind::Hero => "hero",
            Kind::HeroBlur => "hero_blur",
            Kind::Logo => "logo",
            Kind::Header => "header",
            Kind::Icon => "icon",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == s)
    }

    /// The image Steam keeps of a game for a kind of artwork as Ludonimbus
    /// names them (`cover`, `wide`, `hero`, `logo`, `icon`).
    pub fn of_art(kind: &str) -> Option<Kind> {
        Some(match kind {
            "cover" => Kind::Cover,
            "wide" => Kind::Header,
            "hero" => Kind::Hero,
            "logo" => Kind::Logo,
            "icon" => Kind::Icon,
            _ => return None,
        })
    }

    /// Where Steam's public CDN has this image of the game `appid`: the
    /// store's assets, under the same names the library cache uses (the
    /// icon is named by a hash only Steam's app info knows).
    pub fn cdn_url(self, appid: u32) -> Option<String> {
        let name = match self {
            Kind::Cover => "library_600x900.jpg",
            Kind::Hero => "library_hero.jpg",
            Kind::Logo => "logo.png",
            Kind::Header => "header.jpg",
            Kind::HeroBlur | Kind::Icon => return None,
        };
        Some(format!("{CDN}/{appid}/{name}"))
    }

    /// The file names (without extension) Steam uses for it, best first.
    fn stems(self) -> &'static [&'static str] {
        match self {
            Kind::Cover => &["library_600x900_2x", "library_600x900"],
            Kind::Hero => &["library_hero_2x", "library_hero"],
            Kind::HeroBlur => &["library_hero_blur"],
            Kind::Logo => &["logo_2x", "logo"],
            Kind::Header => &["library_header_2x", "library_header", "header"],
            Kind::Icon => &["icon"],
        }
    }
}

/// Every image Steam keeps of one game (`None`: not there).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Images {
    pub cover: Option<PathBuf>,
    pub hero: Option<PathBuf>,
    pub hero_blur: Option<PathBuf>,
    pub logo: Option<PathBuf>,
    pub header: Option<PathBuf>,
    pub icon: Option<PathBuf>,
}

impl Images {
    pub fn get(&self, kind: Kind) -> Option<&PathBuf> {
        match kind {
            Kind::Cover => self.cover.as_ref(),
            Kind::Hero => self.hero.as_ref(),
            Kind::HeroBlur => self.hero_blur.as_ref(),
            Kind::Logo => self.logo.as_ref(),
            Kind::Header => self.header.as_ref(),
            Kind::Icon => self.icon.as_ref(),
        }
    }
}

/// Steam's library cache folder.
pub fn dir(steam_root: &Path) -> PathBuf {
    steam_root.join("appcache").join("librarycache")
}

/// Every image of the game `appid` in the library cache of the Steam at
/// `steam_root`.
pub fn images(steam_root: &Path, appid: u32) -> Images {
    let cache = dir(steam_root);
    Images {
        cover: find(&cache, appid, Kind::Cover),
        hero: find(&cache, appid, Kind::Hero),
        hero_blur: find(&cache, appid, Kind::HeroBlur),
        logo: find(&cache, appid, Kind::Logo),
        header: find(&cache, appid, Kind::Header),
        icon: find(&cache, appid, Kind::Icon),
    }
}

/// One image of the game `appid`, when Steam has it.
pub fn file(steam_root: &Path, appid: u32, kind: Kind) -> Option<PathBuf> {
    find(&dir(steam_root), appid, kind)
}

const IMAGE_EXTS: [&str; 3] = ["jpg", "png", "webp"];

fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn is_hash(s: &str) -> bool {
    s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn stem_of(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    out.sort();
    out
}

fn modified(p: &Path) -> std::time::SystemTime {
    std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH)
}

/// The image of `kind` among `files` (one folder's): a file named by one of
/// the kind's names, best name first; for each name the plain file before
/// one drawn for a language (`<name>_<language>`).
fn pick(files: &[PathBuf], kind: Kind) -> Option<PathBuf> {
    let images: Vec<&PathBuf> = files.iter().filter(|p| p.is_file() && is_image(p)).collect();
    for stem in kind.stems() {
        if let Some(p) = images.iter().find(|p| stem_of(p) == *stem) {
            return Some((*p).clone());
        }
        // A language's own image: `library_600x900_schinese`, never another
        // kind that starts the same (`library_hero_blur` for `library_hero`).
        let localized = images.iter().find(|p| {
            let s = stem_of(p);
            s.strip_prefix(stem)
                .and_then(|rest| rest.strip_prefix('_'))
                .is_some_and(|lang| !lang.is_empty() && lang.chars().all(|c| c.is_ascii_lowercase()) && !is_kind_suffix(lang))
        });
        if let Some(p) = localized {
            return Some((*p).clone());
        }
    }
    None
}

/// Words after a kind's name that make another kind (`library_hero_blur`).
fn is_kind_suffix(rest: &str) -> bool {
    matches!(rest, "blur" | "2x")
}

fn find(cache: &Path, appid: u32, kind: Kind) -> Option<PathBuf> {
    let game = cache.join(appid.to_string());
    let files = files_in(&game);
    // The icon: the image named by its hash, in the game's folder.
    if kind == Kind::Icon {
        let icon = files.iter().find(|p| p.is_file() && is_image(p) && is_hash(&stem_of(p))).cloned();
        if icon.is_some() {
            return icon;
        }
    } else if let Some(p) = pick(&files, kind) {
        return Some(p);
    }
    // One folder deeper, in folders named by a hash: the newest.
    if kind != Kind::Icon {
        let deeper = files
            .iter()
            .filter(|d| d.is_dir() && d.file_name().is_some_and(|n| is_hash(&n.to_string_lossy())))
            .filter_map(|d| pick(&files_in(d), kind))
            .max_by_key(|p| modified(p));
        if deeper.is_some() {
            return deeper;
        }
    }
    // Older Steam: `<appid>_<name>.<ext>` beside the folders.
    let flat: Vec<PathBuf> = kind.stems().iter().flat_map(|stem| IMAGE_EXTS.iter().map(move |ext| cache.join(format!("{appid}_{stem}.{ext}")))).collect();
    flat.into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"img").unwrap();
    }

    #[test]
    fn reads_the_folder_per_game_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let game = dir(root).join("813230");
        let icon = game.join("860b275ec0e63d6a74f6f3f9fc8dd75a49065f07.jpg");
        for f in ["library_600x900.jpg", "library_header.jpg", "library_hero.jpg", "library_hero_blur.jpg", "logo.png"] {
            touch(&game.join(f));
        }
        touch(&icon);
        let all = images(root, 813230);
        assert_eq!(all.cover, Some(game.join("library_600x900.jpg")));
        assert_eq!(all.hero, Some(game.join("library_hero.jpg")));
        assert_eq!(all.hero_blur, Some(game.join("library_hero_blur.jpg")));
        assert_eq!(all.logo, Some(game.join("logo.png")));
        assert_eq!(all.header, Some(game.join("library_header.jpg")));
        assert_eq!(all.icon, Some(icon));
        assert_eq!(file(root, 813230, Kind::Logo), Some(game.join("logo.png")));
        // A game Steam has no images of.
        assert_eq!(images(root, 42), Images::default());
    }

    #[test]
    fn reads_hashed_folders_and_languages() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let game = dir(root).join("1044620");
        let hashed = game.join("7e9682047fc6f1b558f0d4ddee8e5cdb2e844dd2");
        touch(&hashed.join("library_header.jpg"));
        touch(&game.join("library_600x900_schinese.jpg"));
        touch(&game.join("logo_schinese.png"));
        touch(&game.join("library_hero.jpg"));
        touch(&game.join("library_hero_blur.jpg"));
        touch(&game.join("a00d9c3180443e60ada178223086dca080450e1a.jpg"));
        // Not an image of the game: Steam's own index.
        touch(&dir(root).join("assetcache.vdf"));
        let all = images(root, 1044620);
        assert_eq!(all.header, Some(hashed.join("library_header.jpg")));
        assert_eq!(all.cover, Some(game.join("library_600x900_schinese.jpg")));
        assert_eq!(all.logo, Some(game.join("logo_schinese.png")));
        // The hero is not its blurred copy, and the other way round.
        assert_eq!(all.hero, Some(game.join("library_hero.jpg")));
        assert_eq!(all.hero_blur, Some(game.join("library_hero_blur.jpg")));
        assert_eq!(all.icon, Some(game.join("a00d9c3180443e60ada178223086dca080450e1a.jpg")));

        // Only a blurred hero: no hero.
        let other = dir(root).join("7");
        touch(&other.join("library_hero_blur.jpg"));
        assert_eq!(file(root, 7, Kind::Hero), None);
        // The store header when there is no library one.
        let store = dir(root).join("1086940").join("48a2fcbda8565bb45025e98fd8ebde8a7203f6a0").join("header.jpg");
        touch(&store);
        assert_eq!(file(root, 1086940, Kind::Header), Some(store));
    }

    #[test]
    fn reads_the_older_flat_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cache = dir(root);
        for f in ["620_icon.jpg", "620_library_600x900.jpg", "620_library_hero.jpg", "620_logo.png", "620_header.jpg"] {
            touch(&cache.join(f));
        }
        let all = images(root, 620);
        assert_eq!(all.icon, Some(cache.join("620_icon.jpg")));
        assert_eq!(all.cover, Some(cache.join("620_library_600x900.jpg")));
        assert_eq!(all.hero, Some(cache.join("620_library_hero.jpg")));
        assert_eq!(all.logo, Some(cache.join("620_logo.png")));
        assert_eq!(all.header, Some(cache.join("620_header.jpg")));
        assert_eq!(all.hero_blur, None);
        // Another game's flat files are not this one's.
        assert_eq!(images(root, 62), Images::default());
    }

    #[test]
    fn kind_names() {
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.name()), Some(k));
        }
        assert_eq!(Kind::parse("grid"), None);
    }
}
