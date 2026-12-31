# Screens, sticks, drives and printers

## More than one screen

Plug it in, and the desktop spreads to it. `Super+P` chooses whether both are used, only one, or both show the same.

Under [Screens](setting:screens) you see them as they stand on your desk. Drag one to where it really is, or move it with the arrow keys, so that the pointer goes from one to the other in the right place. Below are the resolution, the size of everything, and which one is the main screen. A resolution nobody confirms goes back after 15 seconds.

```
iterumctl screens
iterumctl screens place HDMI-A-1 left-of eDP-1
iterumctl screens off eDP-1
```

## A picture or a video of the screen

`Print` opens the tools, in the Mac design `Cmd+Shift+5`. Choose **Picture** or **Video**, then drag over an area, click a window, or take the whole screen. A video can have the sound of the system, your microphone, or both.

While it records, a red dot with the time is on the bar. Click it to end. Pictures go to Pictures, videos to Videos.

```
iterumctl screenshot now.png
iterumctl record --sound
iterumctl record stop
```

## A USB stick

Plug it in. It connects by itself, and a message offers to open it. Before you pull it out, click **Remove safely** in the message, or the arrow beside its name in Files, so that everything is written.

What happens when one is plugged in is up to [you](setting:drives.when-plugged-in): say so, open it, only connect it, or nothing.

## The drives in this PC

Files lists them on the left, also a Windows partition beside IterumOS. Click one to connect it. A drive built into the PC asks for the administrator's password.

If Windows still has its drive in use, start Windows and shut it down with **Shut down** while you hold `Shift`. Only then it lets go completely.

## When space gets tight

[Storage](setting:storage) shows how full each drive is and what takes the space, and cleans up what nobody needs: the trash, packages that are installed already, and small pictures of your files.

```
iterumctl drives
iterumctl drives remove holiday
iterumctl drives space
iter clean
```

Formatting and checking a drive is done in the program Disks.

## Printers

Switch it on. In the same network, or on a cable, it shows up under [Printers](setting:printers) by itself and needs no driver. Every program can print on it at once.

```
iterumctl printers
iterumctl printers print office letter.pdf
```
