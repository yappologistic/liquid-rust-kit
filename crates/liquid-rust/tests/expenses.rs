//! The expenses example: a form, a table, a list and undo, working together.

use liquid_rust::*;

#[allow(dead_code)]
#[path = "../examples/expenses.rs"]
mod example;
use example::{Book, Page, samples};

fn book(w: f32, h: f32) -> Harness<Book> {
    let today = Date::new(2026, 3, 12).unwrap();
    Harness::with_size(Book::new(today, samples(today)), w, h, example::view).scale(2.0)
}

#[test]
fn looks_expenses() {
    for (name, w, h, look, direction) in [
        ("light", 1040.0, 760.0, Appearance::Light, LayoutDirection::LeftToRight),
        ("dark", 1040.0, 760.0, Appearance::Dark, LayoutDirection::LeftToRight),
        ("rtl", 1040.0, 760.0, Appearance::Light, LayoutDirection::RightToLeft),
        ("narrow", 390.0, 760.0, Appearance::Light, LayoutDirection::LeftToRight),
    ] {
        let mut h = book(w, h);
        h.settings(Settings { appearance: Some(look), direction: Some(direction), ..Default::default() });
        h.settle();
        h.screenshot(&format!("expenses-overview-{name}"));
        h.update(|app| app.page = Page::Expenses);
        h.settle();
        h.screenshot(&format!("expenses-list-{name}"));
        h.click_label("New expense");
        h.type_text("no");
        h.settle();
        h.screenshot(&format!("expenses-form-{name}"));
    }
}

#[test]
fn an_expense_is_checked_added_and_undone() {
    let mut h = book(1040.0, 760.0);
    h.shortcut("cmd+n");
    h.settle();
    h.click_label("Save");
    h.settle();
    assert_eq!(h.focused().unwrap().label, "Payee", "goes to the first field that is wrong");
    h.screenshot("expenses-form-errors");
    h.type_text("noo");
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Enter);
    h.click_label("Save");
    assert_eq!(h.focused().unwrap().label, "Amount");
    h.type_text("12,5");
    h.key(NamedKey::Enter);
    h.settle();
    let new = h.state.expenses.last().unwrap();
    assert_eq!((h.state.expenses.len(), new.payee.as_str(), new.cents), (49, "Noodle bar", 1250));
    h.shortcut("cmd+z");
    assert_eq!(h.state.expenses.len(), 48);
    h.click_label("Redo");
    assert_eq!(h.state.expenses.len(), 49);
}

#[test]
fn expenses_are_found_sorted_and_deleted() {
    let mut h = book(1040.0, 760.0);
    h.update(|app| app.page = Page::Expenses);
    h.click_label("Amount");
    let cents = |app: &Book| app.rows.iter().map(|i| app.expenses[*i].cents).collect::<Vec<_>>();
    assert!(cents(&h.state).is_sorted() && h.state.rows.len() == 48);
    h.click_label("Search");
    h.type_text("miramar");
    h.settle();
    assert_eq!(h.state.rows.len(), 6);
    let row = h.nodes().into_iter().find(|n| n.role == accesskit::Role::Row && n.label.contains("Miramar")).unwrap();
    h.right_click(row.rect.center());
    h.click_label("Delete");
    h.settle();
    assert_eq!((h.state.rows.len(), h.state.expenses.len()), (5, 47));
    h.shortcut("cmd+f");
    h.type_text("m");
    assert!(h.exists("Expense deleted"));
    h.shortcut("cmd+z");
    assert_eq!(h.state.query, "miramar", "the field comes first");
    h.click_label("Undo");
    assert_eq!(h.state.rows.len(), 6);
    h.settle();
    assert!(!h.exists("Expense deleted"), "that is no longer true");
}
