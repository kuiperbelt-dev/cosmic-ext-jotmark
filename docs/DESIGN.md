# Jotmark: design

How Jotmark stores, searches, syncs, edits and imports notes.

## Storage

- A **vault** is a folder. A note is `Title.md`, a folder is a folder. Only `.md` files are notes. Names that start
  with a dot (`.obsidian`, `.trash`, temporary files) are never indexed.
- **The person's own order** is `.jotmark-order` in the folder of notes: one path per line, top first
  (`notes_core::order`). No note is written for it, and it is read tolerantly. Renames and moves in the app change its
  lines. A note renamed by another program keeps its place when the old and new path are reported together and the text
  is the same. A line whose note is gone stays, so a restored note returns to its place. A note without a line is added
  on top.
- **Frontmatter** is kept as raw lines. The app reads `pinned`, `color` (`notes_core::color`) and `tags`; setting `pinned` or `color` edits or adds that one
  line, and clearing it removes the line (and the fences, if nothing else is left). Every other key, comment, order
  and line ending comes back unchanged.
  Lines between two `---` at the top are frontmatter only if they look like it (`looks_like_front`): keys, their
  indented lines and lists, comments and blank lines. Otherwise they are text between two rules, and part of the body.
- **Writes** go to a hidden temporary file in the same folder, then rename over the target.
- **Deleting** moves the file to `.trash/` in the vault, which is Obsidian's own trash folder. A deleted folder's
  notes go there one by one and its other files into a folder of its name; `.trash/.origins` records where each came
  from.
- **Folders** are renamed or moved on disk as a whole. Links and picture paths that would then lead elsewhere are
  rewritten.
- **Title** is the first `# ` heading outside code, else the file name. A note the app created is named `Untitled`;
  once it has a title the file is renamed after it, once. A note that was named by someone is never renamed.
  A note made with New in this run is also named after a first line of plain text, with either editor
  (`Desk::made`, `Vault::name_after_title`). That happens when the line is finished (another line follows it) or the
  note is left (`App::name_left`), and the same goes for a heading in such a note. Until then it is saved as
  `Untitled`. `Untitled` files from before wait for a heading. Links are not rewritten.
  With the new editor on, a first line of plain text is the title in the list, in search and in Recently deleted,
  also without a `#` (`Page::listed_as`). It has to be the very first line below the frontmatter, and no list item,
  check box, quote, table, picture, card or rule. The new editor draws that line as a title
  (`first_line_is_title`). The setting changes no file and not where a link leads.
  A note with pictures whose file name says nothing (`Untitled`, or a web address) is listed under its first text, else
  as "Picture" or "Pictures" (`Vault::titled`). Its file is not renamed. A web address alone names no file.
- **Links to notes** (`Vault::resolve_link`) lead, in any case, to the note with that path below the folder of notes,
  else to one with that file name or that `# ` heading. Neither of the two goes before the other: a note in the folder
  of the linking note wins, then the first by path. Only a link that would lead nowhere goes by a first line of plain
  text, in the same way, and by no first line that has a link to a note itself. The `[[` list offers the titles that
  the note list shows. It writes the title, or the file name or path when the title has signs that end a link, is
  longer than 100 characters, or leads to another note (`Vault::link_to`).
- **Rename** changes the file's name and every link to the note. Where the list shows a first line of plain text, the
  dialog has that line, and the line becomes the new name (`Vault::name_to_edit`, `rename::name_first_line`). A line
  with links or looks, or longer than 100 characters, stays, and the name gets a line above it. A `# ` heading follows
  when it reads as the file's old name.
- **Empty notes.** A note that was made in this run and never held text goes when it is left. One that was emptied, or
  that was empty before, stays in the list (`Desk::never_written`).
- **Preview** is the first line of text after the title, with the Markdown syntax removed. A card's line shows the
  card as last heard of.

## Reading Markdown

One reader, `vendor/markdown-text`: the text half of the editor component `cosmic-ext-markdown`, without window code.
`notes_core::reading` is the only module that asks it, so the list, the search, the tags, the links and the drawn note
agree with an editor made from the same component. Both copies in `vendor/` are written by the component's
`tools/copy-to.sh` and never edited; `tools/copy-to.sh APP --check` tells whether they still match. An editor has to use
`reading::SYNTAX`.

Reading never writes. Only a rename, a move, a merge and what the user does to a note change its file.

| What | Where | Reads |
|---|---|---|
| Title, preview, checklist count, `#tags` | `markdown::Page`, called by `vault`, `trash`, `quick`, `keep` | lines and pieces |
| Search | `Vault::search` | the text as written, and `Page::parted_words` for words that Markdown splits (`foo\_bar`) |
| Line under a search result | `vault::snippet` | `Page::plain_lines` |
| Rename and move of notes, folders and pictures, pictures of restored notes | `rename::rewrite_links` | places of links and pictures; the frontmatter line by line |
| Title that follows a rename | `rename::retitle`, `rename::name_first_line` | the first heading, or the first line |
| Drawn note, deleted notes, conflicts | `blocks::blocks`, `blocks::inline`, drawn by `src/rich.rs` | lines and pieces |
| Pictures of the open note, cards | `blocks::Block::Image`, `blocks::Block::Scrap` in `src/app/images.rs`, `src/app/scrap.rs`, `src/cards.rs` | whole lines |
| Colors of the Markdown view | `markdown::spans` through `src/highlight.rs` | one line, and the open code fence |
| Checklist keys, Enter in a list | `markdown::toggle_check`, `toggle_checklist`, `continue_list` in `src/app.rs`, `src/editing.rs`, `src/quick.rs` | one list item |
| "Merged: ..." lines, boxes in a merge | `markdown::plain`, `checklist_parts` in `notes-sync/src/merge.rs` | one line |
| `[[` list | `links::open_link_query` in `src/app/ops.rs` | what stands before the caret |

The command line and the server side of sync read no Markdown.

Keep import writes text so that it looks as it did in Keep: `reading::as_text` puts a backslash before each sign that
would be a mark, and `as_text_line` also before one that would begin a heading, quote, rule, code or table. Web
addresses, links, `#tags` and list items stay what they are. The new name in a heading goes through `as_text` too.

A file path (`C:\` or `\\server`, up to the next space) keeps its backslashes on show. `as_text` leaves it as it is unless
a sign in it would be a mark: then it is written so that it is no path and looks the same, `C:\a\(*b*)` as
`C\:\a\\(\*b\*)`.

Jotmark's own, unknown to the component:

- **Pictures.** `![[a.png]]`, `![[a.png|300]]`, `![words](a.png)`, `![words|300](a.png)` and `![](a.png)`. A line of its own is drawn; in the
  list a picture is its name or its words. In the middle of a line the drawn note shows what the editor shows.
  A double click on a drawn picture asks cosmic-ext-previewer to show its file (`src/previewer.rs`), or hands the file
  to `xdg-open` when no previewer answers; on the lower right corner it gives the picture its own size instead. In the
  old editor's rich view a single click edits the line only once the time for a second click is up.
- **Cards**, `blocks::scrap_link`: a line that is only a `scrap://` link. Its title drops every backslash before a sign.

## The open note's text

`text::NoteText` is what the app asks of an open note: text, caret, undo, a change from outside, links, pictures and
cards. Two editors are under it: `TwoPage`, the drawn note with a source view beside it, and `OnePage`, the component
`cosmic-ext-markdown`, chosen by **Settings > Editor > New editor** (`new_editor`, on by default).

The new editor has two views, both in the View menu: Formatted, the default, where no Markdown sign is on show, and
Markdown (Ctrl+Shift+M), the exact text. The component's option to show signs beside the caret stays off. Where signs are
hidden, the start of a line is before its first letter and not at byte 0 (`starts_line`, `src/text/one_page.rs`), and
the caret is only where it is seen.

- `App::change` is the one way to edit: it marks the note and schedules the save. Saving, held text, history, merging
  and sync do not know which editor is up.
- The new editor holds the bytes of the body as they are in the file, line endings too. Opening a note never writes it.
- Every note keeps its scroll place while the app runs, and opens at its top the first time. With the new editor it keeps
  its caret too, and the last 20 notes that were open their undo (`Desk`). A note that
  comes back is compared with its file first, and a changed file is taken in as one step.
- Switching the setting carries over unsaved text. The steps of undo stay behind.
- A note that was only opened has no place to write yet: with the new editor a paste, a picture, a card or a drop beside
  the text becomes a paragraph at its end, and commands go to its end. A click, a key or the keyboard in the text makes
  a place.
- Enter does not part a picture, a card or a link that is on show as text: the line ends behind it, in both editors
  (`links::place_for_enter`). The names for `[[` are offered to someone who types or asks for them, never to a caret
  that comes along.
- The keyboard goes back to the list, the note or the search field it was in after Pin, Settings and the entries of
  the menu (`Keyboard`, `src/app/dialogs.rs`). Only what the person does moves it: not a toast that goes, a finished sync
  or import, or a changed file. While a dialog, the drawer, the tags or a folder's name field is open, or the search box
  has the keyboard, it stays. Edit > Select all is there only while the person is in the text.
- `src/app/page.rs` handles the editor's messages, `src/page_view.rs` draws its bar, menus and dialog.
- Links open for `http` and `https`, with the new editor also `mailto` and `tel` (`address::to_open`). Of a
  `mailto` address only `to`, `cc`, `bcc`, `subject` and `body` are handed on, never files to attach.

The rows of the note list are built and laid out only when something they show has changed (`src/kept.rs`,
`App::list_key`), so a letter costs the same with one note and with thousands. A row that shows something new needs it
in `list_key`. The rows come in stretches of 50; one out of view is not asked about frames and keys.

`src/app/random_tests.rs` writes at random through `App::update` with both editors, with refused saves, outside
changes and switching, and compares files and screen (`JOTMARK_ROUNDS=N` for more). The window checks in `tools/` run
with the new editor, and with the old one when `NEW_EDITOR=0` is set; the unit tests
likewise with `JOTMARK_TEST_EDITOR=old`. `tools/e2e-page.sh` is its own check, `tools/measure-page.sh` measures.

## Index and search

`notes_core::Vault` keeps every note's fields and text in memory. Search matches every word of the query in the
title or the text, case-insensitively, title matches first, then newest first. There is no full-text index: with 5,000
notes a search takes about 1 ms, or about 20 ms when every note is a result (`cargo run --release -p notes-core
--example speed`).

## Searches from elsewhere

`cosmic-ext-jotmark search-provider` answers `org.gnome.Shell.SearchProvider2` as
`dev.kuiperbelt.Jotmark.SearchProvider` (`src/searching.rs` over `crates/search-provider`, which knows nothing of
Jotmark). The bus starts it; it opens no window and ends after three idle minutes. It indexes the notes folder of the
settings with the same `Vault` and search as the window, keeps the index current with the watcher, and writes nothing.
The window's autosave is how typed text reaches it. Unsettled conflict copies, which the window keeps out of its
results, are listed here: only sync's records know them.

A result's id is a hash of the note's path and title, so a new note under a freed name is another one. Opening a result
is a second start of the app (`open-note ID`, `search WORD...`), which libcosmic hands to the window that is open. It is
started in a systemd scope of its own, so that stopping the provider leaves it running.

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
folders are never synced, except the order file (below).

### Google Drive

The window's part is `src/app/drive.rs`. One account at a time: Google Drive or a server, told apart by
`config.sync_drive`. The refresh token is in the keyring only, under the account id `google-drive`, and is stored again
when a run changed it. The provider's folder id and path-to-id map (`Provider::state`) are kept in the account's
database by the engine, so they go with the account. Each file's id is also written before its base
(`Provider::file_state`), so a run that never ends leaves no synced file unknown; the save at the end of a run takes
those entries in. While Drive syncs one notes folder, another folder is offered only
to remove that account. A debug build takes `JOTMARK_TEST_GOOGLE=http://127.0.0.1:port`
as the token and API address; a release build reads no such variable.

The Drive calls, the keyring and the sign-in are the shared crates `google-drive` and `google-signin` (kept in
cosmic-ext-parts, copied into `vendor/`). Neither knows anything about Jotmark.

Sign-in is OAuth for desktop apps with a redirect to
`127.0.0.1`, PKCE and `state`, asking for `drive.file` only, so Jotmark sees only the files it made. A file put into
the folder from the Drive website or another program is not seen. The client id and secret are build-time environment
variables (`GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`); a build without them has no Google sign-in.

`notes_sync::drive` keeps the notes in one folder, "Jotmark", in My Drive. It is found by its remembered id, else by a
private mark on it (so it may be renamed), else by name, which gives it the mark.

- **Two files with one name.** Drive allows it. The one created first (the lowest id on a tie) keeps the name; each
  other one is renamed on Drive to `Title (1).md` and up, so both sync and neither is left out. Folders that share a
  name read as one, and new files go into the oldest. A `/` in a name becomes `-`.
- **Revision** is `md5Checksum`: a rename or a view leaves it, a change of content does not.
- **A listing is not trusted on absence.** A known file that a listing lacks is asked for by id. It counts as gone
  only when Drive says it is not found, trashed or outside the folder; if Drive does not say, the path is left alone.
  The provider's ids by path are kept between app starts for this.
- **Writes.** Drive documents no conditional write. The file is looked at again just before its content goes up, and
  afterwards its revision history is read: content saved in between is marked to be kept (Drive hands out an older
  revision only then) and becomes `Title (conflict DATE).md`. If that fails, it stays in the version history.
- **Deleting** moves to Drive's trash, not to `.notes-trash`. A note trashed or moved out of the folder on Drive moves
  to the local `.trash`, under the deletion rules below.
- **Calls.** A known file is read by its id, not searched for. An idle run makes two calls, a new note three. The top
  folder is looked at once a run, and folder ids are remembered for the run.
- The changes feed answers whether anything changed; if so the folder is listed in full. Google Docs and shortcuts
  are passed over. Rate limits and server errors are waited out a few times. Once Drive says the storage is full, no
  more content goes up until the next listing.

### Both remotes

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
  count starts again). A rename or move does not count. Neither does an `Untitled` note that the app has named once it
  had a title, often with more words in it by then: a new file in the same folder begins with the text last synced for
  the `Untitled` one, and each file stands for one note (`safety::named`). A note that was empty or shorter than 10
  characters at the last sync can begin like any other, so at most 5 of those in 24 hours are taken for named on each
  side; the others count as deletions. A file renamed here that the server still has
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

A merge or conflict writes in three places (local file, server, database). It is journaled first, and the next run
finishes or drops it; a test stops a run after every single write and checks nothing is lost or doubled. Changes
waiting to upload are the difference between the folder and the database, so they survive a restart.

The editor keeps its own base (`BaseStore`, the text it last read or wrote). When a save finds the file changed
outside, it merges the two with the same three-way merge and only keeps a conflict copy when they clash.

The password is in the Secret Service (`oo7`), filed under the app id and an account id made from the server and
user; the settings hold only the address, user and folder. The engine runs on a worker thread after each save (2 s
later) and every 30 s; the window keeps only what the last run reported.

The order file is the one dot file that syncs, in a step of its own after the notes (`engine/order.rs`). No rule about
deletions, renames or conflicts sees it. It is never deleted on either side: a side without it gets the other's. When
both sides changed it, they are joined (`Order::merge`): the order of the side that moved notes, this computer's if it
did, with what only the other has put in.

## Order of the list

**View > Newest first** or **My order** (`config.my_order`). In My order there are no date headings; pinned notes are a
group of their own, ended by a line. A drag switches to My order. The first order file is the order of Newest first; a
later drag starts from the file as it is.

Each row and card is a `sorting::Spot`: it says where a dragged note would land and draws the line there, from one
shared state that the drop reads too. A drag does not cross the edge of the pinned notes. Within 40 px of the upper or
lower edge the page scrolls 12 px every 16 ms. Search results, Recently deleted and Conflicts are not reordered.

## Cards

The list can be shown as cards (`config.cards`). The sidebar stays, and one scrolling grid (`src/grid.rs`) takes the
room of the list and the editor. Columns follow the width, each at least 220 px wide, and every card goes into the
shortest column so far. Trash and Conflicts stay a list.

Only the cards near the visible part are built. The height of a built card is kept by what it shows, so placing
thousands of them is cheap; the ones not yet built count with an estimate. `view` reads no file: a card is made from
the index (`src/note_cards.rs`), and pictures are read and made small on other threads, at most two at a time, with
the last 100 kept (`src/app/card_layout.rs`).

A clicked card opens the ordinary editor pane in a box over the grid. Closing it saves as leaving a note does.

## The old editor

This is the editor of a note when **New editor** is off. Quick Note always has the new one.

A note opens in the rich view (`src/rich.rs`, built from `notes_core::blocks`): drawn checkboxes, tables, pictures and
links. Text is typed in the Markdown view (Ctrl+Shift+M), since the text editor cannot hide characters or vary the font
size. A conflict shows the clashing lines as Markdown text.

The Markdown view is libcosmic's iced `text_editor` over the Markdown source, with a highlighter that styles each line from
`notes_core::markdown::spans`: headings and bold in bold, markers dimmed, links and tags in the accent color, code in
the monospace font, checked items dimmed. The frontmatter is not shown; it stays with the open document and is written
back around the editor text. Enter continues a list or checklist item and ends the list on an empty item.
Ctrl+Shift+L turns a line into a checklist item and back; Ctrl+Enter checks and unchecks the item under the cursor.
Typing pauses for a second, then the note saves; switching notes, quitting and closing the window save at once.

## Other apps' things

Jotmark is a host for the cards of `vendor/scrap-core` (its `docs/FORMAT.md`).

- In the file a thing is one line holding only a link: `[Buy milk](scrap://org.example.Todo/milk)`. The text is the
  title when it was pasted, with the card's value after a colon (`[Total: \$4,310.00](...)`). Nothing else is
  written, and no change to a card rewrites the note. The same link inside
  a longer line is an ordinary link.
- The rich view draws the line as a card (`src/card_view.rs`) from what the owning app says: one line with its
  check box, title and first time, and an arrow that shows the rest. The Markdown view shows the link.
- A card pasted while typing is drawn at once, and the next key goes on in the text below it. Where the person chose
  the Markdown view, that view stays.
- Markdown on the clipboard is taken only when it has a card in it: other programs offer it with their own escapes and
  line breaks, and their plain text is the better copy.
- Text copied or cut in the Markdown view has each card written out for other apps, `Buy milk (Dec 26, 7:00 PM)`, and
  keeps the link for notes (`text/markdown`). One card alone is copied as the card.
- A pasted or dropped card is untrusted: only its link and title are taken. Controls act only on the app in the
  link. A card without a link pastes as its text.
- The open note's things are followed, at most 50 (`src/app/scrap.rs`). Controls work only while the app answers.
  A watch that could not start is tried again when a note is opened or the window gets the keyboard.
- A check box, a choice or a day shows at once and goes back if the app does not do it. While the app asks its person,
  the card shows its old state and says that the app is waiting.
- A progress bar with an `id` is a slider: it follows the pointer, and the app is told when it is let go. A release
  that ends such a drag is no click on what lies under the pointer.
- A card shows its value with its title. A picture is decoded away from the window's thread, two at a time, and only up to 16 MB unpacked. A countdown draws again
  when its words change, once a minute, and only while its card is on show. While the app is away the card says since
  when it was true, and its controls are off.
- **Paste from another app** (`src/app/paste_card.rs`): the types that installed apps accept, from their `.desktop`
  files, never text or pictures. **Edit, Paste as Card** asks for any accepted type, wherever the caret is. A refusal is
  shown and the plain text pasted. The entry is always enabled, and says so when there is nothing to make a card of.
- **Make it a card** (`src/app/card_offer.rs`): Ctrl+V pastes what it would without any app: one copied cell is its
  text, a range its table. When the clipboard also has a type that points at a thing that exists already (the
  spreadsheet link), an installed app accepts it, and a table format (SYLK) says that cells were copied and not words
  of a text document, a toast offers **Make it a card**. No app is asked before the
  button is pressed, so its refusals show only then, and the pasted text stays.
  - The card replaces what was pasted, as its own step of undo.
  - No offer where the paste shares a line with other text, or is in a block of code: a card needs a line of its own.
  - When the pasted text, or text above it, has changed since, the card goes below the caret's line.
  - Undoing the paste takes the offer away.
  - A copied card, and a copied sound file, still become cards at once.
- **A late paste** (`src/app/landing.rs`, `src/pending.rs`) goes where it was asked for when the text is unchanged since,
  and before what was typed right there. After any other change it goes to the caret and replaces nothing. It never goes
  into another note; a message says so.
- **A paste takes what a drop takes** (`cosmic_ext_parts::transfer::paste`): the same formats, order and limits, with
  text ahead of pictures. With no note open it begins one, once the clipboard has something a note can hold.
- **The clipboard's owner may never answer.** It is another program. The clipboard is read only for a paste, away
  from the window's thread (`src/clip_read.rs`). Such a read gives up after ten seconds without a new byte, and a
  message says that nothing was pasted. A read on the window's thread (Ctrl+Shift+V, the toolkit's text fields) gives up
  after a second in all. The clipboard library is patched for that, and to find a type whatever its parameters
  (`vendor/smithay-clipboard/PATCH.md`).
- The last cards are kept in the cache folder, never in the notes folder: at most 200 cards and 2 MiB.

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
Words come from `textContent` only. `textContentHtml`, read by a small reader in `keep/format.rs`, says which are bold,
italic or struck, and is dropped when its words differ. A mark is written only if `reading` then reads it as a mark and
everything else as before; otherwise that stretch stays plain.

`keep::find` looks in the download folder for the newest `takeout-*.zip` with a Keep note in it, and says so instead when its name is one part of several. The window asks it off
the UI thread while the dialog waits for an export, and imports nothing until a press.

`keep::Options` says what of an export is imported; `preview` and `import` take it, so both decide alike.
A note found in two exports side by side is taken once, as last edited. A note whose picture the notes folder refuses
is left out whole, so a later import can bring both.
