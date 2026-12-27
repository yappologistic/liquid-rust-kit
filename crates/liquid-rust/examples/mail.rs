//! A mail app: three columns in a wide window, two in a smaller one, tabs on a narrow one.
//!
//! `cargo run --release -p liquid-rust --example mail`

use liquid_rust::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    Inbox,
    Flagged,
    Sent,
    Archive,
    Settings,
}
impl Place {
    fn name(self) -> &'static str {
        match self {
            Place::Inbox => "Inbox",
            Place::Flagged => "Flagged",
            Place::Sent => "Sent",
            Place::Archive => "Archive",
            Place::Settings => "Settings",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Place::Inbox => icons::INBOX,
            Place::Flagged => icons::FLAG,
            Place::Sent => icons::SEND,
            Place::Archive => icons::ARCHIVE,
            Place::Settings => icons::SETTINGS,
        }
    }
}

#[derive(Clone)]
pub struct Message {
    id: u32,
    place: Place,
    from: String,
    subject: String,
    body: String,
    when: String,
    unread: bool,
    flagged: bool,
}

#[derive(Clone, Default)]
pub struct Draft {
    to: String,
    subject: String,
    body: String,
    important: bool,
    /// Whether the user has tried to send it, so that mistakes are pointed out.
    tried: bool,
}
impl Draft {
    fn to_error(&self) -> Option<&'static str> {
        let ok = self.to.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.'));
        (self.tried && !ok).then_some("Enter an email address")
    }
}

pub struct Mail {
    pub place: Place,
    pub sidebar: bool,
    pub messages: Vec<Message>,
    pub query: String,
    pub open: Option<u32>,
    pub draft: Option<Draft>,
    pub toasts: Toasts<Mail>,
    pub signature: String,
}

impl Default for Mail {
    fn default() -> Self {
        Mail {
            place: Place::Inbox,
            sidebar: true,
            messages: sample(),
            query: String::new(),
            open: Some(1),
            draft: None,
            toasts: Toasts::default(),
            signature: "Sent from Postbox".into(),
        }
    }
}
impl Mail {
    /// The messages in the current place that match the search.
    fn visible(&self) -> Vec<u32> {
        let query = self.query.to_lowercase();
        let matches = |m: &&Message| {
            (if self.place == Place::Flagged { m.flagged } else { m.place == self.place })
                && (m.subject.to_lowercase().contains(&query) || m.from.to_lowercase().contains(&query))
        };
        self.messages.iter().filter(matches).map(|m| m.id).collect()
    }
    fn message(&self, id: u32) -> Option<&Message> {
        self.messages.iter().find(|m| m.id == id)
    }
    /// Changes a message if it is still there.
    fn edit(&mut self, id: u32, f: impl FnOnce(&mut Message)) {
        self.messages.iter_mut().find(|m| m.id == id).map(f);
    }
    fn unread(&self) -> usize {
        self.messages.iter().filter(|m| m.unread && m.place == Place::Inbox).count()
    }
    fn show(&mut self, id: Option<u32>) {
        self.open = id;
        if let Some(id) = id {
            self.edit(id, |m| m.unread = false);
        }
    }
    /// Before an open message goes away, the next one takes its place, or else the one before.
    fn leave(&mut self, id: u32) {
        let all = self.visible();
        if self.open == Some(id)
            && let Some(i) = all.iter().position(|m| *m == id)
        {
            self.show(all.get(i + 1).or(all[..i].last()).copied());
        }
    }
    /// Opens a message that has come back, if this is where it belongs.
    fn reopen(&mut self, id: u32) {
        if self.visible().contains(&id) {
            self.show(Some(id));
        }
    }
    fn delete(&mut self, id: u32) {
        self.leave(id);
        let Some(i) = self.messages.iter().position(|m| m.id == id) else { return };
        let gone = self.messages.remove(i);
        self.toasts.push(toast("Deleted").icon(icons::TRASH).undo(move |app: &mut Mail, _| {
            app.messages.insert(i.min(app.messages.len()), gone.clone());
            app.reopen(id);
        }));
    }
    fn archive(&mut self, id: u32) {
        let Some(from) = self.message(id).map(|m| m.place) else { return };
        self.leave(id);
        self.edit(id, |m| m.place = Place::Archive);
        self.toasts.push(toast("Archived").icon(icons::ARCHIVE).undo(move |app: &mut Mail, _| {
            app.edit(id, |m| m.place = from);
            app.reopen(id);
        }));
    }
    fn write(&mut self, cx: &mut Cx, reply_to: Option<u32>) {
        let mut draft = Draft::default();
        if let Some(m) = reply_to.and_then(|id| self.message(id)) {
            draft.to = format!("{}@example.com", m.from.to_lowercase().replace(' ', "."));
            draft.subject = format!("Re: {}", m.subject);
        }
        self.draft = Some(draft);
        cx.focus(if reply_to.is_some() { "body" } else { "to" });
    }
    /// Closes the draft. What was written can be brought back.
    fn discard(&mut self) {
        if let Some(draft) = self.draft.take().filter(|d| !d.body.is_empty()) {
            self.toasts.push(toast("Draft discarded").undo(move |app: &mut Mail, _| {
                // Unless there is another one by now.
                app.draft.get_or_insert(draft.clone());
            }));
        }
    }
    fn send(&mut self, cx: &mut Cx) {
        let Some(draft) = &mut self.draft else { return };
        draft.tried = true;
        if draft.to_error().is_some() {
            cx.focus("to");
            return;
        }
        let draft = self.draft.take().unwrap_or_default();
        self.messages.insert(
            0,
            Message {
                id: self.messages.iter().map(|m| m.id).max().unwrap_or(0) + 1,
                place: Place::Sent,
                from: draft.to,
                subject: draft.subject,
                body: format!("{}\n\n{}", draft.body, self.signature),
                when: "Now".into(),
                unread: false,
                flagged: draft.important,
            },
        );
        self.toasts.push(toast("Sent").kind(ToastKind::Success));
    }
}

pub fn view(app: &Mail, cx: &ViewCx) -> El<Mail> {
    let page = match app.place {
        Place::Settings => scroll_page(toolbar("Settings").window_bar(), settings(app, cx)).el(),
        _ => messages(app, cx),
    };
    // Another place starts without an open message.
    let place = bind!(app.place).and_then(|app, _| app.open = None);
    let page = if cx.is_compact() {
        let tabs = [Place::Inbox, Place::Flagged, Place::Settings]
            .map(|p| tab(p, p.icon(), p.name()).badge((p == Place::Inbox).then(|| app.unread())));
        tab_view(tabs, place, page).folds_on_scroll().el()
    } else {
        let item = |p: Place| sidebar_item(p, p.name()).icon(p.icon()).badge((p == Place::Inbox).then(|| app.unread()));
        let sections = [
            sidebar_section("Mailboxes", [Place::Inbox, Place::Flagged, Place::Sent, Place::Archive].map(item)),
            sidebar_section("App", [item(Place::Settings)]),
        ];
        split_view(sidebar(sections, place), page).shown(bind!(app.sidebar)).window_bar().el()
    };
    let page = page
        .sheet(app.draft.is_some(), |app: &mut Mail, _| app.discard(), || compose(app))
        .shortcut("cmd+n", |app: &mut Mail, cx| app.write(cx, None));
    window_frame(layers((page, toasts(&app.toasts, |app| &mut app.toasts)))).el()
}

fn messages(app: &Mail, cx: &ViewCx) -> El<Mail> {
    let sidebar = icon_button(icons::PANEL_LEFT, "Sidebar").on_press(|app: &mut Mail, _| app.sidebar = !app.sidebar);
    let write = icon_button(icons::SQUARE_PEN, "New message").on_press(|app: &mut Mail, cx| app.write(cx, None));
    let bar = toolbar(app.place.name()).leading((!cx.is_compact()).then_some(sidebar)).trailing(write);
    let search = search_field(bind!(app.query));

    let ids: std::rc::Rc<[u32]> = app.visible().into();
    let list = if ids.is_empty() {
        let nothing = match app.query.is_empty() {
            true => empty_state(app.place.icon(), "Nothing here"),
            false => empty_state(icons::SEARCH_X, "No results").message(format!("Nothing matches “{}”.", app.query)),
        };
        fixed_page(bar, nothing)
    } else {
        let id = |ids: &std::rc::Rc<[u32]>| {
            let ids = ids.clone();
            move |i: usize| ids[i]
        };
        let theme = cx.theme.clone();
        let (row, key, swipe) = (id(&ids), id(&ids), id(&ids));
        let list = lazy_list(ids.len(), move |app: &Mail, i| message_row(app, row(i), &theme.colors))
            .label("Messages")
            .separators()
            .selection_by_key(move |_, i| key(i), Binding::new(app.open, |app: &mut Mail, id, _| app.show(id)))
            .on_delete(|app, _| {
                if let Some(id) = app.open {
                    app.delete(id);
                }
            })
            .swipe_actions(move |_, i| {
                let id = swipe(i);
                vec![
                    swipe_action(icons::TRASH, "Delete")
                        .destructive()
                        .on_press(move |app: &mut Mail, _| app.delete(id)),
                    swipe_action(icons::ARCHIVE, "Archive").on_press(move |app: &mut Mail, _| app.archive(id)),
                ]
            });
        list_page(bar, list)
    };
    let open = app.open.and_then(|id| app.message(id));
    list_detail(list.pinned(search), open.map(|m| message_page(m, cx)), |app: &mut Mail, _| app.open = None)
        .empty(empty_state(icons::MAIL_OPEN, "No message selected"))
        .window_bar()
        .key(app.place)
}

fn message_row(app: &Mail, id: u32, k: &Colors) -> El<Mail> {
    let Some(m) = app.message(id) else { return ().el() };
    let from = text(&m.from).single_line();
    let from = if m.unread { from.semibold() } else { from };
    let flag = m.flagged.then(|| icon(icons::FLAG).size(13.0).filled().color(k.orange).access_label("Flagged"));
    let dot = m.unread.then(|| badge_dot().label("Unread").color(k.accent));
    let words = column((
        row((from.flex(1.0), flag, text(&m.when).footnote().secondary())).gap(6.0),
        text(&m.subject).subheadline().secondary().single_line(),
    ));
    row((dot.width(10.0), avatar(&m.from).ignore_pointer(), words.gap(2.0).items(Align::Stretch).flex(1.0)))
        .gap(10.0)
        .padding((14.0, 9.0))
        .context_menu(menu([
            menu_item("Reply").icon(icons::REPLY).on_select(move |app: &mut Mail, cx| app.write(cx, Some(id))),
            menu_item(if m.unread { "Mark as read" } else { "Mark as unread" })
                .icon(icons::MAIL)
                .on_select(move |app: &mut Mail, _| app.edit(id, |m| m.unread = !m.unread)),
            menu_item("Flag")
                .icon(icons::FLAG)
                .checked(m.flagged)
                .on_select(move |app: &mut Mail, _| app.edit(id, |m| m.flagged = !m.flagged)),
            menu_separator(),
            menu_item("Archive").icon(icons::ARCHIVE).on_select(move |app: &mut Mail, _| app.archive(id)),
            menu_item("Delete").icon(icons::TRASH).destructive().on_select(move |app: &mut Mail, _| app.delete(id)),
        ]))
}

fn message_page(m: &Message, cx: &ViewCx) -> PageView<Mail> {
    let id = m.id;
    let button = |icon, name: &str| toolbar_button(icon, name);
    let bar = toolbar(&*m.subject).trailing(toolbar_group((
        button(icons::REPLY, "Reply").hotkey("cmd+r").on_press(move |app: &mut Mail, cx| app.write(cx, Some(id))),
        button(icons::FLAG, if m.flagged { "Unflag" } else { "Flag" })
            .hotkey("cmd+shift+l")
            .on_press(move |app: &mut Mail, _| app.edit(id, |m| m.flagged = !m.flagged)),
        button(icons::ARCHIVE, "Archive").hotkey("cmd+shift+a").on_press(move |app: &mut Mail, _| app.archive(id)),
        button(icons::TRASH, "Delete").on_press(move |app: &mut Mail, _| app.delete(id)),
    )));
    let head = row((
        avatar(&m.from).size(44.0).ignore_pointer(),
        column((text(&m.from).headline(), text("To: me").footnote().secondary())).gap(2.0).flex(1.0),
        text(&m.when).footnote().secondary(),
    ));
    let attachment = m.body.contains("map").then(|| {
        let name = column((text("Route.pdf").headline(), text("2.4 MB").footnote().secondary())).gap(2.0);
        card(row((icon(icons::MAP).size(22.0).color(cx.theme.colors.accent), name)).gap(12.0))
            .label("Open Route.pdf")
            .on_press(|app: &mut Mail, _| {
                app.toasts.push("Opening Route.pdf");
            })
    });
    let body = column((head.gap(12.0), divider(), text(&m.body).selectable(), attachment));
    scroll_page(bar, body.gap(18.0).items(Align::Stretch).max_width(680.0).padding((0.0, 12.0)))
}

fn compose(app: &Mail) -> Sheet<Mail> {
    let error = app.draft.as_ref().and_then(Draft::to_error);
    let to = text_field(bind!(app.draft?.to)).label("To").placeholder("name@example.com").error(error);
    let subject = text_field(bind!(app.draft?.subject)).label("Subject").placeholder("Subject");
    let fields = column((
        // Enter goes on, as it would be a pity to send half a message.
        to.on_submit(|_, cx| cx.focus("subject")).key("to"),
        subject.on_submit(|_, cx| cx.focus("body")).key("subject"),
        text_editor(bind!(app.draft?.body)).label("Message").placeholder("Write something").min_lines(6).key("body"),
        toggle("Important", bind!(app.draft?.important)),
        row((
            spacer(),
            button("Cancel").on_press(|app: &mut Mail, _| app.discard()),
            button("Send")
                .prominent()
                .icon(icons::SEND)
                .hotkey("cmd+enter")
                .on_press(|app: &mut Mail, cx| app.send(cx)),
        )),
    ))
    .gap(12.0)
    .items(Align::Stretch);
    sheet(fields).title("New message").width(520.0)
}

fn settings(app: &Mail, cx: &ViewCx) -> El<Mail> {
    let look = [(None, "System"), (Some(Appearance::Light), "Light"), (Some(Appearance::Dark), "Dark")];
    let look = segmented(look, cx.settings.appearance)
        .label("Theme")
        .on_change(|_: &mut Mail, v, cx: &mut Cx| cx.set_appearance(v));
    column((
        section("Appearance", form_row("Theme", look)).footer("Changes apply right away."),
        section("Writing", form_row("Signature", text_field(bind!(app.signature)).label("Signature").width(200.0))),
    ))
    .gap(24.0)
    .items(Align::Stretch)
    .max_width(640.0)
}

fn sample() -> Vec<Message> {
    let long = "Hi,\n\nI walked the whole route on Sunday and it holds up better than we feared. The first \
        climb is steep, but the path is dry and the view from the top is worth every step.\n\nTwo things to \
        settle before we book: whether we stay by the lake or in the village, and who brings the stove. The \
        lake is quieter, the village has a bakery that opens at six.\n\nI attached the map with the water \
        points marked. Let me know by Thursday and I will call the hut.\n\nMaren";
    let new = |id, place, from: &str, subject: &str, when: &str, unread, body: &str| Message {
        id,
        place,
        from: from.into(),
        subject: subject.into(),
        body: body.into(),
        when: when.into(),
        unread,
        flagged: id == 2 || id == 5,
    };
    let mut all = vec![
        new(1, Place::Inbox, "Maren Holt", "The route for the long weekend", "9:41", false, long),
        new(2, Place::Inbox, "Tomás Rivera", "Invoice 2026-118", "9:12", true, "The invoice for November is attached."),
        new(3, Place::Inbox, "Library", "Two books are due on Friday", "8:30", false, "The Peregrine"),
        new(4, Place::Inbox, "Aiko Tanaka", "Re: Colours for the poster", "Yesterday", true, "I like the second one."),
        new(5, Place::Inbox, "Jonas Weber", "Dinner on Saturday?", "Yesterday", false, "Seven at ours. Bring nothing."),
        new(6, Place::Archive, "Railway", "Your ticket to Bergen", "12 Dec", false, "Coach 4, seat 32, window."),
        new(7, Place::Sent, "Maren Holt", "Re: Maps", "10 Dec", false, "Found them in the attic."),
    ];
    let names = ["Ines Duarte", "Weekly digest", "Paul Okafor", "Garden club", "Sofia Lind"];
    all.extend((0..25).map(|i| {
        let subject = format!("Notes from week {}", 48 - i);
        new(10 + i, Place::Inbox, names[i as usize % names.len()], &subject, "Last week", false, long)
    }));
    all
}

fn main() -> Result<(), AppError> {
    App::new(Mail::default(), view).title("Postbox").size(1160.0, 760.0).integrated_title_bar().run()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(w: f32, h: f32) -> Harness<Mail> {
        let mut h = Harness::with_size(Mail::default(), w, h, view).scale(2.0);
        h.settle();
        h
    }

    #[test]
    fn write_and_send() {
        let mut h = at(1160.0, 760.0);
        h.screenshot("mail");
        h.shortcut("cmd+n");
        h.settle();
        h.type_text("maren");
        h.click_label("Send");
        h.settle();
        h.screenshot("mail-compose");
        assert!(h.exists("Enter an email address"));
        assert_eq!(h.focused().unwrap().label, "To");
        h.key(NamedKey::End);
        h.type_text("@example.com");
        h.shortcut("cmd+enter");
        h.settle();
        assert!(h.state.draft.is_none() && h.exists("Sent"));
        assert_eq!(h.state.messages[0].from, "maren@example.com");
    }

    #[test]
    fn closing_a_draft_by_mistake() {
        let mut h = at(1160.0, 760.0);
        h.shortcut("cmd+r");
        h.settle();
        h.type_text("See you there.");
        h.key(NamedKey::Escape);
        h.settle();
        assert!(h.state.draft.is_none());
        h.run(20.0);
        h.shortcut("cmd+z");
        assert_eq!(h.state.draft.as_ref().unwrap().body, "See you there.");
    }

    #[test]
    fn on_a_phone() {
        let mut h = at(390.0, 780.0);
        h.screenshot("mail-phone-message");
        h.click_label("Back");
        h.settle();
        h.wheel(pt(200.0, 500.0), -160.0);
        h.settle();
        h.screenshot("mail-phone-list");
        assert_eq!(h.state.open, None);
    }

    #[test]
    fn delete_and_undo() {
        let mut h = at(1160.0, 760.0).dark();
        h.settle();
        h.screenshot("mail-dark");
        let before = h.state.messages.len();
        h.click_label("Delete");
        h.settle();
        // The next message is there, so that it can go on.
        assert_eq!(h.state.open, Some(2));
        h.click_label("Undo");
        assert_eq!(h.state.messages.len(), before);
        assert_eq!(h.state.open, Some(1));
        h.click_label("Tomás Rivera");
        // With the keyboard, the focus stays on the button.
        while h.focused().is_none_or(|n| n.label != "Delete") {
            h.key(NamedKey::Tab);
        }
        h.key(NamedKey::Space);
        h.settle();
        assert_eq!(h.state.open, Some(3));
        assert_eq!(h.focused().unwrap().label, "Delete");
    }

    #[test]
    fn searching_with_the_keyboard() {
        let mut h = at(1160.0, 760.0);
        h.key(NamedKey::ArrowDown);
        h.shortcut("cmd+f");
        h.type_text("week");
        h.key(NamedKey::ArrowDown);
        assert_eq!(h.state.open, Some(1), "the first of what was found");
    }

    #[test]
    fn deleting_with_the_keyboard() {
        let mut h = at(1160.0, 760.0);
        h.key(NamedKey::ArrowDown);
        assert_eq!(h.state.open, Some(2), "without a click first");
        h.click_label("Library");
        assert_eq!(h.state.open, Some(3));
        h.key(NamedKey::Delete);
        assert_eq!(h.state.open, Some(4));
        h.key(NamedKey::ArrowDown);
        assert_eq!(h.state.open, Some(5));
        // The last one leaves the one before it.
        h.key(NamedKey::End);
        let last = h.state.open;
        h.key(NamedKey::Delete);
        assert!(h.state.open.is_some() && h.state.open != last);
        h.key(NamedKey::ArrowUp);
        assert_eq!(h.focused().unwrap().label, "Messages");
    }
}
