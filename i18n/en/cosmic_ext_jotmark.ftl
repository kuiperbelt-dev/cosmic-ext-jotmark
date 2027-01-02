search-placeholder = Search notes
new-note = New note
quick-note = Quick Note
import-keep = Import from Google Keep…
import-title = Import from Google Keep
import-choose = Choose the .zip file from Google Takeout, or the folder it unpacks to.
import-takeout = Open Google Takeout
import-takeout-create = Press Next step, then Create export.
import-takeout-download = Download the file when Google's email arrives.
import-found = Use the export from { $date }
import-parts = This export has several parts. Unpack all into one folder, then choose Folder.
import-zip = Zip file…
import-folder = Folder…
import-choose-zip = Google Takeout zip file
import-choose-folder = Unpacked Takeout folder
import-reading = Reading the export…
import-running = Importing…
import-none = No Google Keep notes were found there. Choose a Takeout export that includes Keep.
import-unreadable = That file or folder could not be read as an export.
import-failed = The import could not run. Check that the notes folder can be opened, then try again.
import-button = Import
import-close = Close
import-will = { $count ->
    [0] Nothing new to import.
    [one] 1 note to import into the Keep folder.
   *[other] { $count } notes to import into the Keep folder.
}
import-did = { $count ->
    [0] No new notes were imported.
    [one] Imported 1 note into the Keep folder.
   *[other] Imported { $count } notes into the Keep folder.
}
import-will-split = { $count } notes to import.
import-did-split = Imported { $count } notes.
import-toast = { $count ->
    [0] No new notes imported
    [one] 1 note imported
   *[other] { $count } notes imported
}
import-pinned = Pinned: { $count }
import-archived = Archived, into Keep archive: { $count }
import-with-archived = Archived notes, into Keep archive: { $count }
import-archived-left = Archived notes left out: { $count }
import-files = Pictures and recordings: { $count }
import-present = Already imported: { $count }
import-trashed = In Keep's trash, left out: { $count }
import-colored = With a color: { $count }
import-shared = Sharing not carried over: { $count }
import-skipped = Left out ({ $count }):
import-more = and { $count } more
import-why-unsafe = unsafe file name or link
import-why-too-large = too large
import-why-unreadable = cannot be read
import-why-not-a-note = not a Keep note
import-why-missing = missing from the export
import-why-not-written = could not be written
quick-key-offer = Use Super+Alt+N for Quick Note?
quick-key-set-up = Set up
quick-key-not-now = Not now
quick-key-bound = Super+Alt+N opens Quick Note
quick-key-remove = Remove
quick-key-free = Super+Alt+N is not set up
quick-key-taken = Super+Alt+N is used by something else. Change it in COSMIC Settings, under Keyboard.
quick-key-failed = The shortcut could not be changed. Set it in COSMIC Settings, under Keyboard.
quick-key-removed = Shortcut removed
quick-key-flatpak = To open Quick Note with a key: in COSMIC Settings, under Keyboard, add a custom shortcut and paste this command:
quick-note-placeholder = Type a note…
quick-note-hint = Saved in Quick Notes when you close this window.
quick-note-failed = { $why }. Close this and the text is saved when { $app } next starts.
all-notes = All notes
pinned = Pinned
tags = Tags
folders = Folders
saved = Saved
saving = Saving…
save-failed = Not saved
not-saved = Not saved: { $why }
not-saved-kept = Not saved. Your text is still here.
why-disk-full = the disk is full
why-read-only = this folder is read-only
why-folder-missing = the folder is not there
why-folder-empty = the notes folder is empty
why-unknown = it could not be written

# The command line: `add`.
add-empty = There is no text to save.
add-not-text = Not saved: the text is not UTF-8.
unsaved-title = Some text could not be saved
copy-text = Copy text
quit-anyway = Quit anyway
try-again = Try again
notes-count = { $count ->
    [one] 1 note
   *[other] { $count } notes
}
no-notes = No notes yet
no-results = No results
no-note-selected = No note selected
untitled = Untitled
menu-file = File
menu-edit = Edit
menu-view = View
pin = Pin note
unpin = Unpin note
checklist = Checklist item
about = About { $app }…
menu-shortcuts = Keyboard shortcuts…
open-vault-title = Notes folder
group-today = Today
group-yesterday = Yesterday
group-week = Previous 7 days
group-month = This month
done-count = { $done } of { $total } done
changed-outside = Changed in another program: your version was kept, theirs saved as { $name }
folder-missing = The notes folder is missing
unsaved-kept = Your unsaved text is kept.
unsaved-waits = Unsaved text is still kept for { $folder }
folder-choose = Choose folder…
quit = Quit
find = Search…
search-tip = Search (Ctrl+F)
new-button = New
layout-list = List
layout-cards = Cards
switch-to-list = Show as list
switch-to-cards = Show as cards
switch-to-newest = Sort newest first
switch-to-mine = Sort in my order
order-newest = Newest first
order-mine = My order
key-move-up = Move note up
key-move-down = Move note down
card-more = + { $count } more
close = Close
toggle-sidebar = Show sidebar
search-results = Search results
delete-note = Delete note
undo = Undo
redo = Redo
markdown = Markdown
view-formatted = Formatted
markdown-tooltip = Show the note as plain text with its formatting marks (Markdown)
settings = Settings…
settings-title = Settings
settings-folder = Notes folder
settings-change = Change…
settings-choose = Choose the notes folder
vault-switched = { $count ->
    [one] Opened { $count } note
   *[other] Opened { $count } notes
}
vault-switch-failed = That folder could not be opened
moved-to-trash = Note deleted
notes-deleted = { $count ->
    [one] { $count } note deleted
   *[other] { $count } notes deleted
}
trash-undo = Undo
no-such-note = No note called { $name }
create-note = Create
back = Notes
link-new-note = New note “{ $name }”
link-heading = Link to a note
insert-link = Link to a note…
rename = Rename
menu-rename = Rename…
menu-tags = Tags…
menu-color = Color…
rename-title = Rename note
rename-body = Links to this note in other notes are updated.
rename-placeholder = Note name
rename-taken = A note with that name exists
rename-empty = Type a name.
cancel = Cancel
renamed = Note renamed. { $count ->
    [one] 1 note updated
   *[other] { $count } notes updated
}
rename-undo-failed = The rename could not be undone
color = Color
color-none = No color
color-red = Red
color-orange = Orange
color-yellow = Yellow
color-green = Green
color-teal = Teal
color-blue = Blue
color-purple = Purple
color-pink = Pink
color-new = New color
color-use = Use color
color-hex = Hex
color-rgb = RGB
color-recent = Recent
color-copied = Copied
tag-add = Add a tag
tags-title = Tags of “{ $name }”
tag-in-text = Written in the note's text
note-more = More
done = Done
tag-remove = Remove tag
tag-removed = Tag removed
tag-undo-failed = The tag could not be put back
images = Pictures
insert-image = Insert picture…
title-picture = Picture
title-pictures = Pictures
image-missing = Picture not found: { $name }
recently-deleted = Recently deleted
trash-empty = Empty…
purge-title = { $count ->
    [one] Delete 1 note for good?
   *[other] Delete { $count } notes for good?
}
delete-failed = { $count ->
    [one] 1 note could not be deleted
   *[other] { $count } notes could not be deleted
}
trash-none = Nothing deleted
trash-hint = Deleted notes stay here until you empty this list.
trash-pick = Select a deleted note
restore = Restore
restored = Note restored
delete-forever = Delete for good
deleted-on = Deleted { $when }
settings-sync = Sync
sync-with-nothing = Not synced
webdav = Nextcloud or another server (WebDAV)
webdav-url = Server address
webdav-url-hint = For Nextcloud, its web address. Notes go in its Notes folder.
webdav-user = User name
webdav-password = App password
webdav-password-hint = In Nextcloud, make one under Settings > Security.
webdav-connect = Connect
webdav-checking = Checking…
webdav-auth-failed = The server refused the user name or password
webdav-unreachable = The server cannot be reached
webdav-certificate = The server could not prove who it is. Check the address, or ask whoever runs the server.
webdav-not-dav = No notes folder was found at that address. For Nextcloud, enter its web address.
webdav-keyring-failed = The password could not be saved
webdav-remove = Remove account
drive-only-own = Syncs only files made by Jotmark
drive-waiting = Finish signing in in your browser
drive-page-title = Google Drive is connected
drive-page = You can close this page and go back to Jotmark.
drive-page-again = Close this page and connect again in Jotmark.
drive-denied = Access was not given
drive-timed-out = Signing in took too long
drive-unreachable = Google cannot be reached
drive-failed = Signing in did not work
drive-keyring-failed = The sign-in could not be saved
sign-in = Sign in…
sign-in-title = Sign in again
sign-in-do = Sign in
webdav-syncs = Syncs { $folder }
sync-now = Sync now
sync-synced = Synced
sync-synced-at = Synced at { $time }
sync-syncing = Syncing…
sync-offline = Offline
sync-sign-in = Signed out
sync-failed = Sync failed
sync-server-full = { $service ->
    [drive] Google Drive is full
   *[server] The server is full
}
sync-not-taken = { $service ->
    [drive] Google Drive did not take it
   *[server] The server did not take it
}
sync-waiting = { $count ->
    [one] 1 change waiting
   *[other] { $count } changes waiting
}
sync-waiting-note = Waiting to upload
sync-paused = Sync paused
sync-not-synced = { $count ->
    [one] 1 file did not sync
   *[other] { $count } files did not sync
}
webdav-insecure = Use an https:// address. Plain http:// sends the password unencrypted.
webdav-userinfo = Leave the user name and password out of the address. Enter them below.
ask-delete-title = { $count ->
    [one] Delete 1 file?
   *[other] Delete { $count } files?
}
ask-delete-remote = { $service ->
    [drive] Delete on Google Drive:
   *[server] Delete on the server:
}
ask-delete-local = Move to the trash here:
ask-delete-more = { $count ->
    [one] and 1 more
   *[other] and { $count } more
}
ask-keep = Keep files
ask-delete = Delete files
ask-later = Not now
ask-retry = Try again
account-removed = Account removed
ask-empty-title = The notes folder is empty
ask-empty-body = If it is on another drive, connect it first.
ask-download = Download notes
ask-server-title = { $service ->
    [drive] The Google Drive folder changed
   *[server] The server folder changed
}
ask-server-body = It is older than at the last sync, or was replaced. Merging deletes nothing.
ask-restored-title = This notes folder changed
ask-restored-body = It is older than at the last sync. Merging deletes nothing.
ask-merge = Merge both sides
conflicts = Conflicts
conflicts-needs-decision = Needs a decision
conflicts-none = No conflicts
merged-line = Merged changes from another device, { $time }
merged-show = Show
merged-hide = Hide
merged-undo = Undo
conflict-one = One line was changed in both places
conflict-many = { $count } places were changed in both places
conflict-hint = The other changes merged on their own. Pick a line, keep both, or edit it.
conflict-merged = Merged: { $list }
conflict-this = This computer
conflict-other = Other device
conflict-use = Use this line
conflict-use-these = Use these lines
conflict-resolved = Conflict resolved
conflict-undo-failed = The choice could not be undone
conflict-both = Keep both lines
conflict-by-hand = Edit by hand
conflict-two = Keep as two notes
conflict-deleted-remotely = Deleted on another device, edited here
conflict-deleted-remotely-hint = { $service ->
    [drive] Your edited note was put back on Google Drive.
   *[server] Your edited note was put back on the server.
}
conflict-deleted-locally = Deleted here, edited on another device
conflict-deleted-locally-hint = The other device's version was brought back.
conflict-keep = Keep it
conflict-delete = Delete it
conflict-empty-lines = (nothing)
conflict-clean = The two versions merge without a clash
conflict-clean-hint = Merge them, or keep the other version as its own note.
conflict-merge = Merge them
conflict-hint-plain = Pick a line, keep both, or edit it.
conflict-row-edited = Changed here and on another device
conflict-line = Changed on another device too
conflict-compare = Compare
keyboard-shortcuts = Keyboard shortcuts
repository = Source code
feedback = Send feedback
about-comments = Notes app that keeps Markdown files, for the COSMIC™ desktop
paste = Paste
paste-as-card = Paste as Card
# Shown after a paste, beside the button below.
pasted = Pasted
# Puts a live card in place of what was just pasted.
paste-make-card = Make it a card
keys-notes = Notes
keys-editing = Editing
keys-list = Note list
keys-linking = While linking
keys-window = Window
key-check = Check or uncheck an item
key-continue = Continue a list
key-first = First note
key-last = Last note
key-page-up = One page up
key-page-down = One page down
key-indent = Indent
key-outdent = Outdent
key-previous = Previous
key-next = Next
key-open = Open
key-accept = Insert the link
key-dismiss = Close the list
key-save-close = Save and close
key-back = Close or go back
new-folder = New folder
folder-name = Folder name
folder-taken = A folder with that name exists
folder-rename = Rename folder
folder-delete = Delete folder
folder-move = Move folder to…
folder-search = Search folders
folder-renamed = Folder renamed
folder-moved = Folder moved
folder-deleted = Folder deleted
folder-failed = The folder could not be changed
folder-undo-failed = The folder could not be put back
move = Move
move-to = Move to…
# The dialog those menu entries open.
move-to-title = Move to
note-moved = Note moved
move-failed = The move failed
move-undo-failed = The move could not be undone

scrap-gone = No longer there
# $app is the name of the app the card belongs to.
scrap-open = Open in { $app }
scrap-more = Show more
scrap-less = Show less
scrap-open-failed = Could not open it
scrap-change-failed = Could not change it
scrap-add-failed = Could not make a card
paste-note-left = Not pasted: the note is no longer open
scrap-nothing = Nothing to paste as a card
paste-too-slow = Nothing was pasted: the program you copied from took too long
paste-nothing = Nothing to paste
drop-not-usable = Only pictures, sound files and text can be dropped here
scrap-asking = Waiting for your answer in its app
scrap-as-of = as of { $time }

menu-format = Format
format-bold = Bold
format-italic = Italic
format-strikethrough = Strikethrough
format-code = Code
format-link = Web link…
format-heading1 = Heading 1
format-heading2 = Heading 2
format-heading3 = Heading 3
format-bullet-list = Bulleted list
format-numbered-list = Numbered list
format-quote = Quote
format-indent = Indent
format-outdent = Outdent
table = Table
table-add-row = Add row below
table-add-column = Add column to the right
table-delete-row = Delete row
table-delete-column = Delete column
table-insert = Insert table
cut = Cut
copy = Copy
copy-markdown = Copy as Markdown
select-all = Select all
link-open = Open link
link-edit = Edit
link-add-title = Add link
link-edit-title = Edit link
link-text = Text
link-address = Address
link-note = Note
link-save = Save
link-failed = The link could not be saved
settings-editor = Editor
settings-new-editor = New editor
