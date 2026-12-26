# Jotmark changelog

## 0.1.1 (2026-12-26)

- Connecting to Nextcloud is easier: type its address, such as cloud.example.org, or paste it from your
  browser, then your user name and an app password. Notes go in a folder called Notes there.
- Changed or removed your app password? Press **Sign in…** and type the new one. No need to remove the account.
- With Nextcloud, fixed: two changes to a note within one second could leave another computer with the older
  one, and later write it over the newer.
- Double-clicking an entry in a menu no longer closes the app.
- After a refused password, sync tries only a few more times, further and further apart. Trying every
  half minute could get your computer blocked by Nextcloud.
- Clearer messages when a server's certificate is not trusted or the server is in maintenance.
- Changes merged from another computer are listed without Markdown symbols.
- Can be built as a Flatpak. There, you add a Quick Note key yourself in COSMIC Settings, and changes other
  programs make in a folder you chose show up within a few seconds.

## 0.1.0 (2026-12-25)

- First version. A notes app that keeps every note as a Markdown file in a folder that Obsidian can open.
- Folders and tags in a sidebar, pinned notes, and search over titles and text.
- Make, rename, move and delete folders, and move notes between them.
- A rich view with checkboxes, tables and pictures, and a Markdown view for typing.
- `[[links]]` between notes. Renaming a note updates the links to it.
- Quick Note, a small window that saves what you type when you close it, with an optional Super+Alt+N shortcut.
- Import from a Google Keep export.
- Sync with a WebDAV folder on your own server. Sync asks before deleting many files, and keeps both
  versions when a line changed in two places.
- Deleted notes stay in Recently deleted until you empty it.
