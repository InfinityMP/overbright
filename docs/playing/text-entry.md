# Typing text

The front end's text boxes take text from the keyboard, from a paste, from on-screen keys that a pad or the mouse
works, and the box is reachable by all three. Today the box is the **profile name** ("Create Profile", opened by Start
New Career and the Profile Manager's Create). The same keys and rules are what the online screens use for a game
name, a server address and a join code (online play is [experimental and off by default](online.md)).

## As the original has it (the default)

The name box is the original's editor: up to **7 letters and digits**, starting as "NAME". Type to add to it
(Backspace erases, so erase "NAME" first), Enter accepts, Escape goes back. An Enter pressed as the very first key is
ignored, as in the original (traced, 0x5512B9). A pad with the Modern layout can change the last letter with the d-pad
([Controller support](controller-support.md)). Nothing else is added: no paste (inferred: its character filter, 0x4FF310, drops the control character Ctrl+V sends) and no on-screen keys; whether the original's name box answers the mouse is open (Overbright's does not).

## On-Screen Keys and Paste (opt-in)

Switch it on in **Settings > Enhancements > Controller > On-Screen Keys and Paste** (or the Enhancements page; Off is the
original's box; Restore Native turns it off). It adds:

| Input | What it does in the name box |
|---|---|
| Keyboard | Typing and Backspace as above. **Ctrl+V** or **Shift+Insert** pastes. **Tab** shows or hides the on-screen keys. |
| Pad | **Select** shows the keys. With them up: the d-pad or left stick moves, **Select** types the key, the **top button** (Y on an Xbox pad) erases, **Back** hides them. The **Done** key accepts the name. |
| Mouse | A click on the name box shows the keys, hovering a key focuses it, a click types it, a click away from them hides them. |

With the keys up the keyboard's arrows move, **Enter** types the focused key, **Escape** hides them and **Tab** hides
them too. The keys are letters (upper or lower case, the **abc** / **ABC** key flips them) and digits, then **Erase**
and **Done**. The name keeps the original's rules whatever the input: letters and digits only, at most seven; a
paste keeps the first line of the clipboard, drops what the box does not take and stops when the box is full (the
box still starts as "NAME", so erase it first to paste a whole name). Pasting counts as a key: an Enter straight after
it is a real Enter.

The keys are drawn in the game's own font under the name box, so they scale with the window at every size and
aspect ratio, and the mouse hits them at the sizes the [resolution matrix](resolutions.md) covers.

## The online text boxes

The online screens' boxes use the same on-screen keys and the same paste, under their own rules:

| Box | Takes | Up to | Paste |
|---|---|---|---|
| Game name | letters, digits, space and `- _ . '` | 24 | the clipboard's first line |
| Server address | letters, digits and `. : - _ [ ] %` | 64 | the clipboard's first line |
| Join or room code | letters, digits and `-` | 40 | the whole clipboard with spaces and line breaks dropped |

A box with a space key has a **Space** key; the others do not. Nothing you paste is run or shown as anything but text.
