use liquid_rust::*;

use crate::{Gallery, card, cards};

#[derive(Default)]
pub struct State {
    sheet: bool,
    popover: bool,
    alert: bool,
    actions: bool,
    by_name: bool,
    favourite: bool,
}

fn say(app: &mut Gallery, what: &str) {
    app.toasts.push(toast(what).kind(ToastKind::Success));
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.overlays;
    let arrange = menu([
        menu_header("Arrange by"),
        menu_item("Name")
            .selected(s.by_name)
            .shortcut("cmd+1")
            .on_select(|a: &mut Gallery, _| a.overlays.by_name = true),
        menu_item("Date")
            .selected(!s.by_name)
            .shortcut("cmd+2")
            .on_select(|a: &mut Gallery, _| a.overlays.by_name = false),
        menu_separator(),
        menu_item("Share").icon(icons::SHARE).submenu(menu([
            menu_item("Copy link").icon(icons::LINK).on_select(|a, _| say(a, "Link copied")),
            menu_item("Email").icon(icons::MAIL).on_select(|a, _| say(a, "Sent")),
        ])),
        menu_item("Delete").icon(icons::TRASH).destructive().on_select(|a: &mut Gallery, _| a.overlays.alert = true),
    ]);
    let photo = menu([
        menu_item("Favourite")
            .icon(icons::HEART)
            .checked(s.favourite)
            .on_select(|a: &mut Gallery, _| a.overlays.favourite = !a.overlays.favourite),
        menu_item("Duplicate").icon(icons::COPY).on_select(|a, _| say(a, "Duplicated")),
        menu_separator(),
        menu_item("Delete").icon(icons::TRASH).destructive().on_select(|a: &mut Gallery, _| a.overlays.alert = true),
    ]);
    let colors = [0x1F4E79, 0x2F7F83, 0xB8752F].map(Color::hex);
    let menus = card(
        "Menus",
        cx,
        column((
            wrap_row(
                10.0,
                (
                    menu_button("Arrange", arrange),
                    button("Commands").on_press(|a: &mut Gallery, _| a.finding = true),
                    icon_button(icons::INFO, "Help").tooltip("Tooltips wait a moment, then follow you quickly"),
                    icon_button(icons::BELL, "Alerts").tooltip("Like this"),
                ),
            ),
            text("Right-click, or rest a finger here")
                .callout()
                .foreground(Color::WHITE)
                .center()
                .height(110.0)
                .background(Gradient::diagonal(&colors), 16.0)
                .context_menu(photo),
        ))
        .gap(14.0)
        .items(Align::Stretch),
    );
    let dialogs = card(
        "Dialogs",
        cx,
        wrap_row(
            10.0,
            (
                button("Sheet").on_press(|a: &mut Gallery, _| a.overlays.sheet = true),
                button("Popover").on_press(|a: &mut Gallery, _| a.overlays.popover = true).popover(
                    s.popover,
                    |a: &mut Gallery, _| a.overlays.popover = false,
                    || {
                        popover(
                            column((
                                text("Popovers").headline(),
                                text("They point at what they belong to.").secondary(),
                            ))
                            .width(210.0),
                        )
                    },
                ),
                button("Alert").on_press(|a: &mut Gallery, _| a.overlays.alert = true),
                button("Actions").on_press(|a: &mut Gallery, _| a.overlays.actions = true),
            ),
        ),
    );
    let toasts = card(
        "Toasts",
        cx,
        wrap_row(
            10.0,
            (
                button("Success").on_press(|a: &mut Gallery, _| say(a, "Saved")),
                button("With action").on_press(|a: &mut Gallery, _| {
                    let t = toast("Photo deleted").icon(icons::TRASH).action("Undo", |a, _| say(a, "Restored"));
                    a.toasts.push(t);
                }),
                button("Error").on_press(|a: &mut Gallery, _| {
                    a.toasts.push(toast("No connection").message("Trying again soon").kind(ToastKind::Error));
                }),
            ),
        ),
    );
    cards(vec![menus, dialogs, toasts])
        .sheet(s.sheet, |a: &mut Gallery, _| a.overlays.sheet = false, || {
            sheet(
                column((
                    text("Sheets sit in the middle of wide windows. In narrow ones they rise from the bottom and can be dragged away.").secondary(),
                    button("Done").prominent().on_press(|a: &mut Gallery, _| a.overlays.sheet = false).fill_width(),
                ))
                .gap(18.0)
                .items(Align::Stretch),
            )
            .title("A sheet")
        })
        .alert(s.alert, |a: &mut Gallery, _| a.overlays.alert = false, || {
            dialog("Delete this photo?")
                .message("It is removed from all your devices.")
                .destructive_action("Delete", |a: &mut Gallery, _| say(a, "Deleted"))
                .cancel("Keep")
        })
        .action_sheet(s.actions, |a: &mut Gallery, _| a.overlays.actions = false, || {
            dialog("Move 3 photos")
                .action("To an album", |a: &mut Gallery, _| say(a, "Moved"))
                .action("To the archive", |a: &mut Gallery, _| say(a, "Archived"))
                .cancel("Cancel")
        })
}
