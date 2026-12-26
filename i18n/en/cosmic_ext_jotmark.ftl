search-placeholder = Search notes
new-note = New note
quick-note = Quick Note
import-keep = Import from Google Keep…
import-title = Import from Google Keep
import-choose = Choose the .zip file from Google Takeout, or the folder it unpacks to.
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
import-toast = { $count ->
    [0] No new notes imported
    [one] 1 note imported
   *[other] { $count } notes imported
}
import-pinned = Pinned: { $count }
import-archived = Archived, into Keep archive: { $count }
import-files = Pictures and recordings: { $count }
import-present = Already imported: { $count }
import-trashed = In Keep's trash, left out: { $count }
import-colored = Colors not carried over: { $count }
import-shared = Sharing not carried over: { $count }
import-skipped = Left out ({ $count }):
import-more = and { $count } more
import-why-unsafe = unsafe path or link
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
quick-key-failed = The shortcut could not be changed: { $why }
quick-key-removed = Shortcut removed
quick-key-flatpak = For a key, add a custom shortcut in COSMIC Settings, under Keyboard, with this command:
quick-note-placeholder = Type a note…
quick-note-hint = Saved in Quick Notes when you close this window.
quick-note-failed = Could not save to the notes folder. If you close this, the text is kept and saved when { $app } next starts.
all-notes = All notes
pinned = Pinned
tags = Tags
folders = Folders
saved = Saved
saving = Saving…
save-failed = Not saved
notes-count = { $count ->
    [one] 1 note
   *[other] { $count } notes
}
no-notes = No notes yet
no-notes-hint = Write the first one, or bring notes from Google Keep. Markdown files you copy into the notes folder show up too.
no-results = Nothing found
search-clear = Clear search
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
vault-failed = The notes folder could not be opened. Showing { $folder } instead; choose a folder in Settings.
quit = Quit
find = Find
toggle-sidebar = Show or hide folders
search-results = Search results
delete-note = Delete note
undo = Undo
redo = Redo
markdown = Markdown
markdown-tooltip = Show the note as Markdown text
settings = Settings…
settings-title = Settings
settings-folder = Notes folder
settings-change = Change…
settings-choose = Choose the notes folder
vault-switched = Opened { $count } notes
vault-switch-failed = That folder could not be opened
moved-to-trash = Note deleted
trash-undo = Undo
no-such-note = No note called { $name }
create-note = Create
back = Notes
link-new-note = New note “{ $name }”
link-heading = Link to a note
insert-link = Link to a note…
rename = Rename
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
tag-add = Add a tag
tag-remove = Remove tag
tag-removed = Tag removed
tag-undo-failed = The tag could not be put back
images = Pictures
insert-image = Insert picture…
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
webdav = WebDAV
webdav-url = Server address
webdav-url-hint = For Nextcloud, its web address. Notes go in its Notes folder.
webdav-user = User name
webdav-password = App password
webdav-connect = Connect
webdav-checking = Checking…
webdav-auth-failed = The server refused the user name or password
webdav-unreachable = The server cannot be reached
webdav-certificate = This computer does not trust the server's certificate
webdav-not-dav = That address is not a WebDAV folder
webdav-keyring-failed = The password could not be saved in the keyring
webdav-remove = Remove account
sign-in = Sign in…
sign-in-title = Sign in again
sign-in-do = Sign in
webdav-syncs = Syncs { $folder }
sync-now = Sync now
sync-synced = Synced
sync-synced-at = Synced at { $time }
sync-syncing = Syncing…
sync-offline = Offline
sync-sign-in = Sign-in refused
sync-failed = Sync failed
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
ask-delete-remote = Delete on the server:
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
ask-server-title = The server folder changed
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
conflict-deleted-remotely-hint = Your edited note was put back on the server.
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
keyboard-shortcuts = Keyboard shortcuts
repository = Source code
support = Support
about-comments = Notes app that keeps Markdown files, for the COSMIC™ desktop
paste = Paste
keys-notes = Notes
keys-editing = Editing
keys-list = Note list
keys-linking = While linking
keys-window = Window
key-check = Check or uncheck an item
key-continue = Continue a list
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
folder-main = Main folder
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
