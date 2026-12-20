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
        }
    }
}

impl Listing {
    /// The age rating the four answers give, or `None` while any is
    /// unanswered. The hub computes the same from the same answers.
    pub fn rating(&self) -> Option<&'static str> {
        let a = &self.age;
        let (scary, adult, strangers, money) = (a.scary?, a.adult?, a.strangers?, a.money?);
        Some(if money {
            "18+"
        } else if adult {
            "16+"
        } else if strangers {
            "13+"
        } else if scary {
            "9+"
        } else {
            "4+"
        })
    }

    /// What is still for the maker to answer, in the screen's own words.
    pub fn unanswered(&self) -> Vec<&'static str> {
        let a = &self.age;
        let mut left = Vec::new();
        for (answer, words) in [
            (a.scary, "scary or violent"),
            (a.adult, "adult themes"),
            (a.strangers, "chat with strangers"),
            (a.money, "real-money spending"),
        ] {
            if answer.is_none() {
                left.push(words);
            }
        }
        if self.category.is_none() {
            left.push("category");
        }
        if self.summary.as_deref().is_none_or(|s| s.trim().is_empty()) {
            left.push("one line about it");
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
            self.data = manifest
                .capabilities
                .iter()
                .filter_map(|c| data_line(&c.cap, &c.rationale))
                .take(DATA_LINES_MAX)
                .collect();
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
        Ok(())
    }
}

/// One data-use line for a permission that touches a person's data, in the
/// permission sheet's words, or `None` for one that does not.
fn data_line(cap: &str, rationale: &str) -> Option<String> {
    let what = [
        ("audio.capture", "Uses the microphone"),
        ("camera", "Uses the camera"),
        ("location", "Uses your location"),
        ("contacts", "Reads your contacts"),
        ("photos", "Uses your photos"),
        ("net.", "Sends data over the internet"),
        ("store.shared", "Shares data with the people you invite"),
        ("store.", "Keeps data on this device"),
        ("fs.", "Keeps data on this device"),
        ("ui.clipboard", "Uses the clipboard"),
    ]
    .iter()
    .find(|(prefix, _)| cap.starts_with(prefix))
    .map(|(_, words)| *words)?;
    let why = rationale.trim().trim_end_matches('.');
    let line = if why.is_empty() {
        what.to_string()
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
        assert!(l.unanswered().contains(&"scary or violent"));
        assert!(l.unanswered().contains(&"category"));
        assert!(!l.unanswered().contains(&"chat with strangers"));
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
    fn a_listing_is_read_strictly() {
        assert!(parse_listing(br#"{"v":1,"category":"games","summary":"A house"}"#).is_ok());
        assert!(parse_listing(br#"{"v":2}"#).is_err());
        assert!(parse_listing(br#"{"v":1,"category":"casino"}"#).is_err());
        assert!(parse_listing(br#"{"v":1,"surprise":true}"#).is_err());
        let long = format!(r#"{{"v":1,"summary":"{}"}}"#, "x".repeat(SUMMARY_MAX + 1));
        assert!(parse_listing(long.as_bytes()).is_err());
    }
}
