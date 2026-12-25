#!/bin/bash
# Fills an empty folder with made-up notes in the Obsidian layout, with modification times
# spread over the last weeks. Usage: make-demo-vault.sh FOLDER
set -euo pipefail
D=${1:?usage: make-demo-vault.sh FOLDER}
mkdir -p "$D"/{Home,Recipes,Journal,Travel,Garden,Work} "$D/.obsidian"
echo '{"attachmentFolderPath": "attachments"}' > "$D/.obsidian/app.json"

# note PATH WHEN BODY: writes the file and sets its time (a `touch -d` string).
note() { printf '%s' "$3" > "$D/$1"; touch -d "$2" "$D/$1"; }

note "Home/Kitchen renovation.md" "2 hours ago" '---
pinned: true
created: 2026-11-02
---
# Kitchen renovation

New cabinets and counter before spring; keep the existing floor. Quotes and contacts are in [[Contractor quotes]].

## Budget

| Item | Estimate | Status |
| --- | ---: | --- |
| Cabinets | $6,400 | Quote in |
| Countertop | $2,150 | Waiting |

## Next steps

- [x] Measure the wall to the window
- [ ] Pick a counter sample
- [ ] Ask about the delivery window, see [[Paint colors]] #home
'
note "Travel/Camping trip.md" "26 hours ago" '---
pinned: true
tags: [trip, packing]
---
# Camping trip

Lakeside site, two nights. Leave Friday at 3 pm. Campsite details are in [[Lakeside booking]].

## Gear

- [x] Tent and stakes
- [x] Two tarps
- [ ] Sleeping pads
- [ ] Headlamps and spare batteries
- [ ] Camp stove
  - [x] Fuel canister
  - [ ] Lighter

## Food

- [x] Oatmeal
- [x] Coffee
- [ ] Pasta and sauce
- [ ] Apples, two bags
'
note "Home/Boiler service call.md" "5 hours ago" '# Boiler service call

Technician can come Tuesday morning. Ask about the **pressure valve** and the *noise* from the pump. #home
'
note "Recipes/Starter feeding schedule.md" "4 hours ago" '# Starter feeding schedule

1:2:2 at night, bake by noon. Keep the jar `warm`.

1. Discard all but 50 g
2. Add 100 g flour and 100 g water
3. Mark the level
'
note "Garden/Garden plan 2027.md" "30 hours ago" '# Garden plan 2027

North bed: tomatoes, basil. South bed: beans, squash. #garden #ideas

```
north: 4 x 8 m
south: 3 x 6 m
```
'
note "Home/Gift ideas.md" "28 hours ago" '# Gift ideas

Board game, warm socks, a good pen. #ideas
'
note "Work/Q1 planning.md" "4 days ago" '# Q1 planning

Three goals, owners by Friday.

> Keep it short.
'
note "Travel/Lakeside booking.md" "9 days ago" '# Lakeside booking

Site 14, check-in after 2 pm.
'
note "Travel/Coast road stops.md" "13 days ago" '# Coast road stops

Lighthouse, the bakery by the harbor.
'
note "Travel/Passport renewal.md" "27 days ago" '# Passport renewal

Photos done, form needs a signature.
'
note "Travel/Packing list template.md" "70 days ago" '# Packing list template

Duplicate this for each trip. #packing
'
note "Journal/Morning pages.md" "3 days ago" '# Morning pages

Slept well. Coffee on the porch. #reading
'
note "Home/Paint colors.md" "10 days ago" '# Paint colors

Warm white for the walls, a deeper green for the cabinets.
'
note "Home/Contractor quotes.md" "12 days ago" '# Contractor quotes

Three quotes, the middle one is the most complete.
'
note "Inbox idea.md" "50 minutes ago" 'Call the plumber about the garden tap
'
