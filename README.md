<img src="https://raw.githubusercontent.com/kuiperbelt-dev/cosmic-ext-jotmark/main/res/dev.kuiperbelt.Jotmark.svg" alt="" width="96" align="right">

# Jotmark

A notes app that keeps your notes as Markdown files in a normal folder. Imports from Google Keep and syncs with Google Drive, Nextcloud or another WebDAV server.

[Manual](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/blob/main/docs/MANUAL.md) · [kuiperbelt.dev/jotmark](https://kuiperbelt.dev/jotmark/) · [What's new](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/blob/main/CHANGELOG.md)

![The Jotmark window with folders and tags, a list of notes, and an open note with a table and checkboxes](https://raw.githubusercontent.com/kuiperbelt-dev/cosmic-ext-jotmark/main/docs/images/main.png)

The files are Markdown, which is plain text with a few signs for headings, lists and links. Obsidian can open the same folder.

Drag a picture from your web browser, or text from any app, onto a note. Drop it on the cards or the list and it starts a new note. Drag a note or a picture out into another app.

View your notes as a list or as cards, give them colors, and put them in the order you like. Copy a reminder in [Listastic](https://github.com/kuiperbelt-dev/cosmic-ext-listastic) and paste it into a note: it stays live, so you can check it off there or here. Other apps can offer such cards too; [Scrap](https://github.com/kuiperbelt-dev/scrap) says how.

A desktop search that asks apps for matches, such as [Sextant](https://github.com/kuiperbelt-dev/cosmic-ext-sextant), finds your notes. `cosmic-ext-jotmark add` saves a note from a terminal or another program.

![Notes shown as cards in several colors](https://raw.githubusercontent.com/kuiperbelt-dev/cosmic-ext-jotmark/main/docs/images/cards.png)

## Install

For Pop!_OS, Ubuntu 24.04 or newer, Debian 13, and Fedora 44 and 45, on 64-bit Intel and AMD processors. Jotmark is made for COSMIC. Syncing needs a keyring for your password or Google sign-in, such as GNOME Keyring.

On Pop!_OS, Ubuntu and Debian, add my package source once, and you get updates with the rest of your system:

```sh
wget https://apt.kuiperbelt.dev/kuiperbelt-archive.deb
sudo apt install ./kuiperbelt-archive.deb
sudo apt update
sudo apt install cosmic-ext-jotmark
```

After that all my apps are in COSMIC Store too.

On Fedora:

```sh
sudo curl -Lo /etc/yum.repos.d/kuiperbelt.repo \
  https://dnf.kuiperbelt.dev/kuiperbelt.repo
sudo dnf install cosmic-ext-jotmark
```

To install without the package source, download the `.deb` from the [releases page](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/releases), open a terminal in that folder and run `sudo apt install ./cosmic-ext-jotmark_*_amd64.deb`. The Fedora `.rpm` is on the same page.

## First steps

Press Ctrl+N and type. The note saves itself, and is named after its first line. The first time, Jotmark also offers Super+Alt+N for Quick Note, a small window for writing something down from anywhere.

To sync with Google Drive, open Jotmark's settings, pick **Google Drive** and press **Connect**. Your browser opens for you to sign in.

To sync with Nextcloud, make an app password there under **Personal settings > Security**. Then open Jotmark's settings and enter the address (like `cloud.example.org`), your user name and that password. The manual has [every step](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/blob/main/docs/MANUAL.md#syncing) for both, and [the way from Google Keep](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/blob/main/docs/MANUAL.md#importing-from-google-keep).

| Key | Does |
|---|---|
| Ctrl+F | Search |
| Ctrl+D | Pin a note |
| Ctrl+K | Link to another note |
| Ctrl+Shift+L | Checklist item |
| Ctrl+Shift+M | Switch between the finished look and the Markdown |
| Ctrl+? | All keys |

## Known limits

- One Google Drive or server account, for one notes folder. It syncs while the Jotmark window is open.
- With Google Drive, Jotmark sees only the files it made. A file you add to its folder some other way does not sync.
- Google Keep is imported from an export, not synced.
- If you restore the synced folder from a backup, read [this part of the manual](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/blob/main/docs/MANUAL.md#restoring-from-a-backup) first.
- On an Apache server, if two computers upload the same note in the same instant, only the later one is kept.
- English only.

## Privacy and files

Jotmark doesn't collect anything. It connects to Google Drive or the server you add, and nowhere else. For Google Drive, see the [privacy page](https://kuiperbelt.dev/privacy/).

| Where | What |
|---|---|
| `Notes` in your Documents folder, or the folder you chose | Your notes. If yours are in `~/Notes`, they stay there |
| `~/.config/cosmic/dev.kuiperbelt.Jotmark/` | Settings |
| `~/.local/share/dev.kuiperbelt.Jotmark/sync/` | What was synced last |
| `~/.local/state/cosmic-ext-jotmark/` | Text that isn't saved in a note yet |

The sync password or Google sign-in is in your keyring. If you set up Super+Alt+N, run `cosmic-ext-jotmark keys remove` before you remove the package.

## Build it yourself

You need a current stable [Rust](https://rustup.rs) and these packages:

```sh
sudo apt install build-essential just pkg-config libxkbcommon-dev libwayland-dev
git clone https://github.com/kuiperbelt-dev/cosmic-ext-jotmark
cd cosmic-ext-jotmark
just build-release
sudo just install
```

Google Drive sync is in a build of your own only if you give it your own Google client, in `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`, when you build.

## Feedback and contributing

My apps don't phone home, so I only know what you tell me. What broke, what's missing, what gets on your nerves? [Send feedback](https://kuiperbelt.dev/feedback/) or open an [issue](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/issues). Tell me if you like something, too.

If you like to tinker, it's all here. Take Jotmark apart, build your own version, send me a pull request. [docs/DESIGN.md](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/blob/main/docs/DESIGN.md) explains how it works inside.

## License

[GPL-3.0-or-later](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/blob/main/LICENSE). The package includes some GPL-3.0-only code from COSMIC, so the package as a whole is GPL-3.0. [THIRD-PARTY-LICENSES.md](https://github.com/kuiperbelt-dev/cosmic-ext-jotmark/blob/main/THIRD-PARTY-LICENSES.md) lists everything built into it.

COSMIC is a trademark of System76, Inc. Jotmark is an independent project and is not affiliated with or endorsed by System76.

This project was written with substantial help from AI coding tools, and reviewed and tested by a human.
