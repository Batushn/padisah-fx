# Vendored libraries

Two of the libraries that open the plugin windows, with small changes so that files can be dropped on a plugin.

| Folder | From | Licence |
| --- | --- | --- |
| `baseview` | [RustAudio/baseview](https://github.com/RustAudio/baseview) at `9a0b42c` | MIT or Apache-2.0 |
| `egui-baseview` | [BillyDM/egui-baseview](https://github.com/BillyDM/egui-baseview) at `ec70c3f` | MIT |

Changes in `baseview`:

- `src/x11/drag_n_drop.rs` is new: the receiving side of XDND, so Linux takes dropped files too. A window with a window inside that takes drops hands the messages on to it.
- `src/x11/event_loop.rs`, `window.rs`, `xcb_connection.rs`: the atoms, the `XdndAware` property and the calls into that file.
- `src/win/drop_target.rs`, `src/macos/view.rs`: the position of a drag is in the window's own coordinates.
- `Cargo.toml`: no examples, no workspace.

Changes in `egui-baseview`:

- `src/window.rs`: dragged and dropped files reach egui as `hovered_files` and `dropped_files`, pasted text arrives as `Event::Paste`.

The other revision of `baseview` that nih-plug's standalone wrapper asks for is replaced by this one as well.
