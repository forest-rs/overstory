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
