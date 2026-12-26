# Jotmark

Jotmark is a notes app for the COSMIC desktop. Each note is a Markdown file in a folder that Obsidian can open as a vault.

![The Jotmark window](docs/images/main.png)

## What it does

- Folders and tags in a sidebar, and a note list with the pinned notes first.
- Make, rename, move and delete folders, and move notes between them. Links keep working.
- A rich view with drawn checkboxes, tables and pictures, and a Markdown view for editing.
- `[[links]]` between notes. Renaming a note updates the links to it.
- Search over titles and text.
- Quick Note, a small window that saves into the Quick Notes folder when closed.
- Import from a Google Keep export.
- Sync with a WebDAV folder on your own server.
- Deleted notes stay in Recently deleted until you empty it.

The [manual](docs/MANUAL.md) explains each of these.

## Install

Download the `.deb` from the
[releases page](https://github.com/prestonbrown/cosmic-ext-jotmark/releases), then:

```sh
sudo apt install ./cosmic-ext-jotmark_*.deb
```

The package is built for x86_64 on Ubuntu 24.04, and also installs on Debian 13. Sync needs a keyring for the
password, such as GNOME Keyring.

## Sync with Nextcloud

In Nextcloud, make an app password under Personal settings > Security. Then in Jotmark, open Settings (Ctrl+,) and
enter your Nextcloud's address (such as `cloud.example.org`), your user name and that password. Your notes go in
the `Notes` folder there. The [manual](docs/MANUAL.md#syncing) has the steps in full.

## Keys

| Key | Does |
| --- | --- |
| Ctrl+N | New note |
| Ctrl+F | Search |
| Ctrl+D | Pin or unpin |
| F2 | Rename |
| Ctrl+K | Link to a note |
| Ctrl+Shift+L | Checklist item |
| Ctrl+Shift+M | Markdown view |
| Ctrl+, | Settings |
| Ctrl+? | All keyboard shortcuts |

Super+Alt+N opens Quick Note once you set it up, from the line the app shows on first start, from Settings, or with `cosmic-ext-jotmark keys install`.

## Where data is kept

- Notes: `~/Notes`, or the folder chosen in Settings.
- Settings: `~/.config/cosmic/io.github.prestonbrown.cosmic_ext_jotmark/`.
- Sync state: `~/.local/share/io.github.prestonbrown.cosmic_ext_jotmark/sync/`.
- The record for undoing the shortcut, and drafts of quick notes that are not saved yet: `~/.local/state/cosmic-ext-jotmark/`.
- The sync password: the system keyring.

## What it connects to

Only the WebDAV server you add in Settings. Without one it makes no network connection. Web links in notes open in your browser when you click them.

## Known limits

- One WebDAV account, for one notes folder.
- Sync runs while the Jotmark window is open.
- The rich view is for reading and ticking boxes. Text is typed in the Markdown view.
- A sync conflict shows the two versions as Markdown text.
- On an Apache WebDAV server, two computers that upload the same note in the same instant keep only the later one.
- Sync can miss a restore from a backup that leaves out its hidden marker files. See [the manual](docs/MANUAL.md#restoring-from-a-backup).
- Google Keep is imported from an export, once or again later. It is not synced.

## Building

You need Rust 1.93 or newer, `just`, `pkg-config`, `libwayland-dev` and `libxkbcommon-dev`.

```sh
cargo build --release
cargo test --workspace
target/release/cosmic-ext-jotmark [--vault FOLDER]
```

`sudo just install` copies the built program and its files into `/usr`. `tools/build-deb.sh` builds the package
on Ubuntu 24.04. The scripts in `tools/` that open a window need `vdesk`, a virtual desktop that is not part of
this repository.

### Flatpak

```sh
flatpak-builder --user --install --force-clean --install-deps-from=flathub target/flatpak flatpak/io.github.prestonbrown.cosmic_ext_jotmark.yml
```

The sandbox has network access (sync), `~/Notes`, read access to the COSMIC settings (theme) and its own settings folder; another notes folder is granted by the file chooser.

After changing `Cargo.lock`, regenerate `flatpak/cargo-sources.json` with
[flatpak-cargo-generator](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo):
`flatpak-cargo-generator Cargo.lock -o flatpak/cargo-sources.json`.

## License

GPL-3.0-or-later. Third-party licenses are listed in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
