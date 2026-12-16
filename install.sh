#!/bin/sh
set -eu

project_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
install_root="$HOME/.local"
applications_dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"

if cargo --version >/dev/null 2>&1; then
    cargo install --path "$project_dir" --locked --root "$install_root"
elif command -v mise >/dev/null 2>&1; then
    mise exec rust@stable -- cargo install --path "$project_dir" --locked --root "$install_root"
else
    printf '%s\n' 'Install stable Rust and Cargo, then run this script again.' >&2
    exit 1
fi

# Escape the program path for a quoted Exec argument in a desktop entry.
desktop_exec=$(printf '%s\n' "$install_root/bin/nibmd" |
    sed -e 's/\\/\\\\\\\\/g' -e 's/["$`]/\\\\&/g' -e 's/%/%%/g')
mkdir -p -- "$applications_dir"
NIBMD_DESKTOP_EXEC="$desktop_exec" awk '
    /^Exec=/ { $0 = "Exec=\"" ENVIRON["NIBMD_DESKTOP_EXEC"] "\" %f" }
    { print }
' "$project_dir/share/nibmd.desktop" > "$applications_dir/nibmd.desktop"

printf '%s\n' 'NibMD is installed. Search for NibMD in your app menu.'
