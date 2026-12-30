# Jotmark manual

Jotmark is a notes app. It keeps your notes as Markdown files in one folder. You can read and change the same files with Obsidian, a text editor or a phone app.

For installing, building and known limits, see the [README](../README.md).

## Contents

- [The window](#the-window)
- [Cards](#cards)
- [Your own order](#your-own-order)
- [Writing](#writing)
- [Live cards](#live-cards)
- [Organizing](#organizing)
- [Deleting and restoring](#deleting-and-restoring)
- [Quick Note](#quick-note)
- [Importing from Google Keep](#importing-from-google-keep)
- [Syncing](#syncing)
- [Keyboard reference](#keyboard-reference)
- [Command line](#command-line)
- [Troubleshooting](#troubleshooting)

## The window

![The Jotmark window](images/main.png)

Folders and tags are on the left, the note list is in the middle and the open note is on the right. In a narrow window you see one of these at a time.

Times are shown on the 12 or 24-hour clock set for the COSMIC time applet, or your region's without one.

Notes are kept in `Documents/Notes` unless you pick another folder in Settings (Ctrl+,). Any folder of Markdown files works, including an Obsidian vault. Folders on disk are the folders in the app. See [Folders](#folders).

## Cards

![Notes as cards, some with a colored outline](images/cards.png)

**View > Cards**, or the first button by the list's title, shows your notes as cards. **View > List**, or the button again, goes back. The second button switches between newest first and your own order.

- A card shows the note's first picture, its title, the first lines, check boxes, its folder and its tags.
- Pinned notes come first, then the others. Search results are cards too.
- Click a card to open the note over the others. Close it with Escape, the close button or a click beside it.
- Enter opens the marked card. The arrow keys move from card to card.
- Right-click a card for its menu. Drag it onto a folder to move it.
- In a narrow window an open note fills the window, with a Back button.
- Recently deleted and Conflicts are always shown as a list.

## Your own order

**View > Newest first** shows the note changed last on top. **View > My order** keeps notes where you put them.

- Drag a note or card to another place. A line shows where it will land. This switches to My order.
- Alt+Up and Alt+Down (or Ctrl+Up and Ctrl+Down) move the selected note.
- A note stays in its place when you edit, rename or move it.
- New notes, also ones from another device, go on top, below the pinned ones.
- Pinned notes have an order of their own.
- There is one order for all notes. Folders and tags show their notes in it.
- Search results cannot be reordered.
- The order is kept in the file `.jotmark-order` in your notes folder, and syncs with it.
- If two computers both changed the order, they are combined without asking.

## Writing

Press Ctrl+N and type. The note saves a second after you stop. A new note is named after its first heading (a line starting with `# `).

A note looks finished while you write: there are no Markdown signs. Click in the text, or press Enter in the list, and write. The buttons above the note and the Format menu make text bold, or a line a heading or a list. Markdown that you type works too: `**bold**`, `# ` for a heading, `- ` for a list; one undo right after gives back the signs.

In a table, click a cell and write. Tab goes to the next cell, and past the last one it adds a row. Enter goes to the cell below, and from the last row out of the table. **Format > Table** makes a table, and adds or deletes rows and columns.

Ctrl+Shift+M shows the exact text of the note (**View > Markdown**), and brings you back. To go back to the earlier editor, turn off **New editor** in Settings.

- **Checklists:** Ctrl+Shift+L makes a line a checklist item. Ctrl+Enter ticks it. Enter starts the next item.
- **Links:** type `[[` or press Ctrl+K and pick a note. Clicking a link opens that note.
- **Pictures:** paste with Ctrl+V, drop a file on the note, or use the picture button. The file is copied into the `attachments` folder, or the one your Obsidian settings name.
- **Picture size:** drag the lower right corner. Double-click the corner for the normal size. The width is written in the note as `![[picture.png|300]]`, which Obsidian reads too; the picture file stays as it is.
- **Tags:** write `#tag` in the text, or press Ctrl+T and add one. Removing a tag can be undone.
- **Colors:** right-click a note, or press the round button above it. **+** makes a color of your own; the last six stay. The color is a line in the note's file, such as `color: green`.

If another program changes the open note, the app shows the new text. If you were typing at that moment, both changes are combined, or the other version is kept as a second note named `(conflict …)`.

## Live cards

Copy a reminder in Listastic with Ctrl+C, or drag it, and put it into a note on a line of its own. It becomes a card that stays in step with Listastic.

- Check it off or change its day there or here. Both show it.
- The arrow on the card shows the rest of it, and which app it belongs to.
- The card works while Listastic is open. Otherwise it shows what was true last, and since when.
- In the file it is one ordinary link, such as `[Buy milk](scrap://…)`.
- Deleting the line from the note leaves the reminder in Listastic.

Other apps can offer cards too. [Scrap](https://github.com/kuiperbelt-dev/scrap) describes how.

## Organizing

Pinned notes (Ctrl+D) stay at the top of the list. Ctrl+F (**Search…** in the Edit menu) searches the titles and text of all notes. F2 renames a note and updates the links to it.

### Folders

- **New folder:** the button beside Folders, or File > New folder. It is made inside the chosen folder. Enter keeps it, Escape drops it.
- **Rename and delete:** right-click a folder, or use the Edit menu. Links, pins and pictures keep working after a rename.
- **Move a note:** right-click it and choose **Move to…**, or drag it onto a folder. If a note of that name is there, both are kept.
- **Move a folder:** right-click it and choose **Move to…**.
- **Undo:** renaming, moving and deleting offer Undo for a few seconds.

Deleting a folder moves its notes to Recently deleted. **All notes** stands for the notes folder itself, which cannot be renamed or deleted here.

## Deleting and restoring

Delete moves a note to Recently deleted, which is the `.trash` folder inside your notes folder. Select a note there to restore it or delete it for good. Nothing is removed from it until you do.

## Quick Note

![Quick Note](images/quick-note.png)

Quick Note is a small window for writing something down. When you close it, or press Escape, the text is saved as a note in the Quick Notes folder, named after its first line. An empty window saves nothing.

If the notes folder cannot be written to, or the window ends without being closed, the text is kept. It becomes a note the next time you open Jotmark or Quick Note on that folder.

Open it with File > Quick Note, from the app's launcher entry, or with `cosmic-ext-jotmark quick-note`.

To open it with Super+Alt+N, choose **Set up** on the line Jotmark shows the first time, or in Settings under Quick Note. If something else already uses that key, Jotmark leaves it alone. **Remove** in Settings puts the key back as it was.

The Flatpak cannot set up the key itself. Add a custom shortcut in COSMIC Settings, under Keyboard, with the command `flatpak run dev.kuiperbelt.Jotmark quick-note`.

## Importing from Google Keep

1. In Jotmark, choose File > Import from Google Keep…, then press **Open Google Takeout**. Only Keep is ticked there.
2. Press **Next step**, then **Create export**. Download the file when Google's email arrives.
3. If Google sends several `.zip` files, unpack them all into one folder. A note in one file can have its pictures in another. Jotmark says so when it sees more than one part, but a part you have not downloaded cannot be noticed, so check that you have them all.
4. Back in Jotmark, a finished download in your download folder is offered as **Use the export from** its date. Press it, or pick the `.zip` file or the folder you unpacked it to. The Flatpak does not look in the download folder.
5. Read the preview. Clear **Archived notes** to leave the archived ones out for now.
6. Press **Import**.

![The import preview](images/keep-import.png)

Notes go into a Keep folder, and archived ones into Keep archive. Titles, text, checklists, labels (as tags), colors, pins, dates and pictures come across. Recordings are copied into the attachments folder and named in the note. Bold, italic and crossed-out words stay so.

Not carried over: sharing, underlining, headings and reminders. A few words stay plain where Markdown cannot mark them, such as italics inside a word. Notes in Keep's trash are left out. The report lists what was left out. A picture that is missing from the export does not come with a later import of the same note.

You can import again, from the same export or a new one. Only notes that are not here yet are added, so archived notes you left out can be brought later. Notes you changed or moved here stay as you left them, so later edits made in Keep do not come across. A note you deleted stays deleted while it is in Recently deleted. Once it is gone from there, importing brings it back.

## Syncing

Jotmark can keep your notes folder the same as a folder on a WebDAV server, such as Nextcloud. Do this on each computer and they share the notes. A phone app that reads the same server folder sees them too.

### Setting it up

![Sync settings](images/sync-settings.png)

For Nextcloud:

1. Make an app password for Jotmark. In Nextcloud in your browser, click your picture at the top right, choose **Personal settings**, then **Security**. At the bottom of the page, type a name such as `Jotmark` and press **Create new app password**. Nextcloud shows a user name and a password.
2. In Jotmark, open Settings (Ctrl+,). Under Sync, fill in:
   - **Server address:** your Nextcloud's address, such as `cloud.example.org`. The address from your browser works too.
   - **User name:** the one Nextcloud showed with the app password. It may not be your email address.
   - **App password:** the password Nextcloud showed.
3. Press **Connect**.

Your notes go in the folder `Notes` in Nextcloud, which is made if it is missing. To use another folder, open it in Nextcloud's Files, copy the address from the browser and use that as the server address.

For any other WebDAV server, type the full address of the folder. The address must use `https://`, and must not contain the user name or password.

Tested with Nextcloud 35, Apache and rclone.

The app syncs a moment after you save, and every half minute, while its window is open. The sidebar shows whether it is synced, offline or waiting. Changes made while offline go up when the server is reachable again. Files and folders whose names start with a dot are not synced. After you rename or move a folder, the old one can stay on the server, empty.

**Remove account** stops syncing. Your files stay on this computer and on the server. A toast offers Undo for a few seconds.

### When a note changed in two places

Changes to different lines of a note are combined on their own. The note then says it merged changes, with **Show** and **Undo**.

When both sides changed the same line, the note is listed under **Conflicts**. A copy of the other version is kept beside it as a file named `(conflict …)`, which stays out of your note lists until you decide. Over the note itself, **Compare** takes you there.

![A conflict](images/conflict.png)

- **Use this line** takes one side. A toast offers Undo for a few seconds.
- **Keep both lines** puts one after the other.
- **Edit by hand** puts both in the note for you to tidy.
- **Keep as two notes** leaves your note and the copy.

A note deleted on one computer and edited on another is brought back, and listed under Conflicts so you can keep or delete it.

### When sync asks before deleting

![The deletion question](images/sync-delete.png)

A note you delete is deleted on the other side at the next sync. If a sync would delete many files (counted over a day), empty a whole folder or delete everything, it stops and lists them first.

- **Keep files** brings the files back to the side that lost them.
- **Delete files** carries out exactly the deletions listed.
- **Not now** leaves sync paused until you choose. Click **Sync paused** to see the question again.

### Where deleted files go

- A note deleted on the server moves to Recently deleted on your computers.
- A note you delete on a computer moves, on the server, into a hidden `.notes-trash` folder inside the synced folder. It stays there for 30 days. Restore it with your server's file manager. Some servers cannot move files; on those the file is deleted outright.

### An empty or missing folder

A notes folder that was renamed, moved or is on a drive that is not connected is not made again. The window says **The notes folder is missing** until the folder is back or you choose another.

If the notes folder is empty, for example because its drive is not connected, sync stops and asks. Connect the drive and press **Try again**, or press **Download notes** to fill the folder from the server.

### Restoring from a backup

If the server folder or your notes folder is put back from an older backup, sync stops and asks. **Merge both sides** combines the two sides: nothing is deleted, and notes that differ get a conflict copy.

![Sync asking after a restore](images/sync-asks.png)

The app notices a restore through two hidden files, `.notes-sync` in your notes folder and `.notes-sync-remote` in the server folder. **A backup that leaves these out cannot be told apart from ordinary edits.** Restoring a server folder from such a backup sends the old notes to your computers as if someone had just typed them. Include hidden files in your backups, or remove the account before restoring and connect again afterwards. Connecting again only combines the two sides.

## Keyboard reference

The same list is in the app under View > Keyboard shortcuts….

| Key | Does |
| --- | --- |
| Ctrl+N | New note |
| Ctrl+F | Search |
| Ctrl+D | Pin or unpin |
| F2 | Rename |
| Alt+Up, Alt+Down, Ctrl+Up, Ctrl+Down | Move the selected note in My order |
| Ctrl+T | Tags |
| Ctrl+Z | Undo |
| Ctrl+Shift+Z, Ctrl+Y | Redo |
| Ctrl+V | Paste text or a picture |
| Ctrl+K | Link to a note |
| Ctrl+Shift+L | Checklist item |
| Ctrl+Enter | Tick or untick an item |
| Enter | Continue a list |
| Ctrl+Shift+M | Markdown view |
| F9 | Show or hide the sidebar |
| Ctrl+, | Settings |
| Ctrl+? | Keyboard shortcuts |
| Escape | Close what is in front, or go back |
| Ctrl+Q | Quit |

In the note list: Up and Down move, Home, End, Page Up and Page Down jump, Enter edits, Delete deletes. While picking a link: Up, Down, then Enter or Tab. In Quick Note: Escape, Ctrl+W or Ctrl+Q saves and closes.

Tab moves between buttons and fields. In the text of a note, Tab indents the line and Shift+Tab
outdents it; press Esc, then Tab, to leave the text.

## Command line

| Command | Does |
| --- | --- |
| `cosmic-ext-jotmark` | Open the window |
| `cosmic-ext-jotmark --vault FOLDER` | Open another folder for this run |
| `cosmic-ext-jotmark quick-note` | Open Quick Note |
| `cosmic-ext-jotmark keys install` | Bind Super+Alt+N (`--replace` takes it from something else) |
| `cosmic-ext-jotmark keys remove` | Put the key back as it was |
| `cosmic-ext-jotmark keys status` | Say what the key does |

## Troubleshooting

**A note does not show up.** Only files ending in `.md` are notes, and names starting with a dot are skipped.

**Sync says Signed out.** The server no longer takes your app password, for example because you removed it on the server. Make a new one, press **Sign in…** (at the bottom of the sidebar, or in Settings under Sync), and type it. Your notes are not copied again. If the user name or address was wrong, remove the account and connect again.

**Sync says some files did not sync.** Settings lists each one with the reason, such as a full or locked server.

**Sync is paused.** Press **Sync now** to see the question again.

**Super+Alt+N does nothing.** Run `cosmic-ext-jotmark keys status`.

**The notes folder is missing.** Connect the drive, or choose a folder in Settings.

**Uninstalling.** Run `cosmic-ext-jotmark keys remove` first. Your notes folder is not touched.
