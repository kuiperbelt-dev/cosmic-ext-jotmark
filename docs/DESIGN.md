# Jotmark: design

How Jotmark stores, searches, syncs, edits and imports notes.

## Storage

- A **vault** is a folder. A note is `Title.md`, a folder is a folder. Only `.md` files are notes. Names that start
  with a dot (`.obsidian`, `.trash`, temporary files) are never indexed.
- **Frontmatter** is kept as raw lines. The app reads `pinned` and `tags`; setting `pinned` edits or adds that one
  line, and clearing it removes the line (and the fences, if nothing else is left). Every other key, comment, order
  and line ending comes back unchanged.
- **Writes** go to a hidden temporary file in the same folder, then rename over the target.
- **Deleting** moves the file to `.trash/` in the vault, which is Obsidian's own trash folder. A deleted folder's
  notes go there one by one and its other files into a folder of its name; `.trash/.origins` records where each came
  from.
- **Folders** are renamed or moved on disk as a whole. Links and picture paths that would then lead elsewhere are
  rewritten.
- **Title** is the first `# ` heading outside code, else the file name. A note the app created is named `Untitled`;
  once it has a title the file is renamed after it, once. A note that was named by someone is never renamed.
- **Preview** is the first line of text after the title, with the Markdown syntax removed.

## Index and search

`notes_core::Vault` keeps every note's fields and text in memory. Search matches every word of the query in the
title or the text, case-insensitively, title matches first, then newest first. There is no full-text index; at the
size of a folder of notes the scan takes microseconds.

## Outside edits

A watcher (inotify through `notify`) reports changes under the vault. The vault re-reads the path and reports only
changes to the text, pin or tags, so the app's own saves cause nothing. If the open note changed outside and the
editor has no unsaved typing, the editor reloads. If it has, the typing stays, and at the next save the other
version is kept as `Title (conflict YYYY-MM-DD).md` next to it, with a message.

## Sync

`notes-sync` keeps one SQLite database per account and folder at `~/.local/share/<app id>/sync/<account>-<folder>.db`
(removing the account deletes it): for every synced
file the remote ETag, a SHA-256 and, for notes, the full base text (compressed); open conflicts; a journal; and both
inputs of every merge for 30 days. A run lists the remote, scans the folder (a file whose size and time match its base
is not read again) and settles each path from (base, local, remote): one side changed takes it, both changed merge,
a clash keeps the other version as `Title (conflict DATE).md` and lists the note under Conflicts. Writes to the
server carry `If-Match` or `If-None-Match: *`, so a change made in between is never overwritten; the next pass sees it.
A delete on the other side moves the local file to `.trash`; a delete on the server moves the file into
`.notes-trash/<date time id>/` there, kept 30 days, or deletes it where the server refuses `MOVE`. Dot files and
folders are never synced.

A file missing from one side counts as deleted only when the run can trust that side:

- **The folder is the one the database was made with.** A hidden `.notes-sync` file in the folder holds an id that
  the database records. A database that meets another folder is reset, so that run only merges: it copies each side's
  files to the other and deletes nothing. An empty folder in its place (a drive that is not mounted) stops sync and
  asks; "Download notes" fills it from the server. A missing folder is never made again.
- **Neither folder went back in time.** The folder's marker and a hidden `.notes-sync-remote` on the server each hold
  an id and a generation. A run that changes anything raises the local generation at its end, and raises the server's
  before its first write there and after its last; the database keeps the last of each it saw. A server marker with
  another id, a lower generation or none at all (a restore from backup, another folder at the address) stops sync and
  asks; so does a local marker with a lower generation (the folder restored). "Merge both sides" runs once as a pure merge:
  nothing is deleted or written over, and a note that differs keeps the newer side's text with the other in a
  conflict copy. After a server restore the server gets a new id, so every other device asks once too. A database
  older than its folder only merges, without asking.
- **Every folder was read in full.** A folder here or on the server that cannot be listed, or a file that cannot be
  read, is reported and left alone; nothing below it counts as gone. A server reply must hold the folder itself and
  nothing outside it; when a reverse proxy serves the folder under another path, that path is learned from the reply.
- **The deletions are few.** More than 5 on one side that are also more than a fifth of the synced files or more
  than 25, a side that lost every file, or a subfolder that lost all of two or more files, stop the run before it
  changes anything. Deletions in the last 24 hours count with the run's own, so a slow leak asks too. The user sees
  the list and picks Keep files (each goes back to the side that lost it) or Delete files (exactly those; the 24-hour
  count starts again). A rename or move does not count. A file renamed here that the server still has
  unchanged pairs with a new file of the same content, and the server's is moved. Where the choice matters, because an
  edit would follow it (the server's copy was edited, or the move was made on the server), a pair is taken only if
  neither file could be any other of that name and content; where several could, and for blank files, the folder's
  other files settle it (`Work/` became `Job/`), or nothing is paired. A move found on the server is made here with any
  edit made to the file, and never over another. When both sides renamed it, the server's name stands. A folder that a move from the
  server empties is removed here, only while it holds nothing at all. No folder outside the server trash is deleted on
  the server: `DELETE` takes everything inside with it, and another device may have just put a file there.
- **The server reported every entry.** An entry of a listing whose properties the server refused is unknown, never a
  file; nothing at or below it counts as gone. ETags compare without `W/`, quotes or a `-gzip`/`-br` suffix, and a
  file whose revision moves on every read is reported as not synced instead of the run reading "Synced".
- **Names match across forms.** A server name that is a local name in another Unicode form (NFC against NFD) is the
  same file. Local names that differ only in case, on a server that kept only one, are reported and left alone.

On the first run, and weekly after, the engine writes `.notes-probe` on the server with conditions that cannot hold. A server that
carries them out ignores `If-Match` (rclone 1.60 does); for it, each write checks the file's ETag first, and a change
found then is merged or kept as a conflict copy. A file the server refuses (quota, size, lock, a 403) is listed under
Settings > Sync and the run goes on; only being offline or a refused sign-in on the folder stops it. Plain `http://`
is refused except to this computer, and TLS trusts the system's certificates.

Connecting takes a WebDAV folder's address as it is. For Nextcloud it also takes the server's address or one
copied from the browser, asks who signed in, and syncs `Notes` (made if missing) or the folder the browser
showed, never the top of the account. After a refused sign-in the timer tries again after 1, 5, 30 and 120
minutes and then leaves it to Sync now: Nextcloud slows, then refuses, a computer that keeps failing. Sign
in… takes a new password for the same account: it is tried against the folder, and only one the server takes
replaces the old one in the keyring. The account and its sync database stay.

What servers do differently:

- **A server that ignores `If-Match`** may also write an upload straight into the file: rclone 1.60 keeps half a file
  when the connection drops, and removes the old one when its disk is full. For such a server every upload goes to a
  hidden `.notes-upload-<time>-<nonce>` name and is moved into place. A listing removes such a file after a day.
- **Nextcloud** keeps a file's ETag through every write within one second, so before writing over a file the
  client waits until the server's clock has left that second; an overwrite that comes back with the revision
  it replaced is sent again a second later, whatever the clock in the server's replies says. A save by
  another program in the same second keeps the revision too: it is noticed when it changes the file's size,
  and otherwise the devices keep the older version until the file changes again, and the next write from one
  of them replaces it. It stores names in composed Unicode form.
- **Apache `mod_dav`** marks a file's ETag weak for a second after a write, and a weak one fails `If-Match`.
  A write refused for that reason waits and asks again. It redirects a folder address without its `/`, so
  folder requests end in one, and no request follows a redirect.
- **Apache checks a condition when a write starts, not when it lands.** Two devices writing one note in the same
  instant both succeed, and the later one stands. No client can see this.

`tools/real-servers.sh` runs two devices against rclone, Apache, or a server of your own.

A merge or conflict writes in three places (local file, server, database). It is journaled first, and the next run
finishes or drops it; a test stops a run after every single write and checks nothing is lost or doubled. Changes
waiting to upload are the difference between the folder and the database, so they survive a restart.

The editor keeps its own base (`BaseStore`, the text it last read or wrote). When a save finds the file changed
outside, it merges the two with the same three-way merge and only keeps a conflict copy when they clash.

The password is in the Secret Service (`oo7`), filed under the app id and an account id made from the server and
user; the settings hold only the address, user and folder. The engine runs on a worker thread after each save (2 s
later) and every 30 s; the window keeps only what the last run reported.

## Editor

A note opens in the rich view (`src/rich.rs`, built from `notes_core::blocks`): drawn checkboxes, tables, pictures and
links. Text is typed in the Markdown view (Ctrl+Shift+M), since the text editor cannot hide characters or vary the font
size. A conflict shows the clashing lines as Markdown text.

The Markdown view is libcosmic's iced `text_editor` over the Markdown source, with a highlighter that styles each line from
`notes_core::markdown::spans`: headings and bold in bold, markers dimmed, links and tags in the accent color, code in
the monospace font, checked items dimmed. The frontmatter is not shown; it stays with the open document and is written
back around the editor text. Enter continues a list or checklist item and ends the list on an empty item.
Ctrl+Shift+L turns a line into a checklist item and back; Ctrl+Enter checks and unchecks the item under the cursor.
Typing pauses for a second, then the note saves; switching notes, quitting and closing the window save at once.

## Quick Note

A second process with a window of fixed size, which COSMIC floats. It reads the settings and never writes them, and
saves by making one new file under `Quick Notes` without replacing any, so the main window can be open. It saves when
the window closes, on SIGTERM and when the compositor goes away. The text is also kept as a locked draft in the state
folder while the window is open. A draft left by a crash, or one the notes folder refused, becomes a note the next time
either window opens on that folder.

## Google Keep import

`notes_core::keep` reads a Takeout zip or folder. Entry names are never used as paths to write to; names that leave
the archive and links are refused; files, sizes and totals are bounded. Each note carries `keep: <creation time>` in
its frontmatter, and an identity found anywhere in the vault, Recently deleted included, is not imported again.
A note found in two exports side by side is taken once, as last edited. A note whose picture the notes folder refuses
is left out whole, so a later import can bring both.
