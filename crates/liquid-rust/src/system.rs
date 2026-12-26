//! What the user has chosen for all apps in the settings of their system.

use crate::Appearance;
use crate::core::Command;

/// Preferences that apply to all apps. The toolkit reads them by itself; an app's own
/// [`Settings`](crate::Settings) come on top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemSettings {
    pub appearance: Appearance,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
}
impl Default for SystemSettings {
    fn default() -> Self {
        SystemSettings {
            appearance: Appearance::Light,
            reduce_motion: false,
            reduce_transparency: false,
            increase_contrast: false,
        }
    }
}

/// Reads everything but the appearance, which the window system reports. Fast enough to
/// do again whenever a window becomes active.
#[cfg(target_os = "macos")]
pub(crate) fn read(appearance: Appearance) -> SystemSettings {
    let w = objc2_app_kit::NSWorkspace::sharedWorkspace();
    SystemSettings {
        appearance,
        reduce_motion: w.accessibilityDisplayShouldReduceMotion(),
        reduce_transparency: w.accessibilityDisplayShouldReduceTransparency(),
        increase_contrast: w.accessibilityDisplayShouldIncreaseContrast(),
    }
}

/// What a double click on the title bar does.
#[cfg(target_os = "macos")]
pub(crate) fn on_double_click() -> Option<Command> {
    let defaults = objc2_foundation::NSUserDefaults::standardUserDefaults();
    let chosen = defaults.stringForKey(objc2_foundation::ns_string!("AppleActionOnDoubleClick"));
    match chosen.map(|c| c.to_string()).as_deref() {
        Some("Minimize") => Some(Command::Minimize),
        Some("None") => None,
        _ => Some(Command::ToggleMaximize),
    }
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn on_double_click() -> Option<Command> {
    Some(Command::ToggleMaximize)
}

#[cfg(windows)]
pub(crate) fn read(appearance: Appearance) -> SystemSettings {
    use std::ffi::c_void;
    use std::ptr::{from_mut, null_mut};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
    };
    use windows_sys::w;

    let mut animations = 1i32;
    let mut transparency = 1u32;
    let size = size_of::<HIGHCONTRASTW>() as u32;
    let mut contrast = HIGHCONTRASTW { cbSize: size, dwFlags: 0, lpszDefaultScheme: null_mut() };
    // SAFETY: each call gets a pointer to a live value of the size it writes. A call that
    // fails leaves the value as it is.
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, from_mut(&mut animations).cast::<c_void>(), 0);
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, from_mut(&mut contrast).cast::<c_void>(), 0);
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            null_mut(),
            from_mut(&mut transparency).cast::<c_void>(),
            &mut (size_of::<u32>() as u32),
        );
    }
    SystemSettings {
        appearance,
        reduce_motion: animations == 0,
        reduce_transparency: transparency == 0,
        increase_contrast: contrast.dwFlags & HCF_HIGHCONTRASTON != 0,
    }
}

/// Linux desktops publish their settings through a portal, on D-Bus.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) mod portal {
    use std::collections::HashMap;

    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::OwnedValue;

    use super::SystemSettings;
    use crate::Appearance;

    /// Settings by namespace and name.
    type Values = HashMap<String, HashMap<String, OwnedValue>>;
    const DESKTOP: &str = "org.freedesktop.appearance";
    const GNOME: &str = "org.gnome.desktop.interface";
    const KDE: &str = "org.kde.kdeglobals.KDE";

    /// Calls `tell` with the settings now and after each change, from another thread,
    /// until it returns false. Never calls it where there is no portal.
    pub fn watch(tell: impl Fn(SystemSettings) -> bool + Send + 'static) {
        let run = move || -> zbus::Result<()> {
            let bus = Connection::session()?;
            let portal = Proxy::new(
                &bus,
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Settings",
            )?;
            let changes = portal.receive_signal("SettingChanged")?;
            let read = || portal.call::<_, _, Values>("ReadAll", &(vec![DESKTOP, GNOME, KDE],)).map(|v| parse(&v));
            let mut last = read()?;
            if !tell(last) {
                return Ok(());
            }
            for _ in changes {
                let now = read()?;
                if now != last && !tell(now) {
                    break;
                }
                last = now;
            }
            Ok(())
        };
        let run = move || {
            if let Err(e) = run() {
                log::info!("the desktop's settings are not available: {e}");
            }
        };
        if let Err(e) = std::thread::Builder::new().name("system settings".into()).spawn(run) {
            log::warn!("could not watch the desktop's settings: {e}");
        }
    }

    fn parse(v: &Values) -> SystemSettings {
        let get = |space: &str, name: &str| v.get(space).and_then(|s| s.get(name));
        let is_one = |name| get(DESKTOP, name).is_some_and(|v| u32::try_from(v) == Ok(1));
        let gnome_still = get(GNOME, "enable-animations").is_some_and(|v| bool::try_from(v) == Ok(false));
        let kde_still = get(KDE, "AnimationDurationFactor")
            .and_then(|v| <&str>::try_from(v).ok()?.parse::<f32>().ok())
            .is_some_and(|factor| factor == 0.0);
        SystemSettings {
            appearance: if is_one("color-scheme") { Appearance::Dark } else { Appearance::Light },
            reduce_motion: is_one("reduced-motion") || gnome_still || kde_still,
            reduce_transparency: false,
            increase_contrast: is_one("contrast"),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use zbus::zvariant::Value;

        fn values(all: &[(&str, &str, Value)]) -> Values {
            let mut v = Values::new();
            for (space, name, value) in all {
                let value = value.try_to_owned().expect("no file descriptors");
                v.entry(space.to_string()).or_default().insert(name.to_string(), value);
            }
            v
        }

        #[test]
        fn understands_what_desktops_say() {
            assert_eq!(parse(&Values::new()), SystemSettings::default());
            let gnome = values(&[
                (DESKTOP, "color-scheme", 1u32.into()),
                (DESKTOP, "contrast", 1u32.into()),
                (GNOME, "enable-animations", false.into()),
            ]);
            let all = SystemSettings {
                appearance: Appearance::Dark,
                reduce_motion: true,
                reduce_transparency: false,
                increase_contrast: true,
            };
            assert_eq!(parse(&gnome), all);
            let kde = values(&[(DESKTOP, "color-scheme", 2u32.into()), (KDE, "AnimationDurationFactor", "0".into())]);
            assert_eq!(parse(&kde), SystemSettings { reduce_motion: true, ..Default::default() });
            // Values of another type are ignored.
            let odd =
                values(&[(DESKTOP, "color-scheme", "dark".into()), (KDE, "AnimationDurationFactor", 1u32.into())]);
            assert_eq!(parse(&odd), SystemSettings::default());
        }
    }
}
