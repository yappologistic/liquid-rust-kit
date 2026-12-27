//! Where windows were when the app was last used, and where it keeps its files.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::{Rect, Size};

/// The place of a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// In pixels of the whole desktop. `None` where the system does not tell.
    pub at: Option<(i32, i32)>,
    /// In logical pixels, before it was maximised.
    pub size: Size,
    pub maximized: bool,
}
impl Place {
    /// Whether enough of the top of the window is on one of the screens to move it.
    pub fn is_in_reach(&self, scale: f32, mut screens: impl Iterator<Item = Rect>) -> bool {
        let Some((x, y)) = self.at else { return false };
        let bar = Rect::new(x as f32, y as f32, self.size.w * scale, 40.0 * scale);
        screens.any(|s| {
            let seen = bar.intersect(&s);
            seen.w >= 100.0 * scale && seen.h >= 20.0 * scale
        })
    }
}

/// The places of all windows by their names, in a file.
pub(crate) struct Places {
    file: PathBuf,
    known: BTreeMap<String, Place>,
}
impl Places {
    /// A file that is missing or damaged is as good as an empty one.
    pub fn read(file: PathBuf) -> Self {
        let known = load(&file);
        Places { file, known }
    }
    pub fn get(&self, name: &str) -> Option<Place> {
        self.known.get(name).copied()
    }
    pub fn set(&mut self, name: &str, p: Place) {
        if self.known.insert(name.to_owned(), p) == Some(p) {
            return;
        }
        // The app may run twice, and the other one has windows too.
        let mut all = load(&self.file);
        all.insert(name.to_owned(), p);
        let text: String = all.iter().map(|(name, p)| write(name, p) + "\n").collect();
        if let Err(e) = replace(&self.file, &text) {
            log::warn!("could not remember where windows are in {}: {e}", self.file.display());
        }
    }
}

fn load(file: &Path) -> BTreeMap<String, Place> {
    std::fs::read_to_string(file).unwrap_or_default().lines().filter_map(parse).collect()
}
/// Writes a file so that it has either the old or the new text, whatever happens meanwhile.
fn replace(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut new = file.as_os_str().to_owned();
    new.push(format!(".{}", std::process::id()));
    let written = std::fs::File::create(&new).and_then(|mut f| {
        f.write_all(text.as_bytes())?;
        f.sync_all()
    });
    let done = written.and_then(|_| std::fs::rename(&new, file));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

/// One line: position, size, whether it was maximised, and the name, which may have spaces.
fn write(name: &str, p: &Place) -> String {
    let (x, y) = p.at.map_or(("-".into(), "-".into()), |(x, y)| (x.to_string(), y.to_string()));
    format!("{x} {y} {} {} {} {name}", p.size.w, p.size.h, p.maximized)
}
fn parse(line: &str) -> Option<(String, Place)> {
    let mut parts = line.splitn(6, ' ');
    let mut next = || parts.next();
    let at = next()?.parse().ok().zip(next()?.parse().ok());
    let mut side = || next()?.parse().ok().filter(|v| (1.0..100_000.0).contains(v));
    let size = Size::new(side()?, side()?);
    let maximized = next()?.parse().ok()?;
    Some((next()?.to_owned(), Place { at, size, maximized }))
}

/// A folder of its own for the app with this [`id`](crate::App::id), for what it keeps between
/// two runs. It is made if there is none yet.
///
/// That is `~/.local/share/ID` on Linux, `~/Library/Application Support/ID` on macOS and
/// `%APPDATA%\ID` on Windows.
///
/// ```no_run
/// # use liquid_rust::*;
/// let file = data_folder("org.example.Notes").join("notes.txt");
/// let notes = std::fs::read_to_string(file).unwrap_or_default();
/// ```
pub fn data_folder(id: &str) -> PathBuf {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let home = || var("HOME").unwrap_or_else(std::env::temp_dir);
    let all = if cfg!(windows) {
        var("APPDATA").unwrap_or_else(std::env::temp_dir)
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))
    };
    let own = all.join(id);
    if let Err(e) = std::fs::create_dir_all(&own) {
        log::warn!("could not make the folder {}: {e}", own.display());
    }
    own
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;

    #[test]
    fn places_survive_being_written_down() {
        let file = std::env::temp_dir().join(format!("liquid-places-{}", std::process::id())).join("windows");
        let main = Place { at: Some((-20, 35)), size: Size::new(960.0, 640.5), maximized: true };
        let other = Place { at: None, size: Size::new(420.0, 300.0), maximized: false };
        let mut places = Places::read(file.clone());
        assert_eq!(places.get(""), None);
        places.set("", main);
        places.set("photo viewer", other);
        let again = Places::read(file.clone());
        assert_eq!((again.get(""), again.get("photo viewer")), (Some(main), Some(other)));
        std::fs::write(&file, "nonsense\n1 2 NaN 4 true x\n5 6 700 500 false good\n").unwrap();
        let damaged = Places::read(file.clone());
        assert_eq!(damaged.known.keys().collect::<Vec<_>>(), ["good"]);
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    #[test]
    fn two_instances_and_failures_do_not_harm_the_file() {
        let folder = std::env::temp_dir().join(format!("liquid-places-two-{}", std::process::id()));
        let file = folder.join("windows");
        let place = |w| Place { at: Some((0, 0)), size: Size::new(w, 300.0), maximized: false };
        let (mut one, mut two) = (Places::read(file.clone()), Places::read(file.clone()));
        one.set("a", place(400.0));
        two.set("b", place(500.0));
        let both = Places::read(file.clone());
        assert_eq!((both.get("a"), both.get("b")), (Some(place(400.0)), Some(place(500.0))));
        let files = || std::fs::read_dir(&folder).unwrap().count();
        assert_eq!(files(), 1, "nothing else is left behind");
        // A folder in place of the file cannot be written.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        one.set("a", place(600.0));
        assert_eq!((files(), one.get("a")), (1, Some(place(600.0))));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_window_on_a_screen_that_is_gone_is_out_of_reach() {
        let place = |x, y| Place { at: Some((x, y)), size: Size::new(800.0, 600.0), maximized: false };
        let screens = || [rect(0.0, 0.0, 1920.0, 1080.0), rect(1920.0, 0.0, 1920.0, 1080.0)].into_iter();
        assert!(place(2000, 100).is_in_reach(1.0, screens()));
        assert!(!place(2000, 100).is_in_reach(1.0, screens().take(1)));
        assert!(place(-600, 0).is_in_reach(1.0, screens()));
        assert!(!place(-750, 0).is_in_reach(1.0, screens()));
        assert!(!place(100, 1070).is_in_reach(1.0, screens()));
    }
}
