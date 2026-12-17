# NibMD

NibMD is a keyboard-first Markdown editor for Linux. It opens documents in a formatted reading view and uses your installed Neovim for editing. On Omarchy, the reading view follows the active theme as it changes.

## Install from source

You need stable Rust with Cargo, GTK4 development libraries, pkg-config, and Neovim 0.12 or newer on PATH. On Arch, the relevant packages are `rust`, `gtk4`, `pkgconf`, and `neovim`.

From the project directory, install NibMD and register it in your app menu:

```sh
sh install.sh
```

Search for **NibMD** in your app menu. To run `nibmd notes.md` from a terminal, add `$HOME/.local/bin` to your PATH if needed.

## Browse Markdown files

Run `nibmd` to browse the current directory, or pass a directory such as `nibmd ~/Documents`. Use `j` / `k` or the arrow keys to select a file and Enter to open it. Press `/` to filter by path. Press Esc in READ to return to the list.

```sh
nibmd --list --depth 1 ~/Documents
nibmd --search "meeting notes" --include-hidden ~/Documents
nibmd notes.md
```

Listing and search skip hidden subdirectories by default. Use `--include-hidden` for one launch or set `include_hidden = true` in `${XDG_CONFIG_HOME:-$HOME/.config}/nibmd/config.toml` to include them by default.

## First edit

Open a Markdown file. Press `i` once to show its source, then press `i` again to start typing. Press Esc to return to source Normal mode, then type `:wq` and press Enter to save and quit. Press Esc twice after typing if you want to read the rendered result before saving.

See the [user guide](docs/user-guide.md) for navigation, saving, themes, and using your Neovim configuration.

## Development

```sh
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

On Arch, `bash tests/smoke.sh` runs an editing and save/undo smoke test using `gtk4-broadwayd` and clean Neovim. Use `NIBMD_SYSTEM=1 bash tests/smoke.sh` to run it with your regular Neovim configuration.
