# Updating Overbright

The launcher can tell you when a newer Overbright has been released and, for a copy you unpacked yourself, install it.
It is off until you allow it, and it only ever changes Overbright's own program files.

## The check

- **The question.** The first time the launcher's main page opens after this feature arrived, it asks "Check for new
  versions when Overbright starts?" Answer Yes or No (the keyboard and the controller work as everywhere in the
  launcher). Escape closes the question without an answer; it comes back at the next start.
- **No is no.** Until you have answered, and when the answer is No, the launcher makes no network request at all.
- **What is sent.** With the check on, once per start and in the background, the launcher asks GitHub for the public list
  of Overbright's releases. Nothing else is sent: no account, no identifier, no body. GitHub sees the address the request
  comes from, as for any web request. If the check fails, the launcher carries on: the main page says nothing, a note under
  **New versions** (Settings › Advanced) says that there was no answer, and the reason is in the launcher's log.
- **Switching it off (or on) again.** Settings › Advanced › **New versions**, at any time. For a single run,
  start the launcher with the environment variable `OVERBRIGHT_NO_UPDATE_CHECK=1`.

When a newer release exists, the main page says "Overbright X.Y.Z is available" with **Release notes**, which opens the
release page in your browser.

## Installing

If you installed Overbright from a package manager, the launcher only tells you that a new version exists; the package
manager does the updating.

For a copy you unpacked yourself, a button next to the notice downloads the release for your system. The download is
checked against the checksums published with the release; if it does not match, nothing is installed. The new files are
unpacked into a hidden folder inside your install, and **Start the new version** then swaps them in **in place**: the
files of the release replace the files of the same names in the folder Overbright runs from, whatever that folder is
called, and the new version starts from there. No second Overbright folder is made.

The install folder may be shared with other things, for example the game's own files (Overbright unpacked into the game
folder). The update only ever writes the file names that are in the release; the game's files, your saves, settings, mods,
the asset cache and a portable install's `portable.txt` and `data` folder are not touched, and nothing else in the folder
is deleted. Your settings, including the game folder, stay exactly where they were, so the new version finds them. If
the swap fails halfway, every file is put back and the install is as it was.

## The replaced files stay until the new version has run

The files that were replaced wait in the hidden folder `.overbright-update-backup` inside the install. They stay until the
new version has started the game once; the next time the launcher starts, they are removed. (On Windows a file whose
program is still running cannot be removed; it is tried again at the next start.)

If the new version does not start, the launcher's recovery page offers **Go back to Overbright X.Y.Z**: it puts the old
files back and starts the old version.

## If an earlier update left a second folder

Versions up to 0.8.1 unpacked an update into a new folder next to the old one, named after the release (for example
`overbright-0.8.1-windows-x86_64`). If that copy asks for the game folder again, choose it once in the launcher: it is kept
from then on. Your other settings were copied with the portable `data` folder, or live in your user folder and were never
moved. Later versions' updates replace that copy's files in place. A later launcher in such a copy also looks in the old
folder, and in the game folder the old install kept, when it looks for the game. The old folder is not removed while it
holds your game or your settings; once the new copy works you can delete the old Overbright files yourself.

More detail: [the launcher](../launcher.md#updates).
