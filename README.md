<img src="res/dev.kuiperbelt.Jotmark.svg" alt="" width="96" align="right">

# Jotmark

Write it down before you forget it. Just a simple note-taking app with some cloud syncing, and your notes are ordinary text files in a folder, so you'll never be stuck with it.

[Manual](docs/MANUAL.md) · [kuiperbelt.dev/jotmark](https://kuiperbelt.dev/jotmark/) · [What's new](CHANGELOG.md)

![The Jotmark window with folders and tags, a list of notes, and an open note with a table and checkboxes](docs/images/main.png)

The files are Markdown, which is plain text with a few signs for headings, lists and links. Obsidian can open the same folder. You can bring your notes over from Google Keep, and sync them with Nextcloud or another WebDAV server.

View your notes as a list or as cards, give them colors, and put them in the order you like. Copy a reminder in [Listastic](https://github.com/kuiperbelt-dev/cosmic-ext-listastic) and paste it into a note: it stays live, so you can check it off there or here. Other apps can offer such cards too; [Scrap](https://github.com/kuiperbelt-dev/scrap) says how.

![Notes shown as cards in several colors](docs/images/cards.png)

## Install

Add my package source once, and you get updates with the rest of your system:

```sh
curl -LO https://apt.kuiperbelt.dev/kuiperbelt-archive.deb
sudo apt install ./kuiperbelt-archive.deb
sudo apt update
sudo apt install cosmic-ext-jotmark
```

After that all my apps are in COSMIC Store too.

If you'd rather not add it, download the `.deb` from the [releases page](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/releases), open a terminal in the folder it's in, and run:

```sh
sudo apt install ./cosmic-ext-jotmark_*_amd64.deb
```

On Fedora:

```sh
sudo curl -Lo /etc/yum.repos.d/kuiperbelt.repo \
  https://dnf.kuiperbelt.dev/kuiperbelt.repo
sudo dnf install cosmic-ext-jotmark
```

It's for Pop!_OS, Ubuntu 24.04 or newer, Debian 13, and Fedora 44 and 45, on 64-bit Intel and AMD processors. Jotmark is made for COSMIC. Syncing needs a keyring for your password, such as GNOME Keyring.

## First steps

Press Ctrl+N and type. The note saves itself, and is named after its first line. The first time, Jotmark also offers Super+Alt+N for Quick Note, a small window for writing something down from anywhere.

To sync with Nextcloud, make an app password there under **Personal settings > Security**. Then open Jotmark's settings and enter the address (like `cloud.example.org`), your user name and that password. The manual has [every step](docs/MANUAL.md#syncing), and [the way from Google Keep](docs/MANUAL.md#importing-from-google-keep).

| Key | Does |
|---|---|
| Ctrl+F | Search |
| Ctrl+D | Pin a note |
| Ctrl+K | Link to another note |
| Ctrl+Shift+L | Checklist item |
| Ctrl+Shift+M | Switch between the finished look and the Markdown |
| Ctrl+? | All keys |

## Known limits

- Live cards of reminders need Listastic to be open.
- One server account, for one notes folder. It syncs while the Jotmark window is open.
- Google Keep is imported from an export, not synced.
- If you restore the synced folder from a backup, read [this part of the manual](docs/MANUAL.md#restoring-from-a-backup) first.
- On an Apache server, if two computers upload the same note in the same instant, only the later one is kept.
- English only.

## Privacy and files

Jotmark doesn't collect anything. It connects to the server you add and nowhere else.

| Where | What |
|---|---|
| `Notes` in your Documents folder, or the folder you chose | Your notes. If yours are in `~/Notes`, they stay there |
| `~/.config/cosmic/dev.kuiperbelt.Jotmark/` | Settings |
| `~/.local/share/dev.kuiperbelt.Jotmark/sync/` | What was synced last |
| `~/.local/state/cosmic-ext-jotmark/` | Text that isn't saved in a note yet |

The sync password is in your keyring. If you set up Super+Alt+N, run `cosmic-ext-jotmark keys remove` before you remove the package.

## Build it yourself

You need a current stable [Rust](https://rustup.rs) and these packages:

```sh
sudo apt install build-essential just pkg-config libxkbcommon-dev libwayland-dev
git clone https://github.com/kuiperbelt-dev/cosmic-ext-jotmark
cd cosmic-ext-jotmark
just build-release
sudo just install
```

`tools/build-deb.sh` makes the `.deb`. Run it on Ubuntu 24.04 with Rust installed; it gets the rest with `apt`.

There is also a Flatpak manifest:

```sh
flatpak-builder --user --install --force-clean --install-deps-from=flathub \
  target/flatpak flatpak/dev.kuiperbelt.Jotmark.yml
```

After a change to `Cargo.lock`, make a new `flatpak/cargo-sources.json` with [flatpak-cargo-generator](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo).

## Feedback and contributing

My apps don't phone home, so I only know what you tell me. What broke, what's missing, what gets on your nerves? [Send feedback](https://kuiperbelt.dev/feedback/) or open an [issue](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/issues). Tell me if you like something, too.

If you like to tinker, it's all here. Take Jotmark apart, build your own version, send me a pull request. [docs/DESIGN.md](docs/DESIGN.md) explains how it works inside.

## License

[GPL-3.0-or-later](LICENSE). The package includes some GPL-3.0-only code from COSMIC, so the package as a whole is GPL-3.0. [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md) lists everything built into it.

COSMIC is a trademark of System76, Inc. Jotmark is an independent project and is not affiliated with or endorsed by System76.

This project was written with substantial help from AI coding tools, and reviewed and tested by a human.
