//! Krate's home on Android (IC-1014): the Player's own screens -- Home,
//! the Store, the Library and the Account -- drawn by the activity's
//! Home.java as Android views in a window over the native surface, so they
//! scroll, page sideways, follow the back gesture and open the browser for
//! signing in as any Android app does.
//!
//! The player owns the library and every running app: it shows the home
//! with what the library holds (JSON), waits for the person's choice --
//! one of the `home:` lines Krate's home always answered -- while Android's
//! lifecycle keeps being answered, and hides the home when an app opens.

#[cfg(target_os = "android")]
mod real {
    use crate::java::{string, with_activity};
    use jni::objects::JValue;
    use std::time::Duration;

    /// Put the home up, or refresh it, with `state`. False when the
    /// activity could not be asked.
    pub fn show(state: &str) -> bool {
        with_activity("showing Krate's home", |env, activity| {
            let state = env.new_string(state)?;
            env.call_method(
                activity,
                "krateHomeShow",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&state)],
            )?;
            Ok(())
        })
        .is_some()
    }

    /// The person's next choice on the home: a `home:` line. Android's
    /// lifecycle is answered all the while; None only if the activity can
    /// no longer be asked.
    pub fn answer() -> Option<String> {
        loop {
            let said = with_activity("asking Krate's home", |env, activity| {
                let line = env
                    .call_method(activity, "krateHomeAnswer", "()Ljava/lang/String;", &[])?
                    .l()?;
                string(env, line)
            })?;
            if let Some(line) = said.filter(|line| !line.is_empty()) {
                return Some(line);
            }
            crate::winit_native::keep_alive_between_apps();
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    /// Take the home down: an app, the permission sheet or one of Krate's
    /// native screens is about to show on the surface under it.
    pub fn hide() {
        with_activity("hiding Krate's home", |env, activity| {
            env.call_method(activity, "krateHomeHide", "()V", &[])?;
            Ok(())
        });
    }

    /// Whether the home is up now.
    pub fn showing() -> bool {
        with_activity("asking whether Krate's home shows", |env, activity| {
            env.call_method(activity, "krateHomeShowing", "()Z", &[])?
                .z()
        })
        .unwrap_or(false)
    }

    /// Wait for the answer to one of Krate's own screens (Ask.java),
    /// answering Android's lifecycle meanwhile. None only if the activity
    /// can no longer be asked.
    fn ask_answer() -> Option<String> {
        loop {
            let said = with_activity("waiting on Krate's screen", |env, activity| {
                let line = env
                    .call_method(activity, "krateAskAnswer", "()Ljava/lang/String;", &[])?
                    .l()?;
                string(env, line)
            })?;
            if let Some(line) = said.filter(|line| !line.is_empty()) {
                return Some(line);
            }
            crate::winit_native::keep_alive_between_apps();
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    /// The permission sheet before an app runs (Ask.java), as the iPhone
    /// Player's: `json` is {name, hash, rows: [{cap, plain, rationale,
    /// here}]}. The answer is `open:<cap>,<cap>...` or `cancel`; None when
    /// the activity could not be asked.
    pub fn consent(json: &str) -> Option<String> {
        with_activity("asking before an app opens", |env, activity| {
            let json = env.new_string(json)?;
            env.call_method(
                activity,
                "krateAskConsent",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&json)],
            )?;
            Ok(())
        })?;
        ask_answer()
    }

    /// A notice on Krate's own card when the home is not up, until OK.
    /// False when the activity could not be asked.
    pub fn card(title: &str, words: &str) -> bool {
        let asked = with_activity("a notice on Krate's card", |env, activity| {
            let title = env.new_string(title)?;
            let words = env.new_string(words)?;
            env.call_method(
                activity,
                "krateAskNotice",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&title), JValue::Object(&words)],
            )?;
            Ok(())
        });
        asked.is_some() && ask_answer().is_some()
    }

    /// What a command-line program printed (`json`: {name, ended, lines}),
    /// until Close. False when the activity could not be asked.
    pub fn output(json: &str) -> bool {
        let asked = with_activity("showing what a program printed", |env, activity| {
            let json = env.new_string(json)?;
            env.call_method(
                activity,
                "krateAskOutput",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&json)],
            )?;
            Ok(())
        });
        asked.is_some() && ask_answer().is_some()
    }

    /// Say something over the home and wait for OK. False when the home is
    /// not up, so the caller says it on Krate's native card instead.
    pub fn notice(title: &str, words: &str) -> bool {
        if !showing() {
            return false;
        }
        let asked = with_activity("a notice over Krate's home", |env, activity| {
            let title = env.new_string(title)?;
            let words = env.new_string(words)?;
            env.call_method(
                activity,
                "krateHomeNotice",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&title), JValue::Object(&words)],
            )?;
            Ok(())
        });
        if asked.is_none() {
            return false;
        }
        loop {
            let answered = with_activity("waiting on a notice", |env, activity| {
                env.call_method(activity, "krateHomeNoticeAnswer", "()I", &[])?
                    .i()
            });
            match answered {
                Some(-1) => {
                    crate::winit_native::keep_alive_between_apps();
                    std::thread::sleep(Duration::from_millis(16));
                }
                _ => return true,
            }
        }
    }
}

#[cfg(target_os = "android")]
pub use real::*;

/// No Krate home off Android: the player there has its own.
#[cfg(not(target_os = "android"))]
pub fn show(_state: &str) -> bool {
    false
}

#[cfg(not(target_os = "android"))]
pub fn answer() -> Option<String> {
    None
}

#[cfg(not(target_os = "android"))]
pub fn hide() {}

#[cfg(not(target_os = "android"))]
pub fn showing() -> bool {
    false
}

#[cfg(not(target_os = "android"))]
pub fn notice(_title: &str, _words: &str) -> bool {
    false
}

#[cfg(not(target_os = "android"))]
pub fn consent(_json: &str) -> Option<String> {
    None
}

#[cfg(not(target_os = "android"))]
pub fn card(_title: &str, _words: &str) -> bool {
    false
}

#[cfg(not(target_os = "android"))]
pub fn output(_json: &str) -> bool {
    false
}
