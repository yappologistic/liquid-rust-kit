# Components

Everything works with mouse, touch, keyboard and screen readers, in light and dark. Controls
take a binding (`bind!(app.field)`), or a plain value together with `.on_change(..)`.
`cargo doc --open -p liquid-rust` shows all options, and the gallery shows them live.

## Controls

| Component | Options worth knowing |
| --- | --- |
| `button(label)` | `.prominent()`, `.bordered()`, `.plain()`, `.destructive()`, `.icon(..)`, `.hotkey("cmd+s")`. Enter presses a prominent one in a sheet |
| `icon_button(icon, label)` | The label is for screen readers, and for whoever rests the pointer on it |
| `toggle(label, on)`, `checkbox(label, on)` | `.hide_label()`, `.mixed(..)` |
| `radio_group(choices, value)`, `segmented(choices, value)` | Choices are `(value, "Label")` or `(value, icon, "Label")` |
| `picker(choices, value)` | A menu to choose from |
| `slider(range, value)`, `range_slider(range, pair)` | `.step(..)`, `.ticks(..)`, `.icons(..)`, `.vertical()`, `.on_commit(..)` |
| `stepper(range, value)`, `rating(stars)` | `.show_value()`, `.half_steps()` |

## Text

| Component | Options worth knowing |
| --- | --- |
| `text(..)` | `.large_title()` to `.caption()`, `.bold()`, `.secondary()`, `.max_lines(..)`, `.truncate_middle()` for names of files, `.balanced()` for titles, `.spans(..)`, `.link(range, ..)`, `.highlights(ranges)` for what a search has found, `.selectable()` to let people copy it, `.as_heading()` for screen readers |
| `selection_area(content)` | Lets people select across several texts, such as a whole article |
| `icon(icons::HEART)`, `label(icon, text)` | `.size(..)`, `.weight(..)`, `.filled()`, `.color(..)` |
| `text_field(value)`, `secure_field(..)`, `search_field(..)` | `.placeholder(..)`, `.on_submit(..)`, `.error(..)`, `.max_length(..)`, and `.suggestions(options)` for a combo box |
| `text_editor(value)` | `.min_lines(..)`, `.max_lines(..)`, `.spans(..)` to style parts of it |
| `text_field` and `text_editor` | `.selection(bind!(app.selected))` to know and change what is selected, which also scrolls there, and `.highlights(ranges)` |

## Layout

`row`, `column`, `layers`, `wrap_row`, `grid`, `grid_columns`, `masonry`, `spacer`, `gap`, `divider`,
`scroll`, `card`, `safe_area`

`with_state(start, view)` holds state that only one place needs, such as whether something is
unfolded. `memo(data, view)` does not make a view again until the data changes.

## For any view

| To | Use |
| --- | --- |
| Set the size | `.width(..)`, `.height(..)`, `.size(w, h)`, `.min_width(..)`, `.max_width(..)`, `.min_height(..)`, `.max_height(..)`, `.fill_width()`, `.fill_height()`, `.fill()`, `.flex(share)` |
| Place it | `.padding(..)`, `.center()`, `.align(..)`, `.position_in(horizontal, vertical)`, `.offset(x, y)` |
| Decorate it | `.background(paint, radius)`, `.border(width, color, radius)`, `.glass(radius)`, `.glass_style(..)`, `.clip(radius)`, `.opacity(..)`, `.edge_blur(edge)`, and `.decor(..)` for shadows |
| Set the style inside | `.font(..)`, `.foreground(color)`, `.tint(color)`, `.control_size(..)`, `.appearance(..)`, `.direction(..)`, `.disabled(..)` |
| React | `.on_tap(..)`, `.on_double_tap(..)`, `.on_hover(..)`, `.on_files_dropped(..)`, `.shortcut("cmd+s", ..)`, `.context_menu(..)` |
| Drag it to another view | `.draggable(value)`, or `.draggable_with(value, preview)` for several things at once, and `.on_drop(..)`, `.on_drop_if(accepts, ..)` or, between the children of a column, `.on_drop_between(..)` where they land |
| Show something above it | `.sheet(..)`, `.popover(..)`, `.alert(..)`, `.action_sheet(..)`, `.tooltip(..)`, `.bottom_bar(..)` |
| Describe it to screen readers | `.access_label(..)`, or `.ignore_pointer()` for mere decoration. `cx.announce(..)` says something that the focus does not lead to |
| Keep its state while others come and go | `.key(id)` |

## Lists

| Component | Options worth knowing |
| --- | --- |
| `form(sections)`, `section(title, rows)` with a `.footer(..)`, `form_row(label, control)` | Settings and other forms |
| `list_row(title)` | `.subtitle(..)`, `.detail(..)`, `.icon_tile(..)`, `.chevron()`, `.trailing(..)` |
| `lazy_list(count, row)` | `.selection(..)`, `.selection_by_key(..)`, `.section_title(..)`, `.on_reorder(..)`, `.swipe_actions(..)` with `swipe_action(icon, label)`, `.on_end_reached(..)`, `.starts_at_end()` for conversations, `.on_refresh(..)`, `.type_to_select(..)` |
| `lazy_grid(min_width, gap, count, cell)` | A `lazy_list` with several cells in a line, and with the same options. As many fit as there is room for |
| `table(columns, count)`, `table_column(title, cell)` | `.sort(..)`, `.selection_by_key(..)`, `.row_menu(..)`, `.zebra()`, `.order(..)`, `.on_resize(..)`. Columns that sort need `.sortable()` |
| `outline(roots, children, row)` | A tree. `.expanded(..)`, `.selection(..)`, `.type_to_select(..)` |
| `disclosure(title, open, content)` | Folds away |

What is selected can be known in two ways. `selection` takes positions: an `Option<usize>` for
one row, or a `Selection` for several. `selection_by_key` takes something of your own, such as an
id: an `Option` or a `HashSet` of it. Use keys for rows that are sorted, filtered, added or
removed, so that the same things stay selected. An `outline` always works like that.

## Menus and dialogs

| Component | Options worth knowing |
| --- | --- |
| `menu([..])`, `menu_item(label)`, `menu_separator()`, `menu_header(label)` | `.icon(..)`, `.shortcut("cmd+n")`, `.checked(..)`, `.submenu(..)` |
| `menu_button(label, menu)`, `menu_bar(menus)`, `.context_menu(menu)` | On macOS, a `menu_bar` is at the top of the screen. Text fields bring their own context menu |
| `edit_menu()` | Undo, Cut, Copy, Paste and so on for the text that has the focus. `.and([..])` adds items |
| `.command_palette(open, command_palette(menus))` | Finds commands by typing, after Cmd+K or Ctrl+K. Takes the menus of a `menu_bar`. `.shortcut(..)`, `.placeholder(..)`, `.recent(..)` |
| `.sheet(open, dismissed, ..)`, `.popover(..)` | Sheets rise from the bottom in narrow windows. `.detents(..)`. `.sheet_for(item, ..)` and `.alert_for(item, ..)` are open while there is an item |
| `.alert(..)`, `.action_sheet(..)` | Built with `dialog(title)` |
| `toast(title)`, `toasts(..)` | `.undo(..)`, `.action(..)`, `.seconds(..)`, `.persistent()` |
| `.tooltip(text)` | For any view. Screen readers read it as the description |

## Navigation and windows

| Component | Options worth knowing |
| --- | --- |
| `split_view(sidebar, content)` | `.inspector(..)`, `.behind(..)`. Turns into a drawer in narrow windows |
| `.bottom_bar(bar)` | For pages and any other view: a bar that floats above the content, such as a player |
| `toolbar_group(buttons)`, `toolbar_button(icon, label)` | Buttons without room move into a menu |
| `sidebar(sections, selection)` of `sidebar_section(title, items)` and `sidebar_item(value, label)`, `tab_view(tabs, selection, page)` and `tab_bar(..)` of `tab(value, icon, label)` | `.badge(..)`, `.on_drop_if(accepts, ..)` for rows of a sidebar that take what is dragged to them, and for tab views `.folds_on_scroll()`, which makes room while reading on a phone-sized window |
| `navigation_stack(path, root, page)` | Goes back with a button, Alt+Left (Cmd+[ on macOS), a mouse or a swipe |
| `list_page(toolbar, lazy_list)` | `.pinned(..)`, `.margin(..)` |
| `list_detail(list, detail, back)` | `.empty(..)`, `.list_width(..)`, `.window_bar()` |
| `scroll_page(toolbar, content)`, `fixed_page(..)`, `toolbar(title)` | `.pinned(..)`, `.leading(..)`, `.trailing(..)`, `.inline_title()` |
| `window_frame(content)`, `window_controls()`, `title_bar(..)`, `window_drag_area(view)` | For windows without the system's title bar |

## Pickers

| Component | Options worth knowing |
| --- | --- |
| `calendar(dates)` | A `Date`, an `Option<Date>` or a `DateRange`. `.min(..)`, `.max(..)`, `.allow(..)`, `.marks(..)` |
| `date_picker(date)`, `time_picker(time)` | `.min(..)`, `.max(..)`, `.locale(..)`, `.minute_step(..)`. An `Option` may be empty: it has a button to clear it and a `.placeholder(..)` |
| `color_well(color)`, `color_panel(color)` | `.with_opacity()`, `.swatches(..)` |
| `wheel_picker(options, index)`, `time_wheel(..)`, `duration_wheel(..)`, `wheel_group(wheels)` | `.looping()`, `.rows(..)` |

`Date::today()` and `DateTime::now()` follow the time zone of the system.
`UtcOffset::set_local` replaces it, for apps with a setting of their own.
`"2026-03-01".parse::<Date>()` reads what `to_string()` writes.

## Indicators

| Component | Options worth knowing |
| --- | --- |
| `progress_bar(0.4)`, `indeterminate_bar()`, `spinner()`, `progress_ring(..)` | `.label(..)`, `.show_percent()` |
| `gauge(range, value)`, `goal_rings(goals)` | `.colors(..)` |
| `bar_chart(values)`, `line_chart(values)` | `.series(names)`, `.stacked()`, `.area()`, `.colors(..)`, `.format(..)` |
| `donut_chart(parts)`, `sparkline(values)` | `.format(..)`, `.colors(..)` |
| `badge(3)`, `badge_dot()`, `chip(label)`, `kbd("cmd+k")` | `.over(view)`, `.on_remove(..)` |
| `avatar(name)`, `avatar_stack(..)`, `image(..)` | `.image(..)`, `.status(..)`, `.aspect_ratio(..)` |
| `empty_state(icon, title)`, `skeleton()`, `skeleton_text(3)`, `skeleton_circle(40.0)` | `.message(..)`, `.action(..)` |
| `page_dots(count, index)` | |

Charts take a name and a number for each bar or point, or an array of numbers for several
series: `bar_chart([("Mon", [3.0, 1.0]), ("Tue", [5.0, 2.0])]).series(["Done", "Added"])`. NaN
leaves a gap. Values show when pointing, with a finger or with the arrow keys, and new ones move
into place.
