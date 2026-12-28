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
    z.writestr("Takeout/Keep/paint.json", note(
        "Paint", 1_772_000_000_000_000, textContent="Buy the white primer first.\nSkip the old brushes.",
        textContentHtml='<p dir="ltr"><span style="font-weight:400">Buy the </span>'
        '<span style="font-weight:700">white primer</span><span style="font-style:italic"> first.</span></p>'
        '<p dir="ltr"><span style="text-decoration:line-through">Skip the old brushes.</span></p>'))
    z.writestr("Takeout/Keep/trip.json", note(
        "Old trip", 1_690_000_000_000_000, isArchived=True, textContent="Train at nine"))
    z.writestr("Takeout/Keep/bin.json", note("Scrap", 1_700_000_000_000_001, isTrashed=True))
