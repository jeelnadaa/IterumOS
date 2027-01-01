# Translations

Every text of the desktop can be translated. The English text is the key, and a text without a translation stays English.

| Language | Programs and menus | Titles and help of settings | Checked by somebody who speaks it |
|---|---|---|---|
| German (`de.po`) | all | all | no |
| Spanish (`es.po`) | all | open | no |

Both were written by an AI. They need a reader who grew up with the language. If something sounds wrong, please correct it.

## Add or correct one

1. Copy `iterum.pot` to `LANGUAGE.po`, such as `fr.po`, or open the file that is there. Programs such as Poedit or Lokalize make this easier.
2. Write each translation behind `msgstr`. Keep `{}` where it is, and the `_` in front of the letter that works with `Alt`.
3. Try it: `msgfmt -o iterum.mo LANGUAGE.po`, copy the file to `/usr/share/locale/LANGUAGE/LC_MESSAGES/`, and choose the language in Settings.

Say things the way people talk, short and friendly. In German, say "du".

## When texts in the code change

`python tools/texts.py` collects them again and adds the new ones to every language. Titles and help of settings come from the program that knows them:

```
iterumctl list --json > schema.json
python tools/texts.py --schema schema.json
```

`python tools/texts.py --check` says whether that was forgotten. GitHub runs it too.

## How it is tested

`tests/desktop/test_designs.py text_german` opens every program and menu in German at five sizes. German words are long, so what fits there fits nearly everywhere.
