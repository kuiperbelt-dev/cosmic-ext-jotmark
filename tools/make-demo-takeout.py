#!/usr/bin/env python3
"""A made-up Google Takeout zip with Keep notes: make-demo-takeout.py OUT.zip"""
import json
import sys
import zipfile


def note(title, at, **extra):
    base = {
        "title": title,
        "color": "DEFAULT",
        "isPinned": False,
        "isArchived": False,
        "isTrashed": False,
        "createdTimestampUsec": at,
        "userEditedTimestampUsec": at,
    }
    base.update(extra)
    return json.dumps(base)


with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("Takeout/Keep/shopping.json", note(
        "Hardware store", 1_770_000_000_000_000, isPinned=True,
        listContent=[{"text": "wood screws", "isChecked": True}, {"text": "sandpaper", "isChecked": False}]))
    z.writestr("Takeout/Keep/gifts.json", note(
        "Gift ideas", 1_771_000_000_000_000, textContent="Socks, a teapot", color="BLUE",
        labels=[{"name": "family"}], attachments=[{"filePath": "gone.png", "mimetype": "image/png"}]))
    z.writestr("Takeout/Keep/old.json", note(
        "Moving checklist", 1_700_000_000_000_000, isArchived=True, textContent="Done long ago"))
    z.writestr("Takeout/Keep/bin.json", note("Scrap", 1_700_000_000_000_001, isTrashed=True))
