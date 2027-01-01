# Installing IterumOS

This is for somebody who has never installed a system. It takes about half an hour, most of it waiting.

> IterumOS is young. It is tested in virtual machines, not yet on many real PCs. **Back up your files first**, to a drive you unplug afterwards.

## 1. Before you start, in Windows

These four steps are only needed if Windows is on the PC and should stay.

1. **Find your BitLocker key.** Many PCs encrypt Windows without saying so. Open `account.microsoft.com/devices/recoverykey`, or search for *Manage BitLocker*. If it is on, write the key on paper: Windows may ask for it once after the start settings change.
2. **Make room.** Search for *Create and format hard disk partitions*, right-click the drive `C:`, and choose *Shrink Volume*. 60 GB (60000 MB) is enough to try it, 150 GB is comfortable. Leave the new space empty. The installer can do this step too, unless BitLocker is on.
3. **Shut Windows down completely.** Hold `Shift` while you click *Shut down*. Otherwise Windows only sleeps, and its files can't be touched safely.
4. **Know your keys.** Each maker has its own key for the start menu of the PC, pressed several times right after switching on: often `F12`, `F11`, `F9`, `F8` or `Esc`, and `Del` or `F2` for its settings.

## 2. Make the USB stick

You need a stick with 4 GB or more. **Everything on it is erased.**

1. Get the `.iso` file and the `.sha256` file next to it.
2. Check that it arrived whole. In Windows, open *Terminal* in that folder:

   ```
   Get-FileHash .\iterumos-*.iso
   ```

   The long number has to be the one in the `.sha256` file.
3. Write it with [Rufus](https://rufus.ie) on Windows: choose the stick, choose the ISO, press *Start*. If it asks how, choose **DD image mode**. On Linux or a Mac, use balenaEtcher or `dd`.

## 3. Start from the stick

1. Put the stick in and switch the PC on. Press the key for the start menu and choose the USB stick.
2. If the PC says that the stick isn't allowed, **Secure Boot** is on. Open the settings of the PC, look for *Secure Boot* under *Security* or *Boot*, and switch it off. You can switch it on again after installing, see below.
3. After a moment the desktop is there. Choose how it should feel. **Nothing on your PC has changed yet**, so try Wi-Fi, sound, the touchpad and the screen first. What doesn't work here won't work after installing either.

## 4. Install

Open **Install IterumOS** from the message or the Start menu. It asks four things:

| Page | What to choose |
|---|---|
| Language | Your language, keyboard and time zone |
| Where | **Next to what is there** keeps Windows. **Use the whole disk** erases everything. **Use one partition** is for those who know which |
| You | Your name and a password. Leave *Encrypt the disk* on, above all on a laptop |
| Last look | A picture of the disk before and after, and what will be lost. **Until you press *Install* here, nothing changes** |

At the end it shows a **recovery key**. Write it on paper. It opens the disk if you forget the password, and it is never shown again.

Then restart, and take the stick out when the screen goes dark. If Windows is there too, a menu lets you choose at every start.

## 5. Afterwards

- **Graphics by NVIDIA?** Open *Settings, Drivers*. A click gets the fast driver, which games need. Until then the desktop works, but games are slow.
- **Your files from Windows:** *Settings, Move in* brings documents, pictures, bookmarks and the wallpaper.
- **Secure Boot on again:** `iter secure-boot on` makes a key for this PC and tells you what to do.
- **Backups:** *Settings, Backup*.

## If something goes wrong

| What | What helps |
|---|---|
| The PC goes straight to Windows | Its start menu puts Windows first. Open it with its key and choose *IterumOS*. To keep it so, change the order in the settings of the PC |
| Windows asks for a BitLocker key | Type the one from step 1. It asks once |
| The clock in Windows is wrong | The installer takes care of it when Windows is there. If not: `sudo timedatectl set-local-rtc 1` |
| IterumOS doesn't start any more | After two tries it goes back to the state before the last update by itself. If not, start from the stick and open the installer: it offers to repair it |
| You want it gone | In Windows, delete the two partitions it made in *Create and format hard disk partitions*, and make `C:` larger again. In the settings of the PC, remove the entry *IterumOS* or *Linux Boot Manager* |

Everything the window does also works in a terminal: `iterum-install help`.
