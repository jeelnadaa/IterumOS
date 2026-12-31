# Coming from Windows

The Windows design has the taskbar, the Start menu and the shortcuts where your hands expect them.

| In Windows | Here |
|---|---|
| Start menu, `Win` | The same |
| Settings, `Win+I` | [Settings](open:org.iterum.Settings) |
| Explorer, `Win+E` | Files |
| Task Manager, `Ctrl+Shift+Esc` | The same |
| Microsoft Store, or a download | [Store](open:org.iterum.Store) |
| Snap, `Win+←` and `Win+Z` | The same |
| Clipboard history, `Win+V` | The same |
| Control Panel | Everything is in Settings |
| `C:\Users\you` | Your folder, first in Files |
| Drive `D:` | Under Drives in Files |

## Bring your things

If Windows is still on this PC, connect its drive in Files or under [Storage](setting:storage). Then [Move in](setting:move-in) copies your files, bookmarks and wallpaper. It only reads from Windows, and nothing of yours here is ever replaced.

```
iterumctl move-in
iterumctl move-in files Ada
```

Files that are only in OneDrive's cloud aren't on the drive. Let Windows download them first. Wi-Fi passwords stay in Windows, which locks them to itself.

## What is different

- **Programs come from the Store**, not from websites. They update together, and nothing asks you to restart in the middle of work.
- **There is no `C:`.** All drives are parts of one tree. Your things are in your folder.
- **Programs for Windows** don't run by themselves. Look in the Store first: most have a version for Linux or a good replacement.
- **Your Windows is still there** if you installed beside it. Choose it when the PC starts.

## Programs for Windows

Open an `.exe` in Files. A window offers to look for the same program for Linux, which is usually better, or to run it with Bottles. Many programs work that way, but not all, and games with cheat protection usually don't.
