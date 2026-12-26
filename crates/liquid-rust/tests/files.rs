//! Opening and saving files with the dialogs of the system.

use std::path::{Path, PathBuf};

use liquid_rust::*;

#[path = "../examples/notes.rs"]
#[allow(dead_code)]
mod notes;
use notes::Notes;

/// A folder that is gone at the end of a test.
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let f = std::env::temp_dir().join(format!("liquid-files-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&f).unwrap();
        Folder(f)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn notes() -> Harness<Notes> {
    let mut h = Harness::with_size(Notes::default(), 860.0, 560.0, notes::view);
    h.settle();
    h
}

#[test]
fn a_note_is_opened_from_a_file() {
    let folder = Folder::new("open");
    let file = folder.0.join("Soup.md");
    std::fs::write(&file, "Water\nLeek").unwrap();
    let mut h = notes();
    h.shortcut("cmd+o");
    let dialog = FileDialog { kind: FileDialogKind::File, ..FileDialog::new().filter("Text", ["txt", "md"]) };
    assert_eq!(h.file_dialog(), Some(&dialog));
    h.choose_files([&file]);
    assert_eq!(h.file_dialog(), None);
    assert_eq!(h.state.notes[h.state.open].title, "Soup");
    assert_eq!(h.get("Note").value.as_deref(), Some("Water\nLeek"));
}

#[test]
fn a_note_is_saved_with_its_title_as_the_name() {
    let folder = Folder::new("save");
    let mut h = notes();
    h.click_label("Save as a file");
    let dialog = h.file_dialog().unwrap();
    assert_eq!((dialog.kind, dialog.name.as_str()), (FileDialogKind::Save, "Weekend in the mountains.txt"));
    let file = folder.0.join("weekend.txt");
    h.choose_files([&file]);
    assert_eq!(std::fs::read_to_string(file).unwrap(), h.state.notes[0].body);
    assert_eq!(h.state.problem, None);
}

#[test]
fn what_went_wrong_with_a_file_is_said() {
    let mut h = notes();
    h.click_label("Open a file");
    h.choose_files(["/nowhere/at all.txt"]);
    h.settle();
    assert_eq!(h.state.notes.len(), 3);
    h.screenshot("files-problem");
    h.click_label("OK");
    h.settle();
    assert!(!h.exists("This did not work"));
}

#[derive(Default)]
struct Asker {
    files: Vec<PathBuf>,
    answers: u32,
}
fn answered(app: &mut Asker, files: Vec<PathBuf>, _: &mut Cx) {
    app.files = files;
    app.answers += 1;
}
fn asker(_: &Asker, _: &ViewCx) -> El<Asker> {
    let one = |app: &mut Asker, file, cx: &mut Cx| answered(app, vec![file], cx);
    column((
        button("Files").on_press(|_, cx| cx.pick_files(FileDialog::new(), answered)),
        button("Folder").on_press(move |_, cx| cx.pick_folder(FileDialog::new().title("Where?"), one)),
    ))
    .el()
}

#[test]
fn several_files_and_folders_are_chosen() {
    let mut h = Harness::new(Asker::default(), asker);
    h.click_label("Files");
    assert_eq!(h.file_dialog().unwrap().kind, FileDialogKind::Files);
    h.choose_files(["a", "b"]);
    assert_eq!(h.state.files, [Path::new("a"), Path::new("b")]);
    h.click_label("Folder");
    let dialog = h.file_dialog().unwrap();
    assert_eq!((dialog.kind, dialog.title.as_str()), (FileDialogKind::Folder, "Where?"));
    h.choose_files(["c"]);
    assert_eq!(h.state.files, [Path::new("c")]);
    assert_eq!(h.state.answers, 2);
}

#[test]
fn who_cancels_is_not_bothered_and_can_ask_again() {
    let mut h = Harness::new(Asker::default(), asker);
    h.click_label("Files");
    h.choose_files::<&str>([]);
    assert_eq!((h.state.answers, h.file_dialog()), (0, None));
    h.click_label("Folder");
    assert!(h.file_dialog().is_some());
}

/// Whoever clicks twice wants one dialog.
#[test]
fn one_dialog_is_open_at_a_time() {
    let mut h = Harness::new(Asker::default(), asker);
    h.click_label("Folder");
    h.click_label("Files");
    assert_eq!(h.file_dialog().unwrap().kind, FileDialogKind::Folder);
    h.choose_files(["c"]);
    assert_eq!(h.file_dialog(), None);
}

#[test]
fn links_and_files_are_handed_to_other_apps() {
    let mut h = Harness::new((), |_: &(), _: &ViewCx| text("Nothing"));
    h.with_cx(|_, cx| {
        cx.open_url("https://example.com");
        cx.open_url("calc.exe");
        cx.open_url("file:///etc/passwd");
        cx.reveal_file("notes.txt");
    });
    h.frame();
    let opened = Command::OpenUrl("https://example.com".into());
    assert_eq!(h.commands, [opened, Command::RevealFile("notes.txt".into())]);
}

/// Titles are written by people, who do not think of files.
#[test]
fn a_suggested_name_is_one_that_files_can_have() {
    assert_eq!(FileDialog::new().name("Sales 1/2: \"north\"\n.txt").name, "Sales 1-2- -north--.txt");
}
