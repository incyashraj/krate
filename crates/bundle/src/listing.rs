//! What an app says about itself for a store listing (IC-1015): who it is
//! for, what it is, and what it does with a person's data.
//!
//! The AI that makes an app writes these answers into `listing.toml` beside
//! the manifest, and the build carries them in the bundle as the declared
//! extension group `ext/krate/listing/` -- covered by the signature like
//! every entry, left out of the execution identity, and ignored by Players
//! that predate it (the manifest itself refuses unknown keys, so the answers
//! cannot live there without breaking every installed Player).
//!
//! Every publish door shows the answers prefilled and the maker publishes
//! them as their own; an app made by hand is prefilled from what it asks
//! for, and what cannot be known from that stays blank for the maker.

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// The publish screen, once for every door (IC-1015): the questions and
/// their hints, the categories, the age rule and the one table from a
/// capability to the plain line a person reads about their data. Desktop
/// Studio and web Studio render it (studio/ui/publish-screen.json is this
/// file, held equal by a test), the CLI prints it, and this module answers
/// from it, so no door can say a question, a shelf or a data line another
/// does not.
pub const SCREEN_JSON: &str = include_str!("publish-screen.json");

/// [`SCREEN_JSON`], read.
#[derive(Debug, Deserialize)]
pub struct Screen {
    pub v: u32,
    pub card: Card,
    pub owner_ai: String,
    pub owner_hand: String,
    pub blank: String,
    pub missing: String,
    pub who: Group,
    pub questions: Vec<Question>,
    /// In order: the first question answered yes sets the rating.
    pub ratings: Vec<(String, String)>,
    pub rating_none: String,
    pub category: CategoryGroup,
    /// Shelf id and the word a person reads, in the order shown.
    pub categories: Vec<(String, String)>,
    pub summary: Words,
    pub data_title: String,
    pub data_hint: String,
    pub data_none: String,
    /// The line for a capability this table does not know yet, with
    /// `{capability}` for its name: a new capability never breaks a screen.
    pub data_fallback: String,
    /// A capability (or its `module.` prefix, or `module.action:resource`)
    /// to its line, or `null` for one that touches no data. The longest
    /// matching key wins.
    pub data: Vec<(String, Option<String>)>,
}

#[derive(Debug, Deserialize)]
pub struct Card {
    pub title: String,
    pub listed: String,
    pub link_only: String,
    pub not_yet: String,
}

#[derive(Debug, Deserialize)]
pub struct Group {
    pub title: String,
    pub hint: String,
}

#[derive(Debug, Deserialize)]
pub struct CategoryGroup {
    pub title: String,
    pub hint: String,
    pub pick: String,
}

#[derive(Debug, Deserialize)]
pub struct Question {
    pub key: String,
    pub words: String,
    pub hint: String,
}

#[derive(Debug, Deserialize)]
pub struct Words {
    pub words: String,
    pub hint: String,
}

/// The publish screen, read once.
pub fn screen() -> &'static Screen {
    static SCREEN: OnceLock<Screen> = OnceLock::new();
    SCREEN.get_or_init(|| serde_json::from_str(SCREEN_JSON).expect("publish-screen.json is valid"))
}

/// The listing's extension group name, owned by `krate`.
pub const LISTING_NAME: &str = "listing";
/// The one entry the listing group holds.
pub const LISTING_ENTRY: &str = "ext/krate/listing/listing.json";
/// The file in an app's folder the AI writes.
pub const LISTING_FILE: &str = "listing.toml";
/// The shelves a listed app sits on, the same list the hub uses.
pub const CATEGORIES: [&str; 6] = [
    "games",
    "productivity",
    "tools",
    "media",
    "learning",
    "apps",
];
/// Longest one-line description, in characters.
pub const SUMMARY_MAX: usize = 140;
/// Most data-use lines, and the longest one, in characters.
pub const DATA_LINES_MAX: usize = 12;
pub const DATA_LINE_MAX: usize = 160;

/// The four yes/no questions that set an age rating. `None` is not
/// answered yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Age {
    /// Scary or violent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scary: Option<bool>,
    /// Adult themes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adult: Option<bool>,
    /// Talks or plays with people the person does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strangers: Option<bool>,
    /// Real-money spending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub money: Option<bool>,
}

/// An app's own declaration (version 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    #[serde(default = "one")]
    pub v: u32,
    #[serde(default)]
    pub age: Age,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// What it does with a person's data, one plain line each: "Uses the
    /// microphone for voice chat".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<String>,
    /// The pictures its store page shows (IC-1015), when the app knows
    /// better than its first seconds: each a moment to take, on a phone or
    /// a computer. Without any, Krate picks frames from the app's first
    /// seconds that differ from each other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shots: Vec<ShotPlan>,
}

/// Most pictures a listing asks for.
pub const SHOTS_MAX: usize = 8;

/// One picture for the store page, from `[[shots]]` in listing.toml:
///
/// ```toml
/// [[shots]]
/// after_ms = 2500          # how long after the app first shows
/// [[shots]]
/// screen = "desktop"
/// step = [{ click = "Add" }, { type = "Milk" }]   # krate-check.toml's steps
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShotPlan {
    /// `phone` (the default) or `desktop`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
    /// Milliseconds after the app first shows, before the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_ms: Option<u64>,
    /// Steps that put the app where the picture is, done first: the same
    /// steps krate-check.toml takes (`click`, `type`, `key` ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub step: Vec<serde_json::Value>,
}

impl ShotPlan {
    /// Whether this picture is a phone's.
    pub fn phone(&self) -> bool {
        self.screen.as_deref() != Some("desktop")
    }
}

fn one() -> u32 {
    1
}

/// An empty declaration is still this format: a hand-made app with no
/// listing.toml goes up as "unanswered", never as "a newer format".
impl Default for Listing {
    fn default() -> Self {
        Listing {
            v: one(),
            age: Age::default(),
            category: None,
            summary: None,
            data: Vec::new(),
            shots: Vec::new(),
        }
    }
}

impl Listing {
    /// The age rating the four answers give, or `None` while any is
    /// unanswered. The hub computes the same from the same answers.
    pub fn rating(&self) -> Option<&'static str> {
        let screen = screen();
        if screen
            .questions
            .iter()
            .any(|q| self.answer(&q.key).is_none())
        {
            return None;
        }
        Some(
            screen
                .ratings
                .iter()
                .find(|(key, _)| self.answer(key) == Some(true))
                .map_or(screen.rating_none.as_str(), |(_, age)| age.as_str()),
        )
    }

    /// One of the four answers, by the screen's key.
    pub fn answer(&self, key: &str) -> Option<bool> {
        match key {
            "scary" => self.age.scary,
            "adult" => self.age.adult,
            "strangers" => self.age.strangers,
            "money" => self.age.money,
            _ => None,
        }
    }

    /// Set one of the four answers, by the screen's key.
    pub fn set_answer(&mut self, key: &str, yes: bool) {
        match key {
            "scary" => self.age.scary = Some(yes),
            "adult" => self.age.adult = Some(yes),
            "strangers" => self.age.strangers = Some(yes),
            "money" => self.age.money = Some(yes),
            _ => {}
        }
    }

    /// What is still for the maker to answer, in the screen's own words.
    pub fn unanswered(&self) -> Vec<String> {
        let screen = screen();
        let mut left: Vec<String> = screen
            .questions
            .iter()
            .filter(|q| self.answer(&q.key).is_none())
            .map(|q| q.words.to_lowercase())
            .collect();
        if self.category.is_none() {
            left.push(screen.category.title.to_lowercase());
        }
        if self.summary.as_deref().is_none_or(|s| s.trim().is_empty()) {
            left.push(screen.summary.words.to_lowercase());
        }
        left
    }

    /// Fill what an app's own permissions answer, keeping every answer
    /// already given: an app that talks to others online is for people who
    /// may meet strangers, and each permission's reason is a data-use line.
    pub fn prefilled(mut self, manifest: &krate_manifest::Manifest) -> Self {
        let caps: Vec<&str> = manifest
            .capabilities
            .iter()
            .map(|c| c.cap.as_str())
            .collect();
        // Krate's rooms live on the hub: an app that connects there plays
        // or talks with other people, and so does one that records and goes
        // online.
        let rooms = caps
            .iter()
            .any(|c| c.starts_with("net.connect:hub.krate.tech"));
        let voice = caps.iter().any(|c| c.starts_with("audio.capture"))
            && caps.iter().any(|c| c.starts_with("net."));
        let online_with_others = rooms || voice;
        if self.age.strangers.is_none() && online_with_others {
            self.age.strangers = Some(true);
        }
        // Taking real money needs the internet: an app that asks for no
        // network at all cannot charge anyone.
        if self.age.money.is_none() && !caps.iter().any(|c| c.starts_with("net.")) {
            self.age.money = Some(false);
        }
        if self.data.is_empty() {
            for c in &manifest.capabilities {
                if let Some(line) = data_line(&c.cap, &c.rationale) {
                    if !self.data.contains(&line) && self.data.len() < DATA_LINES_MAX {
                        self.data.push(line);
                    }
                }
            }
        }
        self
    }

    /// The rules every reader holds a listing to.
    pub fn check(&self) -> Result<(), String> {
        if self.v != 1 {
            return Err("is a format this Krate does not read".into());
        }
        if let Some(category) = &self.category {
            if !CATEGORIES.contains(&category.as_str()) {
                return Err(format!(
                    "names the category {category:?}; it is one of {}",
                    CATEGORIES.join(", ")
                ));
            }
        }
        if let Some(summary) = &self.summary {
            if summary.chars().count() > SUMMARY_MAX {
                return Err(format!(
                    "has a one-line description over {SUMMARY_MAX} characters"
                ));
            }
        }
        if self.data.len() > DATA_LINES_MAX {
            return Err(format!("has more than {DATA_LINES_MAX} data-use lines"));
        }
        if self.data.iter().any(|l| l.chars().count() > DATA_LINE_MAX) {
            return Err(format!(
                "has a data-use line over {DATA_LINE_MAX} characters"
            ));
        }
        if self.shots.len() > SHOTS_MAX {
            return Err(format!("asks for more than {SHOTS_MAX} pictures"));
        }
        if let Some(bad) = self
            .shots
            .iter()
            .filter_map(|s| s.screen.as_deref())
            .find(|s| *s != "phone" && *s != "desktop")
        {
            return Err(format!(
                "names the picture screen {bad:?}; it is phone or desktop"
            ));
        }
        Ok(())
    }
}

/// The line the screen's table gives a capability: `Some(None)` for one
/// that touches no data, `None` for one the table does not know.
pub fn data_words(cap: &str) -> Option<Option<&'static str>> {
    screen()
        .data
        .iter()
        .filter(|(key, _)| {
            cap == key
                || (key.ends_with('.') && cap.starts_with(key.as_str()))
                || cap
                    .strip_prefix(key.as_str())
                    .is_some_and(|rest| rest.starts_with(':'))
        })
        .max_by_key(|(key, _)| key.len())
        .map(|(_, line)| line.as_deref())
}

/// One data-use line for a permission, in the screen's words with the
/// app's own reason after it, or `None` for one that touches no data. A
/// capability the table does not know yet still gets a line, "Uses <it>".
fn data_line(cap: &str, rationale: &str) -> Option<String> {
    let what = match data_words(cap) {
        Some(line) => line?.to_string(),
        None => screen()
            .data_fallback
            .replace("{capability}", cap.split(':').next().unwrap_or(cap)),
    };
    let why = rationale.trim().trim_end_matches('.');
    let line = if why.is_empty() {
        what
    } else {
        let mut chars = why.chars();
        let first = chars.next().map(|c| c.to_lowercase().collect::<String>());
        format!("{what}: {}{}", first.unwrap_or_default(), chars.as_str())
    };
    Some(line.chars().take(DATA_LINE_MAX).collect())
}

/// Read a listing strictly, as every reader does.
pub fn parse_listing(bytes: &[u8]) -> Result<Listing, String> {
    let listing: Listing =
        serde_json::from_slice(bytes).map_err(|_| "is not readable".to_string())?;
    listing.check()?;
    Ok(listing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(caps: &[(&str, &str)]) -> krate_manifest::Manifest {
        let mut text = String::from(
            "[app]\nid = \"dev.krate.t\"\nname = \"T\"\nversion = \"0.1.0\"\nentry = \"code.wasm\"\nworld = \"krate:app/gui@0.2.0\"\n",
        );
        for (cap, why) in caps {
            text.push_str(&format!(
                "[[capabilities]]\ncap = \"{cap}\"\nrationale = \"{why}\"\nrequired = false\n"
            ));
        }
        krate_manifest::Manifest::parse(&text).expect("test manifest")
    }

    #[test]
    fn four_answers_set_one_rating_and_a_missing_one_sets_none() {
        let mut l = Listing::default();
        assert_eq!(l.v, 1, "a blank declaration is this format");
        assert_eq!(l.rating(), None);
        l.age = Age {
            scary: Some(false),
            adult: Some(false),
            strangers: Some(false),
            money: Some(false),
        };
        assert_eq!(l.rating(), Some("4+"));
        l.age.scary = Some(true);
        assert_eq!(l.rating(), Some("9+"));
        // Hush: scary, and it talks to people you may not know.
        l.age.strangers = Some(true);
        assert_eq!(l.rating(), Some("13+"));
        l.age.adult = Some(true);
        assert_eq!(l.rating(), Some("16+"));
        l.age.money = Some(true);
        assert_eq!(l.rating(), Some("18+"));
        l.age.adult = None;
        assert_eq!(l.rating(), None);
    }

    #[test]
    fn a_hand_made_app_is_prefilled_from_what_it_asks_and_the_rest_stays_blank() {
        let m = manifest(&[
            (
                "net.connect:hub.krate.tech:443",
                "Play with friends by a code",
            ),
            ("audio.capture", "Talk to the others in the house"),
            ("ui.window:create", "A window"),
        ]);
        let l = Listing::default().prefilled(&m);
        assert_eq!(l.age.strangers, Some(true));
        assert_eq!(l.age.scary, None, "nothing in the permissions says scary");
        assert_eq!(l.age.money, None, "an app online could take money");
        assert_eq!(
            l.data,
            vec![
                "Sends data over the internet: play with friends by a code".to_string(),
                "Uses the microphone: talk to the others in the house".to_string(),
            ]
        );
        let left = l.unanswered();
        assert!(left.iter().any(|w| w == "scary or violent"));
        assert!(left.iter().any(|w| w == "category"));
        assert!(!left.iter().any(|w| w == "chat with strangers"));
    }

    #[test]
    fn an_app_with_no_network_cannot_take_real_money() {
        let m = manifest(&[("store.kv", "Keep your habits")]);
        let l = Listing::default().prefilled(&m);
        assert_eq!(l.age.money, Some(false));
        let given = Listing {
            age: Age {
                money: Some(true),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(
            given.prefilled(&m).age.money,
            Some(true),
            "an answer is kept"
        );
    }

    #[test]
    fn a_listing_can_name_its_store_pictures() {
        // As the bundle carries listing.toml: JSON.
        let text = r#"{"category":"tools","shots":[{"after_ms":2500},
            {"screen":"desktop","step":[{"click":"Add"}]}]}"#;
        let l: Listing = serde_json::from_str(text).expect("a listing with shots");
        assert_eq!(l.shots.len(), 2);
        assert!(l.shots[0].phone());
        assert_eq!(l.shots[0].after_ms, Some(2500));
        assert!(!l.shots[1].phone());
        assert_eq!(l.shots[1].step.len(), 1);
        assert!(l.check().is_ok());
        let wrong = Listing {
            shots: vec![ShotPlan {
                screen: Some("watch".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(wrong.check().unwrap_err().contains("phone or desktop"));
        // A listing with none says nothing about pictures.
        assert!(!serde_json::to_string(&Listing::default())
            .unwrap()
            .contains("shots"));
    }

    #[test]
    fn the_ais_answers_are_kept_over_the_prefill() {
        let m = manifest(&[("net.connect:hub.krate.tech:443", "Rooms")]);
        let given = Listing {
            v: 1,
            age: Age {
                strangers: Some(false),
                ..Default::default()
            },
            data: vec!["Sends your moves to the room".into()],
            ..Default::default()
        };
        let l = given.prefilled(&m);
        assert_eq!(l.age.strangers, Some(false));
        assert_eq!(l.data, vec!["Sends your moves to the room".to_string()]);
    }

    #[test]
    fn every_capability_krate_knows_has_a_line_or_says_it_touches_no_data() {
        for spec in krate_manifest::supported_capability_specs() {
            let cap = spec.name();
            assert!(
                data_words(&cap).is_some(),
                "{cap} is not in publish-screen.json's data table: give it a line, or null"
            );
        }
        // And one no table knows yet still reads as something.
        assert_eq!(
            data_line("teleport.self", ""),
            Some("Uses teleport.self".to_string())
        );
        assert_eq!(
            data_line("ui.dialog:file-open", ""),
            Some("Opens or saves the files you pick".into())
        );
        assert_eq!(data_line("ui.dialog:message", ""), None);
        assert_eq!(
            data_line("device.printer", "Print labels"),
            Some("Prints on your printers: print labels".into())
        );
        assert_eq!(data_line("ui.window:create", "A window"), None);
    }

    #[test]
    fn the_screen_agrees_with_the_rules() {
        let screen = screen();
        let shelves: Vec<&str> = screen
            .categories
            .iter()
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(shelves, CATEGORIES, "one list of shelves");
        let keys: Vec<&str> = screen.questions.iter().map(|q| q.key.as_str()).collect();
        assert_eq!(keys, ["scary", "adult", "strangers", "money"]);
        for q in &screen.questions {
            assert!(!q.hint.is_empty(), "{} has a hint", q.key);
        }
    }

    /// Studio's interface (desktop and web) reads its own copy of the
    /// screen, beside its files. `KRATE_BLESS=1` writes it.
    #[test]
    fn studios_copy_of_the_screen_is_this_one() {
        let copy = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../studio/ui/publish-screen.json");
        if std::env::var_os("KRATE_BLESS").is_some() {
            std::fs::write(&copy, SCREEN_JSON).expect("write studio/ui/publish-screen.json");
        }
        let got = std::fs::read_to_string(&copy).unwrap_or_default();
        assert!(
            got == SCREEN_JSON,
            "studio/ui/publish-screen.json is not crates/bundle/src/publish-screen.json: \
             KRATE_BLESS=1 cargo test -p krate-bundle studios_copy"
        );
    }

    #[test]
    fn a_listing_is_read_strictly() {
        assert!(parse_listing(br#"{"v":1,"category":"games","summary":"A house"}"#).is_ok());
        assert!(parse_listing(br#"{"v":2}"#).is_err());
        assert!(parse_listing(br#"{"v":1,"category":"casino"}"#).is_err());
        assert!(parse_listing(br#"{"v":1,"surprise":true}"#).is_err());
        let long = format!(r#"{{"v":1,"summary":"{}"}}"#, "x".repeat(SUMMARY_MAX + 1));
        assert!(parse_listing(long.as_bytes()).is_err());
    }
}
