# Overstory Controls

Rich, reusable controls for Overstory applications.

## Fence

This crate owns reusable control semantics, retained composition, accessibility,
and theme-aware default presentation; it explicitly does not own application
workflow, domain models, asynchronous execution, persistence, or networking.

Controls in this crate use only Overstory's public API. When a control needs a
reusable deterministic mechanism, that mechanism belongs in a separate
`understory_*` crate and remains independent from Overstory elements, input
events, templates, accessibility, and styling.

```rust
use overstory::{TextResources, Ui};
use overstory_controls::{StatusIndicator, install_default_styles};

let mut ui = Ui::with_text_resources(&TextResources::empty());
install_default_styles(&mut ui);
let root = ui.root();
let _status = ui.append(root, StatusIndicator::in_progress("Indexing workspace"));
```

One-shot contextual actions reuse Overstory's canonical button mechanics:

```rust
use overstory::{TextResources, Ui};
use overstory_controls::{ActionChip, install_default_styles};

let mut ui = Ui::with_text_resources(&TextResources::empty());
install_default_styles(&mut ui);
let root = ui.root();
let _retry = ui.append(
    root,
    ActionChip::new("Retry").on_activate(|_ui, _event| {}),
);
```

Keyed multi-select filters reuse canonical checkbox behavior while keeping
selection mechanics independent from the UI:

```rust
use overstory::{TextResources, Ui};
use overstory_controls::{
    FilterChipGroup, FilterChipOption, filter_chip_selected_keys,
    install_default_styles,
};

let mut ui = Ui::with_text_resources(&TextResources::empty());
install_default_styles(&mut ui);
let root = ui.root();
let filters = ui.append(
    root,
    FilterChipGroup::new("Filter by area")
        .item(FilterChipOption::new("backend", "Backend").selected(true))
        .item(("ui", "UI")),
);
assert_eq!(filter_chip_selected_keys(&ui, filters).unwrap(), ["backend"]);
```

Compound controls use scoped semantic-region authoring:

```rust
use overstory::{Text, TextResources, Ui};
use overstory_controls::{
    StructuredRow, StructuredRowChildUiExt, install_default_styles,
};

let mut ui = Ui::with_text_resources(&TextResources::empty());
install_default_styles(&mut ui);
let root = ui.root();
ui.with_child(root, StructuredRow::new(), |row| {
    row.primary(|primary| {
        primary.add(Text::new("Build documentation"));
    });
    row.metadata(|metadata| {
        metadata.add(Text::new("2 min"));
    });
});
```

Empty-content messaging keeps recovery actions as ordinary controls:

```rust
use overstory::{Button, TextResources, Ui};
use overstory_controls::{
    EmptyState, EmptyStateChildUiExt, install_default_styles,
};

let mut ui = Ui::with_text_resources(&TextResources::empty());
install_default_styles(&mut ui);
let root = ui.root();
ui.with_child(
    root,
    EmptyState::new("No deployments")
        .description("Create a deployment to see its status here."),
    |empty| {
        empty.actions(|actions| {
            actions.add(Button::new("Create deployment"));
        });
    },
);
```
