//! What the user has chosen for all apps in the settings of their system.

use crate::core::Command;
use crate::locale::region_of;
use crate::{Appearance, Weekday};

/// Preferences that apply to all apps. The toolkit reads them by itself; an app's own
/// [`Settings`](crate::Settings) come on top.
///
/// The default is what a [`Harness`](crate::Harness) begins with, whatever is set on the
/// machine that runs the tests.
#[derive(Clone, Debug, PartialEq)]
pub struct SystemSettings {
    /// Light or dark.
    pub appearance: Appearance,
    /// Replaces movement with changes that are instant or fade.
    pub reduce_motion: bool,
    /// Replaces glass with solid surfaces.
    pub reduce_transparency: bool,
    /// Makes text and lines stand out more.
    pub increase_contrast: bool,
    /// The languages that the user reads, dearest first, such as `de-AT`.
    pub languages: Vec<String>,
    /// The region whose customs the user is used to, such as `AT`. Empty if nothing is known.
    pub region: String,
    /// Whether the clock has twelve hours, if the user wants another one than the region.
    pub hour12: Option<bool>,
    /// The first day of the week, if the user wants another one than the region.
    pub week_start: Option<Weekday>,
    /// How much larger than usual the user wants text to be.
    pub text_scale: f32,
}
impl Default for SystemSettings {
    fn default() -> Self {
        SystemSettings {
            appearance: Appearance::Light,
            reduce_motion: false,
            reduce_transparency: false,
            increase_contrast: false,
            languages: Vec::new(),
            region: String::new(),
            hour12: None,
            week_start: None,
            text_scale: 1.0,
        }
    }
}

/// Reads everything but the appearance, which the window system reports. Fast enough to
/// do again whenever a window becomes active.
#[cfg(target_os = "macos")]
pub(crate) fn read(appearance: Appearance) -> SystemSettings {
    use objc2_foundation::{NSCalendar, NSDateFormatter, NSLocale, ns_string};

    let w = objc2_app_kit::NSWorkspace::sharedWorkspace();
    let here = NSLocale::currentLocale();
    // "j" stands for the hour as the user wants it, and "a" in the answer for AM or PM.
    let hour = NSDateFormatter::dateFormatFromTemplate_options_locale(ns_string!("j"), 0, Some(&here));
    SystemSettings {
        appearance,
        reduce_motion: w.accessibilityDisplayShouldReduceMotion(),
        reduce_transparency: w.accessibilityDisplayShouldReduceTransparency(),
        increase_contrast: w.accessibilityDisplayShouldIncreaseContrast(),
        languages: NSLocale::preferredLanguages().iter().map(|l| l.to_string()).collect(),
        region: region_of(&here.localeIdentifier().to_string()),
        hour12: hour.map(|h| h.to_string().contains('a')),
        // From Sunday, which is 1.
        week_start: Weekday::ALL.get((NSCalendar::currentCalendar().firstWeekday() + 5) % 7).copied(),
        // There is no such setting for all apps.
        text_scale: 1.0,
    }
}

/// Seconds within which a second click makes a double click, if the user can choose that.
#[cfg(target_os = "macos")]
pub(crate) fn double_click_time() -> f64 {
    objc2_app_kit::NSEvent::doubleClickInterval()
}
#[cfg(windows)]
pub(crate) fn double_click_time() -> f64 {
    // SAFETY: it only returns a number.
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() as f64 / 1000.0 }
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
    use std::ptr::{from_mut, null, null_mut};
    use windows_sys::Win32::Globalization::{
        GetLocaleInfoEx, GetUserDefaultLocaleName, GetUserPreferredUILanguages, LOCALE_IFIRSTDAYOFWEEK,
        LOCALE_SSHORTTIME, MUI_LANGUAGE_NAME,
    };
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
    };
    use windows_sys::w;

    let mut animations = 1i32;
    let mut transparency = 1u32;
    let mut text_percent = 100u32;
    let mut languages = [0u16; 1024];
    let mut region = [0u16; 85];
    let mut time = [0u16; 80];
    let mut first_day = [0u16; 2];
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
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Accessibility"),
            w!("TextScaleFactor"),
            RRF_RT_REG_DWORD,
            null_mut(),
            from_mut(&mut text_percent).cast::<c_void>(),
            &mut (size_of::<u32>() as u32),
        );
        let (mut count, mut length) = (0, languages.len() as u32);
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, languages.as_mut_ptr(), &mut length);
        GetUserDefaultLocaleName(region.as_mut_ptr(), region.len() as i32);
        // Without a name, it answers for the user with all changes to the region's customs.
        GetLocaleInfoEx(null(), LOCALE_SSHORTTIME, time.as_mut_ptr(), time.len() as i32);
        GetLocaleInfoEx(null(), LOCALE_IFIRSTDAYOFWEEK, first_day.as_mut_ptr(), first_day.len() as i32);
    }
    // Several texts, each with a zero at its end.
    let texts = |t: &[u16]| -> Vec<String> {
        t.split(|c| *c == 0).take_while(|t| !t.is_empty()).map(String::from_utf16_lossy).collect()
    };
    let text = |t: &[u16]| texts(t).into_iter().next();
    SystemSettings {
        appearance,
        reduce_motion: animations == 0,
        reduce_transparency: transparency == 0,
        increase_contrast: contrast.dwFlags & HCF_HIGHCONTRASTON != 0,
        languages: texts(&languages),
        region: region_of(&text(&region).unwrap_or_default()),
        hour12: text(&time).map(|t| t.contains('t')),
        week_start: text(&first_day).and_then(|d| Weekday::ALL.get(d.parse::<usize>().ok()?).copied()),
        text_scale: text_percent as f32 / 100.0,
    }
}

/// What is known on Linux before the desktop answers, from the environment. `get` reads one
/// variable.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn spoken(get: impl Fn(&str) -> Option<String>) -> SystemSettings {
    // The first one that is set counts.
    let first = |names: [&str; 3]| names.into_iter().find_map(|n| get(n).filter(|v| !v.is_empty())).unwrap_or_default();
    let named = |l: &str| !matches!(l.split('.').next(), None | Some("" | "C" | "POSIX"));
    let language = first(["LC_ALL", "LC_MESSAGES", "LANG"]);
    let mut languages = Vec::new();
    if named(&language) {
        // Several languages in order, for all programs that know more than one.
        languages.extend(get("LANGUAGE").unwrap_or_default().split(':').filter(|l| named(l)).map(str::to_owned));
        languages.push(language);
    }
    SystemSettings { languages, region: region_of(&first(["LC_ALL", "LC_TIME", "LANG"])), ..Default::default() }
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
    /// The first ones add to `base`.
    pub fn watch(base: SystemSettings, tell: impl Fn(SystemSettings) -> bool + Send + 'static) {
        let run = move || -> zbus::Result<()> {
            let bus = Connection::session()?;
            let portal = Proxy::new(
                &bus,
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Settings",
            )?;
            let changes = portal.receive_signal("SettingChanged")?;
            let read =
                || portal.call::<_, _, Values>("ReadAll", &(vec![DESKTOP, GNOME, KDE],)).map(|v| parse(&v, &base));
            let mut last = read()?;
            if !tell(last.clone()) {
                return Ok(());
            }
            for _ in changes {
                let now = read()?;
                if now != last && !tell(now.clone()) {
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

    fn parse(v: &Values, base: &SystemSettings) -> SystemSettings {
        let get = |space: &str, name: &str| v.get(space).and_then(|s| s.get(name));
        let is_one = |name| get(DESKTOP, name).is_some_and(|v| u32::try_from(v) == Ok(1));
        let gnome_still = get(GNOME, "enable-animations").is_some_and(|v| bool::try_from(v) == Ok(false));
        let kde_still = get(KDE, "AnimationDurationFactor")
            .and_then(|v| <&str>::try_from(v).ok()?.parse::<f32>().ok())
            .is_some_and(|factor| factor == 0.0);
        let clock = get(GNOME, "clock-format").and_then(|v| <&str>::try_from(v).ok());
        let text_scale = get(GNOME, "text-scaling-factor").and_then(|v| f64::try_from(v).ok());
        SystemSettings {
            appearance: if is_one("color-scheme") { Appearance::Dark } else { Appearance::Light },
            reduce_motion: is_one("reduced-motion") || gnome_still || kde_still,
            reduce_transparency: false,
            increase_contrast: is_one("contrast"),
            hour12: clock.map(|c| c == "12h"),
            text_scale: text_scale.map_or(1.0, |s| s as f32),
            ..base.clone()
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
            let parse = |v: &Values| parse(v, &SystemSettings::default());
            assert_eq!(parse(&Values::new()), SystemSettings::default());
            let gnome = values(&[
                (DESKTOP, "color-scheme", 1u32.into()),
                (DESKTOP, "contrast", 1u32.into()),
                (GNOME, "enable-animations", false.into()),
                (GNOME, "clock-format", "24h".into()),
                (GNOME, "text-scaling-factor", 1.25.into()),
            ]);
            let all = SystemSettings {
                appearance: Appearance::Dark,
                reduce_motion: true,
                reduce_transparency: false,
                increase_contrast: true,
                hour12: Some(false),
                text_scale: 1.25,
                ..Default::default()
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

#[cfg(all(test, not(any(windows, target_os = "macos"))))]
mod tests {
    use super::spoken;

    #[test]
    fn reads_languages_and_region_from_the_environment() {
        let read = |all: &[(&str, &str)]| {
            let s = spoken(|name| all.iter().find(|v| v.0 == name).map(|v| v.1.into()));
            (s.languages.join(" "), s.region)
        };
        let is = |languages: &str, region: &str| (languages.to_owned(), region.to_owned());
        assert_eq!(read(&[]), is("", ""));
        assert_eq!(read(&[("LANG", "C.UTF-8"), ("LANGUAGE", "de")]), is("", ""));
        assert_eq!(read(&[("LANG", "de_AT.UTF-8")]), is("de_AT.UTF-8", "AT"));
        // An English desktop with the customs of Germany.
        let mixed = [("LANG", "en_US.UTF-8"), ("LC_TIME", "de_DE.UTF-8"), ("LANGUAGE", "en_US:en")];
        assert_eq!(read(&mixed), is("en_US en en_US.UTF-8", "DE"));
        assert_eq!(read(&[("LANG", "fr_FR"), ("LC_ALL", "ja_JP"), ("LC_MESSAGES", "")]), is("ja_JP", "JP"));
    }
}
