//! Asks the user for files, with the dialogs of the system.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use winit::window::Window;

use crate::core::Cx;

/// What a dialog of the system for files offers. Pass it to [`Cx::pick_file`],
/// [`Cx::pick_files`], [`Cx::pick_folder`] or [`Cx::save_file`].
///
/// ```
/// use liquid_rust::FileDialog;
///
/// let pictures = FileDialog::new().filter("Pictures", ["png", "jpg"]).folder("/home/ada/Pictures");
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[must_use = "a dialog does nothing until it is passed to `Cx::pick_file` or the like"]
pub struct FileDialog {
    /// What is asked for.
    pub kind: FileDialogKind,
    /// The words at the top of the dialog. The system finds its own if this is empty.
    pub title: String,
    /// Names of types of files, with the endings that belong to them.
    pub filters: Vec<(String, Vec<String>)>,
    /// Where to begin. Otherwise, this is where the user was last.
    pub folder: Option<PathBuf>,
    /// The name to begin with, for a file to save.
    pub name: String,
}
/// What a [`FileDialog`] asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileDialogKind {
    /// One file to open.
    #[default]
    File,
    /// One file or several to open.
    Files,
    /// A folder.
    Folder,
    /// Where to save a file.
    Save,
}
impl FileDialog {
    /// A dialog that shows all files.
    pub fn new() -> Self {
        Self::default()
    }
    /// The words at the top of the dialog, such as "Choose a picture".
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = t.into();
        self
    }
    /// Shows only files with one of these endings, which are written without a dot. With several
    /// filters, the user chooses one of them, and the first one is on.
    ///
    /// When saving, macOS and Windows add the first ending to a name that has none.
    pub fn filter(mut self, name: impl Into<String>, endings: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.filters.push((name.into(), endings.into_iter().map(Into::into).collect()));
        self
    }
    /// Where to begin. Without this, it is where the user was last.
    pub fn folder(mut self, p: impl Into<PathBuf>) -> Self {
        self.folder = Some(p.into());
        self
    }
    /// The name that is suggested for a file to save. It can come from a title in the app, since
    /// a hyphen takes the place of what is not allowed in the names of files.
    pub fn name(mut self, n: impl Into<String>) -> Self {
        self.name = n.into().replace(|c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c), "-");
        self
    }
}

/// Gets what the user has chosen, or nothing if they changed their mind.
pub(crate) type Chosen = Box<dyn FnOnce(Vec<PathBuf>) + Send>;

/// The dialog of a window. There is one at a time.
#[derive(Default)]
pub(crate) struct Asking {
    /// What a callback has asked for, until the window shows it.
    pub next: Option<(FileDialog, Chosen)>,
    /// Shared with the answer, so the dialog is open while there are two.
    open: Arc<()>,
}

impl Cx<'_> {
    /// Lets the user choose a file to open, with the dialog of the system. The interface goes on
    /// meanwhile. `done` runs when a file was chosen, and never if the user cancels.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { text: String, error: Option<String> }
    /// fn open(_: &mut App, cx: &mut Cx) {
    ///     let dialog = FileDialog::new().filter("Text", ["txt", "md"]);
    ///     cx.pick_file(dialog, |_: &mut App, path, cx| {
    ///         cx.spawn(move || std::fs::read_to_string(path), |app: &mut App, read, _| match read {
    ///             Ok(text) => app.text = text,
    ///             Err(e) => app.error = Some(e.to_string()),
    ///         });
    ///     });
    /// }
    /// ```
    ///
    /// The dialog belongs to the window of the callback. While it is open, the window ignores
    /// requests for another one. On Linux it comes from the portal of the desktop, or else from
    /// `zenity`. A desktop with neither shows nothing, which the log mentions.
    ///
    /// In tests, [`Harness::file_dialog`](crate::Harness::file_dialog) shows what was asked for, and
    /// [`Harness::choose_files`](crate::Harness::choose_files) answers.
    ///
    /// # Panics
    ///
    /// If `S` is not the type of the app's state.
    #[track_caller]
    pub fn pick_file<S: 'static>(
        &mut self,
        d: FileDialog,
        done: impl FnOnce(&mut S, PathBuf, &mut Cx) + Send + 'static,
    ) {
        self.ask_for_one(FileDialogKind::File, d, done);
    }
    /// Lets the user choose one file or several, as [`Cx::pick_file`] does for one.
    ///
    /// # Panics
    ///
    /// If `S` is not the type of the app's state.
    #[track_caller]
    pub fn pick_files<S: 'static>(
        &mut self,
        d: FileDialog,
        done: impl FnOnce(&mut S, Vec<PathBuf>, &mut Cx) + Send + 'static,
    ) {
        self.ask_for_files(FileDialogKind::Files, d, done);
    }
    /// Lets the user choose a folder, as [`Cx::pick_file`] does for files.
    ///
    /// # Panics
    ///
    /// If `S` is not the type of the app's state.
    #[track_caller]
    pub fn pick_folder<S: 'static>(
        &mut self,
        d: FileDialog,
        done: impl FnOnce(&mut S, PathBuf, &mut Cx) + Send + 'static,
    ) {
        self.ask_for_one(FileDialogKind::Folder, d, done);
    }
    /// Asks the user where to save a file. `done` gets the place and writes the file. The system
    /// has already asked whether a file that is there may be replaced.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { text: String, error: Option<String> }
    /// fn save_as(_: &mut App, cx: &mut Cx) {
    ///     let dialog = FileDialog::new().filter("Text", ["txt"]).name("Untitled.txt");
    ///     cx.save_file(dialog, |app: &mut App, path, _| {
    ///         app.error = std::fs::write(path, &app.text).err().map(|e| e.to_string());
    ///     });
    /// }
    /// ```
    ///
    /// Everything else is as with [`Cx::pick_file`].
    ///
    /// # Panics
    ///
    /// If `S` is not the type of the app's state.
    #[track_caller]
    pub fn save_file<S: 'static>(
        &mut self,
        d: FileDialog,
        done: impl FnOnce(&mut S, PathBuf, &mut Cx) + Send + 'static,
    ) {
        self.ask_for_one(FileDialogKind::Save, d, done);
    }

    #[track_caller]
    fn ask_for_one<S: 'static>(
        &mut self,
        kind: FileDialogKind,
        d: FileDialog,
        done: impl FnOnce(&mut S, PathBuf, &mut Cx) + Send + 'static,
    ) {
        self.ask_for_files(kind, d, |app: &mut S, all, cx| {
            if let Some(one) = all.into_iter().next() {
                done(app, one, cx);
            }
        });
    }
    #[track_caller]
    fn ask_for_files<S: 'static>(
        &mut self,
        kind: FileDialogKind,
        d: FileDialog,
        done: impl FnOnce(&mut S, Vec<PathBuf>, &mut Cx) + Send + 'static,
    ) {
        let app = self.proxy::<S>();
        let asking = &mut self.core.asking;
        if Arc::strong_count(&asking.open) > 1 {
            return log::info!("a dialog for files is already open");
        }
        let open = asking.open.clone();
        let chosen = move |all: Vec<PathBuf>| {
            drop(open);
            if !all.is_empty() {
                app.update(move |app, cx| done(app, all, cx));
            }
        };
        asking.next = Some((FileDialog { kind, ..d }, Box::new(chosen)));
    }
}

/// Opens a dialog that belongs to `window`. Call this on the main thread, because macOS wants to
/// open it there. The answer comes from another one.
pub(crate) fn ask(window: &Arc<Window>, d: FileDialog, chosen: Chosen) {
    let mut f = rfd::AsyncFileDialog::new().set_parent(window);
    if !d.title.is_empty() {
        f = f.set_title(d.title);
    }
    if !d.name.is_empty() {
        f = f.set_file_name(d.name);
    }
    if let Some(p) = d.folder.filter(|p| p.is_dir()) {
        f = f.set_directory(p);
    }
    for (name, mut endings) in d.filters {
        if cfg!(target_os = "linux") {
            // Nowhere else does it matter whether they are written in capitals.
            let capitals: Vec<_> = endings.iter().map(|e| e.to_uppercase()).collect();
            endings.extend(capitals);
        }
        f = f.add_filter(name, &endings);
    }
    type Answer = Pin<Box<dyn Future<Output = Vec<rfd::FileHandle>> + Send>>;
    fn one(f: impl Future<Output = Option<rfd::FileHandle>> + Send + 'static) -> Answer {
        Box::pin(async { f.await.into_iter().collect() })
    }
    let answer = match d.kind {
        FileDialogKind::File => one(f.pick_file()),
        FileDialogKind::Folder => one(f.pick_folder()),
        FileDialogKind::Save => one(f.save_file()),
        FileDialogKind::Files => {
            let all = f.pick_files();
            Box::pin(async { all.await.unwrap_or_default() })
        }
    };
    // On Linux, rfd looks at the surface of the window from its own thread.
    let window = cfg!(target_os = "linux").then(|| window.clone());
    std::thread::spawn(move || {
        let files = pollster::block_on(answer);
        drop(window);
        chosen(files.iter().map(|f| f.path().to_owned()).collect());
    });
}
