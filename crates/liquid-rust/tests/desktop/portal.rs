//! The portal of a desktop, as far as it asks for files and opens links. It answers at once, as if the
//! user knew what they want, and remembers what it was asked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use zbus::blocking::Connection;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::message::Header;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const PLACE: &str = "/org/freedesktop/portal/desktop";
type Options = HashMap<String, OwnedValue>;

#[derive(Default)]
struct Shared {
    asked: Vec<String>,
    /// The files that the user chooses next. None at all mean that they cancel.
    next: Vec<String>,
}
#[derive(Clone, Default)]
struct Asked(Arc<Mutex<Shared>>);

pub struct Portal {
    shared: Asked,
    _bus: Connection,
}
impl Portal {
    /// `None` where there is no bus, or a real portal that must not be disturbed.
    pub fn open() -> Option<Portal> {
        let bus = Connection::session().ok()?;
        let shared = Asked::default();
        bus.object_server().at(PLACE, Chooser(shared.clone())).ok()?;
        bus.object_server().at(PLACE, Links(shared.clone())).ok()?;
        let flags = RequestNameFlags::DoNotQueue.into();
        let mine = bus.request_name_with_flags("org.freedesktop.portal.Desktop", flags).ok()?;
        (mine == RequestNameReply::PrimaryOwner).then_some(Portal { shared, _bus: bus })
    }
    pub fn will_choose(&self, file: Option<&str>) {
        self.shared.0.lock().unwrap().next = file.map(str::to_owned).into_iter().collect();
    }
    /// What was asked since the last time.
    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.0.lock().unwrap().asked)
    }
}

/// The bytes of a path, which ends with a zero there.
fn path(v: Option<&OwnedValue>) -> String {
    let bytes: Vec<u8> = v.and_then(|v| v.try_clone().ok()?.try_into().ok()).unwrap_or_default();
    String::from_utf8_lossy(&bytes).trim_end_matches('\0').to_owned()
}
fn text(v: Option<&OwnedValue>) -> String {
    v.and_then(|v| v.downcast_ref::<String>().ok()).unwrap_or_default()
}
fn uri(file: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/-._".contains(&b);
    let each = file.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") });
    format!("file://{}", each.collect::<String>())
}
/// Says what was chosen, a moment after the request has its answer.
fn answer(bus: &zbus::Connection, h: &Header, options: &Options, files: Vec<String>) -> OwnedObjectPath {
    let app = h.sender().expect("the bus says who calls").to_owned();
    let who = app.trim_start_matches(':').replace('.', "_");
    // Naming the request is up to the app.
    let token = Some(text(options.get("handle_token"))).filter(|t| !t.is_empty()).unwrap_or("any".into());
    let request = format!("{PLACE}/request/{who}/{token}");
    let place = OwnedObjectPath::try_from(request).expect("a path");
    let (bus, to) = (Connection::from(bus.clone()), place.clone());
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let uris: Vec<_> = files.iter().map(|f| uri(f)).collect();
        let canceled = files.is_empty() as u32;
        let what = HashMap::from([("uris", Value::from(uris))]);
        bus.emit_signal(Some(app), to, "org.freedesktop.portal.Request", "Response", &(canceled, what))
            .expect("the bus passes it on");
    });
    place
}

struct Chooser(Asked);
impl Chooser {
    fn ask(&self, what: &str, parent: &str, title: &str, o: &Options) -> Vec<String> {
        let on = |name: &str| o.get(name).is_some_and(|v| bool::try_from(v).unwrap_or_default());
        let filters = o.get("filters").map(|f| format!("{:?}", Value::from(f.try_clone().expect("no files"))));
        // Only the texts in it, which are easier to read.
        let filters: Vec<_> = filters.iter().flat_map(|f| f.split('"').skip(1).step_by(2)).collect();
        let mut s = self.0.0.lock().unwrap();
        s.asked.push(format!(
            "{what} title={title:?} parent={} several={} folders={} filters={} in={} name={}",
            parent.split(':').next().unwrap_or_default(),
            on("multiple"),
            on("directory"),
            filters.join(" "),
            path(o.get("current_folder")),
            text(o.get("current_name")),
        ));
        s.next.clone()
    }
}
#[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
impl Chooser {
    fn open_file(
        &self,
        #[zbus(connection)] bus: &zbus::Connection,
        #[zbus(header)] h: Header<'_>,
        parent: &str,
        title: &str,
        options: Options,
    ) -> OwnedObjectPath {
        answer(bus, &h, &options, self.ask("open", parent, title, &options))
    }
    fn save_file(
        &self,
        #[zbus(connection)] bus: &zbus::Connection,
        #[zbus(header)] h: Header<'_>,
        parent: &str,
        title: &str,
        options: Options,
    ) -> OwnedObjectPath {
        answer(bus, &h, &options, self.ask("save", parent, title, &options))
    }
}

struct Links(Asked);
#[zbus::interface(name = "org.freedesktop.portal.OpenURI")]
impl Links {
    #[zbus(name = "OpenURI")]
    fn open_uri(
        &self,
        #[zbus(connection)] bus: &zbus::Connection,
        #[zbus(header)] h: Header<'_>,
        _parent: &str,
        uri: &str,
        options: Options,
    ) -> OwnedObjectPath {
        self.0.0.lock().unwrap().asked.push(format!("link {uri}"));
        answer(bus, &h, &options, Vec::new())
    }
}
