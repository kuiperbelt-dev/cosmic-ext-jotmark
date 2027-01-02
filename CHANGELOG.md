# Jotmark changelog

## 0.3.0 (2027-01-01)

- Save a note from another program or a terminal with `cosmic-ext-jotmark add`, without opening a window.
- Drag a picture from your web browser, or text from any app, onto a note to put it in. Drop it on the cards or the list to start a new note with it.
- The place that takes a drop is marked while you drag.
- Paste takes what a drop takes: files copied in your file manager and pictures copied with their names now paste
  too. With no note open, paste starts a new note. The empty page beside the notes takes a drop as well.
- Drag a note from the list or the cards into another app to put its text there.
- Drag a picture out of a note into another app, such as Previewer or your file manager. The note keeps it. A small copy of it follows the pointer.
- A card shows its picture right after you paste it, and follows a picture that is replaced or arrives later by sync.
- The sync sign turns while a sync runs.
- Notes keep their date when they are synced to another computer.
- Double-click a picture in a note to open it in Previewer, or in your picture app when Previewer is not installed.
- Sync your notes with Google Drive: pick it in **Settings > Sync**, then **Connect**. Jotmark sees only the files
  it made there.
- A **⋯** button on a card opens its menu, the one a right click opens: pin, rename, move, delete and color a note
  without opening it.
- Change a note's tags from that menu with **Tags…**: switch the tags you use on and off, or add a new one.
- Recently deleted has the same trash can sign as Delete.
- A new color, tag or pin leaves a note's date and its place among the newest as they were.
- Paste with nothing on the clipboard says "Nothing to paste".
- Notes can be found from a desktop search that asks apps for matches, also while Jotmark is closed. A result opens
  its note. The other version of a note in **Conflicts** is not among them.
- A file whose name is taken, and a second new note, get (1), then (2), instead of starting at (2). Files you
  already have keep their names.

## 0.2.0 (2026-12-30)

- Give a note a color: right-click it, or use the round button above the note. There are eight colors, and room for
  six of your own. Cards show it as their outline, the list as a bar at the left.
- Notes imported from Google Keep keep their color.
- Notes can be shown as cards as well as in a list: **View > Cards**, or the button by the list's title.
- Put notes in your own order: drag a note or card to another place, choose **View > My order**, or press the second
  button by the list's title. Alt+Up and Alt+Down move the selected note. The order syncs with your notes.
- Buttons and spacing follow the density set in COSMIC.
- Check boxes in a note are easier to hit, and at Compact they no longer touch the text.
- A note that begins with a picture is listed under its first words, or as "Picture", and no longer under a file name
  or web address.
- Paste a table from a terminal, drawn with lines, and it becomes a real table.
- Drag the lower right corner of a picture to resize it. The width is kept in the note, in the way Obsidian writes it;
  double-click the corner for the normal size.
- The search button at the top of a narrow window is shown whole.
- Undo after a merge and Keep two notes for a conflict are buttons.
- Paste a reminder or another thing from an app that offers cards, and the note shows it live: check it off
  there or here. The note keeps one ordinary Markdown link.
- Copy text that has such a card in it, and other apps get a readable line in place of the link, such as
  "Buy milk (Dec 26, 7:00 PM)".
- Cards of other apps can show pictures, progress and a date you can change.
- A card's buttons are on its line. You need not open the card for them.
- An open card says which app it belongs to.
- Write right in the cells of a table: it stays a table, and Tab goes to the next cell. **Format > Table** makes a
  table, and adds or deletes rows and columns.
- In the earlier editor's Markdown view, a spreadsheet cell is pasted as its text, not as a picture of it.

## 0.1.3 (2026-12-28)

- **+ New** is at the top of the list now.
- Quick Note looks like a note while you write in it: real check boxes, headings and lists, and no Markdown signs.

## 0.1.2 (2026-12-28)

- Notes without a heading are listed by their first line.
- Notes now look finished while you write: no Markdown signs, and you write right in the note. Buttons, menus and
  keys format the text, and Markdown that you type, such as `**bold**` or `# `, becomes formatting. Tables still
  show their Markdown while you are in them.
- The Markdown view shows the exact text of a note: press Ctrl+Shift+M, or choose it in the View menu.
- To go back to the earlier editor, turn off **New editor** in the settings.
- Text between two `---` lines at the top of a note stays on show. It was hidden as if it were the note's
  properties.
- The format, tag and pin buttons, and the Markdown button of a narrow window, show when they are on.
- A new note that starts with plain text gets its file named after that line, not only one that starts with `#`.
- A new note is named when you press Enter after its first line or leave it, so half a title is no name any more.
- A file whose name is taken gets its number in parentheses, `Plan (2).md`, as in COSMIC Files. Files you already have
  keep their names.
- Messages about syncing, saving and the Quick Note key are in plain words and say what to do.
- New icon color. Your notes, settings and sync account come along. A Jotmark window left open during the update
  is shown until you close it.
- The Google Keep import can leave archived notes out. A later import brings them.
- Bold, italic and crossed-out words come across from Google Keep.
- The import can open Google Takeout with only Keep ticked.
- An export waiting in your download folder is offered, with its date.
- New users get their notes in **Documents/Notes**. Notes in `~/Notes` stay there.
- Every note opens at its top, and comes back where you had scrolled it to.
- A notes folder on a drive or network that comes back is opened again by itself, and the page shown meanwhile
  says that your unsaved text is kept.
- Choosing where the notes are now takes your unsaved text along, or says that it is still kept for the old
  folder.
- A note held back from an empty notes folder says so, and Try again writes it there.
- Nothing that waits, not a new note and not a Quick Note, is written into an empty notes folder by itself.
- A note that cannot be saved no longer piles up conflict copies while it is tried again.
- After the notes folder was opened again, Ctrl+Z still brings back a note you just deleted.
- What you type into a note that is waiting to be saved is kept, also if the computer stops.
- Text you typed is no longer lost when a note cannot be saved, for example on a full disk. The window says so,
  saves it as soon as it can, and brings it back at the next start.
- Settings, keyboard shortcuts and About open beside your notes when the window has room.
- The sidebar looks like other COSMIC apps, and Tab reaches every folder.
- In a narrow window, a magnifier opens the search box. Search is now called "Search…".
- The **+ New** button at the top makes a note.
- In a narrow window, a new note opens right away, ready to type in.
- Making a line a checklist item keeps the cursor with its text.
- The checklist button works in an empty note, and the buttons over a note leave you typing in it.
- In a note, Tab indents the line and Shift+Tab outdents it. Esc, then Tab, leaves the text.
- Keys typed elsewhere, such as Enter in the list, no longer change the note.
- A key held with Ctrl, such as Ctrl+, for Settings, no longer types its character into the note.
- A notes folder that was renamed, moved or is not connected is said to be missing, and no empty one is made in its place.
- After Delete or a move the next note is selected, Ctrl+Z takes it back while its message is up, and several deleted notes come back together.
- The note list scrolls to the selected note, and Home, End, Page Up and Page Down work in it.
- In search, Enter and Down open the first result, the line under a result starts at the word you typed, and Ctrl+F selects the old word.
- Clicking the row of a new, empty note no longer closes it.
- With sync on, the heading over the folders stays "Folders", and one line at the bottom says Saved, Synced, Offline or Signed out.
- A note changed in two places says so with a Compare button, the other version stays out of your lists until then, and "Keep both lines" is the main choice.
- A folder's list is headed by its own name, and its rows no longer repeat the path.
- Clearer words: "1 note", "Rename…", "Tags…", "All notes" in Move to, and the Keep import no longer says archived notes go in the Keep folder.
- The View menu shows a check mark for Markdown and the sidebar.
- Empty lists and searches with no results say so in the middle of the window.
- About has a link to send feedback.
- With text selected, Tab, the checklist button, a check box and a click into the note no longer garble or delete lines.
- Holding Enter on the trash button deletes one note, not one after another.
- Undo brings a deleted note back under its own name, also when Recently deleted already holds that name.
- After opening another notes folder, an Undo left over from the first one changes nothing there.
- A version another program saved in an encoding other than UTF-8 is kept as a conflict copy, not overwritten.
- If another folder takes the notes folder's place, such as a drive's empty mount point, your text is not written into it. The window says so, and Try again takes the new folder.
- A picture from Insert image never lands in another note when you switch notes while choosing it.
- Text waiting to be saved is found again when the notes folder is written with a slash at the end.
- `__bold__`, `~~struck~~` and `==marked==` text is drawn, and a backslash makes a sign plain: `5 \* 3` shows 5 * 3, in notes, the list, search and tags. A `#tag` in a heading or in bold text now counts as a tag.
- Windows paths such as `C:\_old\.ssh` show every backslash, and a color such as `#ff0000` is no tag.
- Notes imported from Google Keep look as they did there: `*so*` or `# this` in the text stays as you typed it. Links, tags and lists still work. Notes you imported before are not changed.
- Quick Note closes after two seconds even when the clipboard never answers a paste.
- A program that stops answering while it holds the clipboard no longer freezes Jotmark when you paste.
- A move or rename that cannot rewrite a link to the note still follows the note, so typing does not make the old file again.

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
