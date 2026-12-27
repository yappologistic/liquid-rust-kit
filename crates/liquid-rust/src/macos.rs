//! The bar at the top of the screen on macOS. What it shows is decided in `menus.rs`.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{AllocAnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventModifierFlags, NSEventType, NSImage,
    NSMenu, NSMenuItem, NSRunningApplication,
};
use objc2_foundation::{NSData, NSDictionary, NSSize, NSString, NSUserDefaults};

use crate::menus::{Act, Change, Entry, Keys, Native, Place, changes, keys_for_window};
use crate::widgets::editing::EditCommand;
use crate::widgets::menu::Kind;
use crate::{Icon, Locale, Modifiers};

struct TargetIvars {
    /// Gets the tag of the item.
    chosen: Box<dyn Fn(isize)>,
}
define_class!(
    // SAFETY: `NSObject` asks nothing of its subclasses, and this one has no `Drop`.
    #[unsafe(super(objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiquidMenuTarget"]
    #[ivars = TargetIvars]
    /// Hears which item was chosen.
    struct Target;
    impl Target {
        // SAFETY: AppKit calls an action with the item that was chosen, and expects nothing back.
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            (self.ivars().chosen)(item.tag());
        }
    }
);
impl Target {
    fn new(main: MainThreadMarker, chosen: Box<dyn Fn(isize)>) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(TargetIvars { chosen });
        // SAFETY: `init` is how an `NSObject` is made.
        unsafe { msg_send![super(this), init] }
    }
}

#[derive(Default)]
struct MainMenuIvars {
    /// Whether one of the app's own windows gets the keyboard, and not a panel of the system.
    window: Cell<bool>,
    for_window: RefCell<Vec<Keys>>,
}
define_class!(
    // SAFETY: `NSMenu` may have subclasses, the method below has the type it has there, and this
    // one has no `Drop`.
    #[unsafe(super(NSMenu))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiquidMainMenu"]
    #[ivars = MainMenuIvars]
    /// Leaves shortcuts to the window that is in use. AppKit asks the menus before the window
    /// gets a key with Command, and a key that the menus take never gets there. So everything
    /// happens once, and what has the focus comes first.
    struct MainMenu;
    impl MainMenu {
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let left = self.is_for_window(event);
            // SAFETY: the method of the superclass, with the types it has there.
            let taken = !left && unsafe { msg_send![super(self), performKeyEquivalent: event] };
            log::debug!("menus: asked for a key, left to the window: {left}, taken: {taken}");
            taken
        }
    }
);
impl MainMenu {
    fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(MainMenuIvars::default());
        // SAFETY: this is the designated initialiser of `NSMenu`.
        unsafe { msg_send![super(this), initWithTitle: &*NSString::new()] }
    }
    fn is_for_window(&self, event: &NSEvent) -> bool {
        use NSEventModifierFlags as F;
        // Only events of keys can be asked for what they write.
        if !self.ivars().window.get() || event.r#type() != NSEventType::KeyDown {
            return false;
        }
        let f = event.modifierFlags();
        let mods = Modifiers {
            shift: f.contains(F::Shift),
            ctrl: f.contains(F::Control),
            alt: f.contains(F::Option),
            meta: f.contains(F::Command),
        };
        let written = [
            event.charactersIgnoringModifiers(),
            event.charactersByApplyingModifiers(F::empty()),
            event.charactersByApplyingModifiers(F::Command),
        ];
        let written: Vec<_> = written.into_iter().flatten().map(|s| s.to_string()).collect();
        self.ivars().for_window.borrow().iter().any(|k| k.are(&written, mods))
    }
}

/// An item in the bar or in a menu.
struct Node {
    item: Retained<NSMenuItem>,
    act: Act,
    icon: Option<Icon>,
    menu: Option<Retained<NSMenu>>,
    items: Vec<Node>,
}

/// The menus of the app in the bar at the top of the screen.
pub(crate) struct MenuBar {
    main: MainThreadMarker,
    bar: Retained<MainMenu>,
    target: Retained<Target>,
    shown: Vec<Entry>,
    nodes: Vec<Node>,
    /// The name of the app as people know it.
    pub name: String,
    last_tag: isize,
}
impl MenuBar {
    /// `chosen` gets a number for [`MenuBar::act`]. It is called while the system is still busy
    /// with the menu, so it should only pass that on.
    pub fn new(chosen: impl Fn(isize) + 'static) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        forbid_what_does_nothing();
        let running = NSRunningApplication::currentApplication();
        let name = running.localizedName().map(|n| n.to_string()).unwrap_or_default();
        let (bar, target) = (MainMenu::new(main), Target::new(main, Box::new(chosen)));
        Some(MenuBar { main, bar, target, shown: Vec::new(), nodes: Vec::new(), name, last_tag: 0 })
    }
    /// Which keys go to the window that is in use, if there is one. `borrowed` says that the
    /// menus are not its own.
    pub fn leave_keys(&self, window: bool, borrowed: bool) {
        self.bar.ivars().window.set(window);
        self.bar.ivars().for_window.replace(keys_for_window(&self.shown, borrowed));
    }
    /// Changes what is different from the last time, and nothing else.
    pub fn show(&mut self, new: Vec<Entry>) {
        for c in changes(&self.shown, &new) {
            log::debug!("menus: {c}");
            self.apply(c);
        }
        if self.shown.is_empty() {
            NSApplication::sharedApplication(self.main).setMainMenu(Some(&self.bar));
        }
        self.shown = new;
    }
    /// What the item with this number does, if it is still there.
    pub fn act(&self, tag: isize) -> Option<&Act> {
        fn find(nodes: &[Node], tag: isize) -> Option<&Act> {
            nodes.iter().find_map(|n| if n.item.tag() == tag { Some(&n.act) } else { find(&n.items, tag) })
        }
        find(&self.nodes, tag)
    }

    fn apply(&mut self, c: Change) {
        match c {
            Change::Insert(path, e) => {
                let Some((i, path)) = path.split_last() else { return };
                let node = self.node(&e);
                let (menu, nodes) = self.menu_at(path);
                insert(&menu, nodes, *i, node);
            }
            Change::Remove(path) => {
                let Some((i, path)) = path.split_last() else { return };
                let (menu, nodes) = self.menu_at(path);
                menu.removeItem(&nodes.remove(*i).item);
            }
            Change::Update(path, e) => {
                let Some((i, path)) = path.split_last() else { return };
                let target = self.target.clone();
                fill(&mut self.menu_at(path).1[*i], &e, &target);
            }
        }
    }
    /// The menu that a path leads to, and what this has put into it.
    fn menu_at(&mut self, path: &[usize]) -> (Retained<NSMenu>, &mut Vec<Node>) {
        let mut at = (Retained::into_super(self.bar.clone()), &mut self.nodes);
        for i in path {
            let n = &mut at.1[*i];
            at = (n.menu.clone().unwrap_or(at.0), &mut n.items);
        }
        at
    }
    fn node(&mut self, e: &Entry) -> Node {
        let item = match e.kind {
            Kind::Separator => NSMenuItem::separatorItem(self.main),
            Kind::Header => header(self.main, &e.label),
            Kind::Item => NSMenuItem::new(self.main),
        };
        self.last_tag += 1;
        item.setTag(self.last_tag);
        let mut node = Node { item, act: Act::Nothing, icon: None, menu: None, items: Vec::new() };
        if let Some(items) = &e.items {
            let menu = NSMenu::new(self.main);
            for (i, e) in items.iter().enumerate() {
                let item = self.node(e);
                insert(&menu, &mut node.items, i, item);
            }
            node.item.setSubmenu(Some(&menu));
            let app = NSApplication::sharedApplication(self.main);
            match e.place {
                Place::Ordinary => {}
                Place::Services => app.setServicesMenu(Some(&menu)),
                Place::Window => app.setWindowsMenu(Some(&menu)),
                Place::Help => app.setHelpMenu(Some(&menu)),
            }
            node.menu = Some(menu);
        }
        fill(&mut node, e, &self.target);
        node
    }
}

/// The system adds items of its own to some menus, so places are counted from the item before.
fn insert(menu: &NSMenu, nodes: &mut Vec<Node>, i: usize, node: Node) {
    let before = i.checked_sub(1).map(|i| menu.indexOfItem(&nodes[i].item));
    menu.insertItem_atIndex(&node.item, before.map_or(0, |b| b + 1));
    nodes.insert(i, node);
}

/// Makes an item look and act as it should.
fn fill(node: &mut Node, e: &Entry, target: &Target) {
    node.act = e.act.clone();
    if e.kind != Kind::Item {
        if e.kind == Kind::Header {
            node.item.setTitle(&NSString::from_str(&e.label));
        }
        return;
    }
    let (item, title) = (&node.item, NSString::from_str(&e.label));
    item.setTitle(&title);
    if let Some(m) = &node.menu {
        // The bar shows this one.
        m.setTitle(&title);
    }
    let keys = e.keys.as_ref().and_then(Keys::new);
    item.setKeyEquivalentModifierMask(keys.as_ref().map_or(NSEventModifierFlags::empty(), |k| flags(k.mods)));
    item.setKeyEquivalent(&NSString::from_str(keys.as_ref().map_or("", |k| &k.key)));
    item.setState(if e.on { NSControlStateValueOn } else { NSControlStateValueOff });
    if node.icon != e.icon {
        item.setImage(e.icon.and_then(image).as_deref());
        node.icon = e.icon;
    }
    if node.menu.is_none() {
        set_action(item, e, target);
    }
}
fn set_action(item: &NSMenuItem, e: &Entry, target: &Target) {
    let (action, target): (_, Option<&AnyObject>) = match &e.act {
        // An item without an action is pale.
        _ if !e.enabled => (None, None),
        Act::Nothing => (None, None),
        // Whatever has the keyboard does these, or else the app.
        Act::Native(n) => (Some(native(*n)), None),
        Act::Own(_) | Act::Edit(_) | Act::Quit => (Some(sel!(choose:)), Some(target.as_ref())),
    };
    // SAFETY: `target` understands `choose:`, and AppKit finds out by itself who understands the
    // others. All of them take the item. `Shell` keeps the target as long as the menus, which do
    // not keep it.
    unsafe {
        item.setTarget(target);
        item.setAction(action);
    }
}
fn native(n: Native) -> Sel {
    match n {
        Native::About => sel!(orderFrontStandardAboutPanel:),
        Native::Hide => sel!(hide:),
        Native::HideOthers => sel!(hideOtherApplications:),
        Native::ShowAll => sel!(unhideAllApplications:),
        Native::Close => sel!(performClose:),
        Native::Minimize => sel!(performMiniaturize:),
        Native::Zoom => sel!(performZoom:),
        Native::BringToFront => sel!(arrangeInFront:),
    }
}
/// Does something to the text that has the keyboard focus in a panel of the system, such as the
/// name of a file to save.
pub(crate) fn edit_in_panel(c: EditCommand) {
    let action = match c {
        EditCommand::Undo => sel!(undo:),
        EditCommand::Redo => sel!(redo:),
        EditCommand::Cut => sel!(cut:),
        EditCommand::Copy => sel!(copy:),
        EditCommand::Paste => sel!(paste:),
        EditCommand::SelectAll => sel!(selectAll:),
    };
    if let Some(main) = MainThreadMarker::new() {
        // SAFETY: whoever understands these takes any sender, also none.
        unsafe { NSApplication::sharedApplication(main).sendAction_to_from(action, None, None) };
    }
}

fn flags(m: Modifiers) -> NSEventModifierFlags {
    use NSEventModifierFlags as F;
    let each = [(m.shift, F::Shift), (m.ctrl, F::Control), (m.alt, F::Option), (m.meta, F::Command)];
    each.into_iter().filter(|(held, _)| *held).fold(F::empty(), |all, (_, f)| all | f)
}
/// Since macOS 14 there are titles for groups. Before that, a pale item looks nearly like one.
fn header(main: MainThreadMarker, label: &str) -> Retained<NSMenuItem> {
    let title = NSString::from_str(label);
    if NSMenuItem::class().class_method(sel!(sectionHeaderWithTitle:)).is_some() {
        return NSMenuItem::sectionHeaderWithTitle(&title, main);
    }
    let item = NSMenuItem::new(main);
    item.setTitle(&title);
    item
}
/// The system colours the icon as it does the label.
fn image(icon: Icon) -> Option<Retained<NSImage>> {
    const SIZE: u32 = 16;
    let turned = icon.is_directional() && Locale::shared().direction().is_rtl();
    // With enough pixels for sharp screens.
    let png = icon.png(SIZE * 2, turned)?;
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&png))?;
    image.setSize(NSSize::new(SIZE.into(), SIZE.into()));
    image.setTemplate(true);
    Some(image)
}

/// The system adds *Emoji & Symbols* and *Start Dictation* to a menu named Edit. Both write into
/// the window in a way that `winit` ignores.
fn forbid_what_does_nothing() {
    let keys = ["NSDisabledCharacterPaletteMenuItem", "NSDisabledDictationMenuItem"].map(NSString::from_str);
    let yes = NSString::from_str("YES");
    let values =
        NSDictionary::<NSString, AnyObject>::from_slices(&[&*keys[0], &*keys[1]], &[yes.as_ref(), yes.as_ref()]);
    // SAFETY: a dictionary of strings, which is what the defaults hold. This only counts while the
    // app runs, and where neither the user nor the app has chosen something else.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&values) };
}
