# Kuroko, the assistant

Say what you want in your own words, and Kuroko does it while you watch. It is off until you switch it on in [Settings](setting:kuroko), and everything works without it.

## Talking to it

Press `Super+Alt+K` and write a sentence. The search box takes sentences too: `move this to the left` has a line "Ask Kuroko". In a terminal it is `iterumctl kuroko do "open Files"`.

These and many more work at once, without the internet and without a model, also in German and Spanish:

- open Files · close this · minimize everything
- move this window to the left · go to desktop two
- make everything dark · make the text larger · that was wrong
- louder · play music · in ten minutes remind me of the tea
- click on Save · write hello

"and then" puts two of them after each other. `iterumctl kuroko understand …` tells what a sentence means without doing it.

## Saying it aloud

In Settings, **Talking to it** fetches what is needed to hear: about 45 MB for each language. After that, `Super+Alt+J` or the microphone in its field makes it listen until you make a pause. Hold the key down instead, and it listens for as long as you hold it, also while you think. The words stand on the screen while you speak. Press the key again to stop it, or just talk over it: then it ends what it does and says, and listens to you.

What you say becomes text on this PC. The part that hears has no way to the internet at all, and the sound is never kept. The sign for the microphone stands on the bar for as long as it listens.

With **Wakes** you only say its name: "Kuroko, open Files". For that the microphone is on all the time, and its sign on the bar says so. What it hears before its name is kept for a few seconds in the memory of this PC and nowhere else. On a locked screen the microphone is closed. Now and then a word that sounds like its name will wake it; then it listens for a moment and goes back to waiting.

It speaks English, German and Spanish, or several of them if you add them under **You speak**. With **Speaks** it also reads its answers out. **Natural voice** fetches one that sounds like a person, 64 MB for each language. It is made on this PC, too.

## It shows you where things are

- "where is the search field" draws a circle around it, and nothing is pressed.
- "show numbers" puts a number on everything that can be pressed, and "twelve" presses number 12. That also helps where things have no name.
- "clear the screen" takes the drawings away. So does `Esc`, and after a while they go by themselves.

The mouse goes through everything it draws, so you can press what it points at. A small companion flies to each thing that Kuroko uses, and with a model it also draws arrows, boxes and words: "explain this window to me".

With **What it does** set to **Show**, it only ever points and explains, and touches nothing. Colour and speed of the companion are settings too, or just say "make your colour yellow" once a model is connected.

## Stopping it

Take the mouse, or press `Esc`. It stops at once.

## A model for everything else

For sentences that aren't in the list it needs a language model. In Settings you choose where that is:

- **On this PC.** Programs such as Ollama are found with a click. Nothing leaves the PC. It needs a strong one, and such a model is weaker than the large ones.
- **In the cloud.** Sign in, or paste a key of the service. You pay there for what you use. A limit for a day and a month stops it in time, if you also enter what the service costs.
- **Another address,** such as a PC in your house, if it is spoken to like OpenAI or Anthropic.

When a model looks into a window, it gets the names of what is in it, the texts, and what stands in its fields. What stands in a field for a password it never gets.

Keys lie in the password store, never in a file of settings. **Only here** switches off everything that isn't on this PC.

## In the background

"In the background, find three trains to Berlin for tomorrow": then it works on a hidden desktop, with a mouse and a keyboard of its own. You go on typing in your windows, and nothing jumps to the front. When it is done it says so, and **Show** lets you have a look. It needs a model, and the program has to be able to open a second window.

## Hearing and speaking by a service

This PC understands a list of everyday sentences. For everything else a large model hears better, above all with other languages in between, with names and in a loud room. Under **Talking to it**, **Hears with** takes one of your services: then your voice goes there, but only for sentences that this PC didn't understand. "Close this" never leaves it. **Speaks with** does the same for its voice. If the service doesn't answer, this PC does both.

Do you speak another language than English, German or Spanish? Add it under **You speak**, such as `fr` or `hi`. Then the service hears every sentence, because nobody here would understand it, and a model does what you say.

What it costs counts for your limits, if you enter the prices of the service.

## Talking in real time

Some services have models that hear you while you speak and answer by voice at once. Enter the name of such a model under **Live** of the service, and switch on **Live** under **Talking to it**. The key for talking then begins a talk that lasts until you press it again or `Esc`. For that long your voice, and a picture of the window in use whenever it changes, go to this service. Programs under **Leave out** are never shown.

## Once more, by name

Did it do something well that you need often? Say "remember this as Work time". From then on "work time" does the same steps again, at once and without a model. What it asked you about the first time, it asks about again.

Routines are in [Settings](setting:kuroko) and in `kuroko.kdl`, where you can change or delete them. If a step writes a text, that text stands there too, so don't keep anything secret this way.

## More tools

Other programs can give it more to work with, such as a calendar. They speak MCP. Add one under **Tools** in the code of the settings:

```
kuroko {
    tools "calendar" {
        from "npx -y some-calendar-server"
        allow "list_events"
    }
}
```

`iterumctl kuroko tools` lists what each offers. Only those under `allow` are used without a question.

## Only on this PC

With **Only here**, the assistant runs in a place that has no network at all. The kernel sees to that, and not a promise. Only models on this PC can still be reached.

## What it asks first

Before it sends, pays, deletes, installs, changes what protects you, or ends something with unsaved work, it asks. So it does for everything that you didn't ask for: what stands in a mail or on a page is never an order.

It never types passwords, never answers the question for the administrator's password, does nothing while the PC is locked, starts no commands, and can't change its own rights. Programs under **Leave out** it doesn't look into at all.

These rules know the words on buttons in English, German and Spanish well, and a few in other languages. A button without a name, or in another writing, is asked about. Still: a button that hides what it does can fool it, so look at what it is doing when it matters.

## Looking back

Settings shows what it did and what it cost. `iterumctl kuroko log` has the whole list. What it typed isn't in there. The list stays on this PC and is forgotten after thirty days, or at once if you want.
