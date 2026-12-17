# NibMD user guide

## Open a document

Launch NibMD from your app menu if you installed its desktop entry, or run it from a terminal:

```sh
nibmd notes.md
nibmd "$HOME/Documents/Draft chapter.md"
```

To open another file from the editor, enter source Normal mode and use `:e other.md`.

## Browse and search

With no arguments, NibMD lists Markdown files in the current directory and up to five levels of subdirectories. A directory argument starts browsing there. Use `--list` to explicitly open the browser, `--depth 0` to search only the starting directory, or `--search` to start with a filter. Use `nibmd --help` for the full command syntax. The browser shows the active depth next to the directory path.

```sh
nibmd
nibmd --list --depth 2 "$HOME/Documents"
nibmd --search "meeting notes" "$HOME/Documents"
```

Search matches a case-insensitive substring in the relative path. The browser uses the same theme palette as READ.

Listing and search skip subdirectories whose names start with a dot. Dot-prefixed Markdown files in scanned directories still appear, and you can browse a hidden directory directly by passing its path.

Use `--include-hidden` to include hidden subdirectories for one launch. To include them by default, create `${XDG_CONFIG_HOME:-$HOME/.config}/nibmd/config.toml` with this setting.

```toml
include_hidden = true
```

| Keys | Action |
| --- | --- |
| `j` / `k` or ↓ / ↑ | Move through the results. |
| Ctrl+J / Ctrl+K or Ctrl+N / Ctrl+P | Move through the results, including while editing the search. |
| `gg` / `G` | Jump to the first or last result. |
| Ctrl+D / Ctrl+U | Move down or up half a page. |
| `/` or Ctrl+F | Focus the search field and select its text. |
| `i` | Focus the search field with the cursor at the end. |
| Esc or ↓ in search | Focus the results. |
| Enter | Open the selected result in READ. |
| Space, `q`, `q` | Quit from the results list. |

Esc from READ returns to the same list with your filter and selection preserved. From READ VISUAL, the first Esc cancels the selection. If the document has unsaved edits, Neovim prompts you before returning to the list.

## Read and edit

The footer shows the current mode, filename, cursor position, and a dot when the buffer has unsaved changes.

| From | Keys | Result |
| --- | --- | --- |
| READ | `j` / `k`, `h` / `l`, `w` / `b` | Move by line, character, or word. Arrow keys work too. |
| READ | `gg` / `G` | Go to the start or end of the document. |
| READ | `v`, `V`, Ctrl+V | Start character, line, or block selection in the reading view. |
| READ VISUAL | `y` / Esc | Copy the selection or cancel it and return to READ. |
| READ | `yy` | Copy the current Markdown line. |
| READ | `i` | Open the Markdown source in Normal mode. |
| Source Normal | `i` | Enter Insert mode and start typing. |
| Source Insert or Visual | Esc | Return to source Normal mode. |
| Source Normal | Esc | Return to READ in a single Markdown window. |
| Source Normal | `yy`, `p`, `u` | Copy a line, paste, or undo. |
| Source Normal | `v`, `V`, Ctrl+V | Select by character, line, or block. |

In READ, the first editing key opens the source and is consumed. This applies to keys such as `a`, `o`, `d`, `/`, and `:`. For example, press `/` twice from READ to start a search, or press it once from source Normal. Your Neovim mappings may change what a key does in source mode.

## Copy in READ

Press `viwy` to copy the word under the cursor, or `Vjy` to copy two lines. These use Neovim’s Visual mode and your configured mappings. The system clipboard and Neovim register receive the Markdown, including hidden formatting. Other Visual commands can edit the buffer.

To copy displayed text without hidden Markdown, drag across the text and press Ctrl+C. Embedded widgets such as tables and diagrams are skipped.

## Save and close

Run these commands from source Normal mode and press Enter:

| Command | Action |
| --- | --- |
| `:w` | Save the current file. |
| `:w filename.md` | Write the buffer contents to another file. |
| `:wq` | Save and quit the current window. |
| `:q` | Close the current window. Neovim prompts or reports an error if there are unsaved changes. |
| `:q!` | Close the current window and discard its unsaved changes if the buffer is being abandoned. |

From READ, type `::w` to save or `::wq` to save and quit. The first colon opens the source. Closing the GTK window asks Neovim to confirm when there are unsaved changes.

## Appearance and keymaps

Put settings in `${XDG_CONFIG_HOME:-$HOME/.config}/nibmd/`. If you used the old Nib build, NibMD reads each settings file from the old `nib/` directory when the corresponding file is missing from `nibmd/`.

NibMD follows the active Omarchy palette in READ and uses GTK colors as a fallback. Set `theme = "system"` to follow the desktop, or choose `"light"` or `"dark"` for a fixed palette. To customize the reading view, create `style.toml`:

```toml
theme = "dark"
body_font = "serif"
body_px = 18
width_ch = 72

[dark]
background = "#09090b"
foreground = "#fafafa"
muted = "#27272a"
muted_foreground = "#a1a1aa"
border = "#27272a"
link = "#fafafa"
```

Colors can also be set under `[light]`. Restart NibMD after editing `style.toml`. Changes to the active Omarchy palette are picked up while the app is running.

NibMD starts the `nvim` on your PATH with its normal configuration, including LazyVim if installed. For extra bindings specific to NibMD's Markdown buffers, create `keymaps.lua` in the same configuration directory:

```lua
vim.keymap.set("i", "jk", "<Esc>", { buffer = true, silent = true })
```

Only use configuration and open projects you trust, as you would when starting Neovim directly.

## Markdown preview

READ renders headings, lists and task lists, quotes, links, images, footnotes, and pipe tables. Label a code fence with its language to get syntax highlighting. Use a `mermaid` fence for a diagram, `$...$` for inline LaTeX math, and `$$...$$` for a display equation. Mermaid diagrams use the reading view’s palette and update when the theme changes. Images can use local paths relative to the Markdown file or embedded PNG data. [See examples in TEST.md](../TEST.md)

Beginning-of-file frontmatter appears in a syntax-highlighted block. Use `---` for YAML or `+++` for TOML.

## Troubleshooting

- **The app does not launch.** In a desktop terminal, run `nvim --version` and verify that it is at least 0.12. Run `nibmd notes.md` from the same terminal to see startup errors.
- **The footer stays in source mode.** READ requires a Markdown buffer in Normal mode with one regular window. Close other splits or check the filetype with `:set filetype?`.
- **Copying in source mode stays inside Neovim.** `yy` and `p` use Neovim's registers. Where a clipboard provider is available, use `"+yy` to copy to the system clipboard and `"+p` to paste from it.
- **A diagram or equation appears as source.** Check its Mermaid or LaTeX syntax. The preview shows the source when the renderer cannot display it.
- **Source mode has limited mouse editing, input method composition, and grid styling.**

## Uninstall

For a Cargo installation made with the command in the README:

```sh
cargo uninstall --root "$HOME/.local" nibmd
```

If you installed the desktop entry manually, remove `nibmd.desktop` from your user applications directory. If you installed NibMD through a pacman package named `nibmd`, use `sudo pacman -R nibmd`. Your documents and user settings are kept.
