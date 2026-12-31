# Boot animation

What you see while IterumOS starts, and while it asks for your disk password.

<p align="center"><img src="preview.gif" alt="Two bars draw in, a dot appears, and a second dot drops from it and lands as an amber square" width="480"></p>

*Recorded from real Plymouth, not a mock-up.*

**The idea:** the logo is a repeat sign from sheet music. Two bars draw in and a dot appears. Then the dot plays again and lands as an amber square: the same thing again, changed. That move repeats until the PC is ready.

## What it shows

| Moment | On screen |
|---|---|
| Starting | A 1.4 second intro, then a 2.6 second loop |
| Disk password | The logo holds still. A prompt, one dot per letter, and a Caps Lock warning |
| Messages, such as a disk check | Text near the bottom |
| Installing updates | A progress bar and percentage |
| Shutting down | The finished logo straight away, then the loop |

It ends as soon as the desktop is ready and never makes the PC wait. For most of each loop nothing moves, and nothing is redrawn then.

## Changing it

**In IterumOS:** Settings, Boot animation. It plays there with every change, also with the question for the disk password. **Use it** puts it on the start screen. The same without a window:

```bash
iterumctl set boot-animation.accent "#18B7A6"
iter boot-animation apply      # or: default
```

Colours in which the question for the password couldn't be read are refused. The system before is kept: if the file the PC starts from can't be made, the usual animation comes back, and if the PC doesn't start twice, it goes back by itself.

The installed system has no Python, so [core/pictures/src/boot.rs](../core/pictures/src/boot.rs) draws the same pictures there. Its test compares them with those of `build.py`.

**In this repository:** the settings are in [settings.json](settings.json):

| Setting | Meaning |
|---|---|
| `background`, `foreground`, `accent` | Colours, such as `#15171C` |
| `wordmark` | Picture of the name. Only its shape is used; it takes the foreground colour. |
| `speed` | 1 is normal, 2 is twice as fast. From 0.25 to 4. |
| `motion` | `false` shows the logo without moving |

Colours that would make the password text hard to read are refused with an explanation.

## Building

```
python boot/build.py
```

This needs Python with Pillow, and makes a Plymouth theme of about 160 KB in `boot/theme/`.

## Testing

```
python -m unittest discover tests
```

checks the builder. The full test runs the theme on real Plymouth, types a password, and measures what appears. It changes Plymouth's settings, so run it in a virtual machine:

```
sudo python3 tests/boot_on_plymouth.py out
```

GitHub runs both on every push.

## Known limits

- **Hiding a message:** `plymouth hide-message` does nothing in Plymouth 24.004.60. Its own `spinner` theme has the same problem. Send an empty message instead: `plymouth display-message --text=""`.
- **Not tested on a physical PC.** It runs during a real start in virtual machines, including Caps Lock detection. See [image/README.md](../image/README.md).
- **Caps Lock text** is English only until translations exist.
