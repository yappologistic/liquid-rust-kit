//! Hands links and files over to other apps.

use std::path::Path;

/// Whether an address may leave the app. The system would also run programs and open files that
/// are given to it like this, which is never what a link is for.
pub(crate) fn is_link(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else { return false };
    // A single letter is a drive on Windows.
    let named = scheme.len() > 1 && scheme.starts_with(|c: char| c.is_ascii_alphabetic());
    let named = named && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    named && !scheme.eq_ignore_ascii_case("file") && !rest.is_empty() && !url.contains(char::is_control)
}

/// Opens an address in the app that the user has chosen for that.
pub(crate) fn open(url: &str) {
    // `Cx::open_url` has complained about others, but commands can be written by hand.
    if is_link(url) {
        system::open(url);
    }
}
/// Shows a file or a folder in the file manager.
pub(crate) fn reveal(path: &Path) {
    match std::path::absolute(path) {
        Ok(p) if p.exists() => system::reveal(&p),
        _ => log::warn!("{} is not there, so it cannot be shown", path.display()),
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::path::Path;

    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSArray, NSString, NSURL};

    pub fn open(url: &str) {
        let opened = NSURL::URLWithString(&NSString::from_str(url))
            .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url));
        if !opened {
            log::warn!("the system does not open {url}");
        }
    }
    pub fn reveal(path: &Path) {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows_sys::w;

    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }
    pub fn open(url: &str) {
        let address = wide(url.as_ref());
        // SAFETY: both texts end with a zero and outlive the call.
        let r = unsafe { ShellExecuteW(null_mut(), w!("open"), address.as_ptr(), null(), null(), SW_SHOWNORMAL) };
        // Up to here, it is the number of an error.
        if r as usize <= 32 {
            log::warn!("the system does not open {url}");
        }
    }
    pub fn reveal(path: &Path) {
        let path = wide(path.as_os_str());
        // SAFETY: the path ends with a zero. The list is used only if it was made, and freed once.
        unsafe {
            let item = ILCreateFromPathW(path.as_ptr());
            if !item.is_null() {
                SHOpenFolderAndSelectItems(item, 0, null(), 0);
                ILFree(item);
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use std::collections::HashMap;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use zbus::blocking::Connection;
    use zbus::zvariant::Value;

    /// The desktop may take its time, so it is asked on another thread. `ask` says what it is
    /// asked, and `otherwise` is opened with a program that is on nearly all systems.
    fn ask(ask: impl FnOnce(&Connection) -> zbus::Result<()> + Send + 'static, otherwise: String) {
        std::thread::spawn(move || {
            let Err(e) = Connection::session().and_then(|bus| ask(&bus)) else { return };
            log::info!("the desktop does not open {otherwise}: {e}");
            let quiet = Command::new("xdg-open").arg(&otherwise).stdin(Stdio::null()).stdout(Stdio::null()).status();
            if !quiet.is_ok_and(|s| s.success()) {
                log::warn!("nothing here opens {otherwise}");
            }
        });
    }
    pub fn open(url: &str) {
        let link = url.to_owned();
        let portal = move |bus: &Connection| {
            let options = HashMap::<&str, Value>::new();
            let (place, name) = ("/org/freedesktop/portal/desktop", "org.freedesktop.portal.OpenURI");
            bus.call_method(
                Some("org.freedesktop.portal.Desktop"),
                place,
                Some(name),
                "OpenURI",
                &("", link, options),
            )?;
            Ok(())
        };
        ask(portal, url.to_owned());
    }
    pub fn reveal(path: &Path) {
        let file = uri(path);
        let manager = move |bus: &Connection| {
            let name = "org.freedesktop.FileManager1";
            bus.call_method(Some(name), "/org/freedesktop/FileManager1", Some(name), "ShowItems", &(vec![file], ""))?;
            Ok(())
        };
        // Only the folder, where nothing can show the file in it.
        let folder = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
        ask(manager, folder.to_string_lossy().into_owned());
    }
    pub(super) fn uri(path: &Path) -> String {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"/-._~".contains(&b);
        let each = path.as_os_str().as_bytes().iter();
        let each = each.map(|b| if plain(*b) { (*b as char).to_string() } else { format!("%{b:02X}") });
        format!("file://{}", each.collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_leave_the_app() {
        let links = ["https://example.com/a?b=c#d", "mailto:ada@example.com", "ms-settings:display", "HTTP://x"];
        assert!(links.into_iter().all(is_link));
        let others = ["example.com", "calc.exe", r"C:\Windows\calc.exe", "file:///etc/passwd", "FILE:x", "--help", ""];
        assert!(!others.into_iter().chain(["https:", "https://a\nb", "a b:c"]).any(is_link));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn files_have_addresses() {
        assert_eq!(system::uri(Path::new("/tmp/Grüße 1%.txt")), "file:///tmp/Gr%C3%BC%C3%9Fe%201%25.txt");
    }
}
