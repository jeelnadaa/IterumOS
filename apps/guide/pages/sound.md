# Sound

Click the loudspeaker on the bar. The arrow beside the slider lists every loudspeaker, headphone and screen; the one below lists the microphones. One click changes it, and what plays moves along.

- **Music on the speakers, the call on the headset**: open the list and choose a device for each program.
- **On several at once**: tick them in the same list.
- **Headphones unplugged**: what plays is paused, so a loudspeaker doesn't start by surprise. [Not for you?](setting:sound.pause-when-unplugged)
- **After the next login** it is as you left it: what plays together, noise removal, and devices you have hidden.

More, such as balance, noise removal and a test sound, is under [Sound](setting:sound).

```
iterumctl sound
iterumctl sound output headset
iterumctl sound program 42 device speakers
iterumctl sound together speakers tv
iterumctl sound noise on
iterumctl sound hide tv
```

Headphones without a cable: see [Bluetooth](page:bluetooth).
