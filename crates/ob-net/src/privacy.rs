//! What other players can see of you online (#746): the one text, shown before a player's first host or join and
//! printed in docs/playing/online.md under "What others can see" (a test keeps the two the same), and the short hint
//! next to the launcher's Online switch.
//!
//! Nothing here touches the network or the disk except [`seen_in`] and [`mark_seen_in`], which keep the "seen" mark of
//! one profile in a small file of Overbright's own beside the profiles' folder, never inside it: the native save file
//! is not changed (the same place and rule as the save sidecar, docs/modding/asset-format/layering.md §8).

use std::path::{Path, PathBuf};

/// The first-use notice, word for word as the online guide prints it under "What others can see".
pub const WHAT_OTHERS_CAN_SEE: &str = "Your player name, your car and your IP address are visible to the host and to anyone in the same lobby. \
A server or rendezvous host also sees your address. The Overbright project runs no server.";

/// The launcher's hint next to the Online switch.
pub const HINT: &str = "Other players in your game see your name, your car and your IP address (the online guide's \"What others can see\").";

/// The marker file of `profile` in `root` (the name made safe as a file name, as the save sidecar does).
pub fn path_in(root: &Path, profile: &str) -> PathBuf {
    let safe: String = profile.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' }).collect();
    root.join(format!("{}.online-notice", safe.to_lowercase()))
}

/// The notice was shown to `profile` before (its marker file exists).
pub fn seen_in(root: &Path, profile: &str) -> bool {
    path_in(root, profile).is_file()
}

/// Records that `profile` has seen the notice.
pub fn mark_seen_in(root: &Path, profile: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(root)?;
    std::fs::write(path_in(root, profile), "seen\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guide's section "What others can see" holds the notice's text, whole, as one paragraph.
    #[test]
    fn the_guide_prints_the_notice_text_under_what_others_can_see() {
        let guide = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/playing/online.md")).unwrap();
        let section = guide.split("\n## What others can see\n").nth(1).expect("the guide has a section \"What others can see\"");
        let section = section.split("\n## ").next().unwrap();
        let paragraphs: Vec<String> = section.split("\n\n").map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
        let want = WHAT_OTHERS_CAN_SEE.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(paragraphs.contains(&want), "the section must hold this paragraph: {want}");
    }

    #[test]
    fn the_mark_is_kept_per_profile_and_only_when_asked() {
        let d = std::env::temp_dir().join(format!("ob-privacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(!seen_in(&d, "ANN") && !d.exists(), "reading writes nothing");
        mark_seen_in(&d, "ANN").unwrap();
        assert!(seen_in(&d, "ANN") && !seen_in(&d, "BOB"));
        assert!(seen_in(&d, "ann"), "the file name is the lower-cased one, as the sidecar's");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_hostile_profile_name_stays_inside_the_folder() {
        let p = path_in(Path::new("/r"), "../../x/y");
        assert_eq!(p.parent(), Some(Path::new("/r")));
    }
}
