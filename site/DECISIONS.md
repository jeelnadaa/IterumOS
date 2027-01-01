# Decisions about the website and the trailer

The owner answered eight questions and then left, and asked for everything else to be decided and written down. Newest last. The decisions about the system itself are in [../DECISIONS.md](../DECISIONS.md).

## What the owner decided

| Question | Answer |
|---|---|
| Which idea? | "Go all out, take whichever you like" |
| Tested on what? | Installed on the owner's laptop, one computer |
| Where is the ISO? | On GitHub. First published by the agent, then changed: later, by the other session |
| Who puts the site online? | The owner. The agent prepares it |
| A voice? | A free AI narrator. Later: it has to sound like a person, with reactions |
| Which shape of film? | Horizontal only |
| Which names? | jeelnadaa and Claude |
| Changes to the film | Say which word the human typed, after a pause. No "Take it from the top". No spoken line about Latin: AGAIN turns straight into ITERUM, with a ta-da. Then: new numbers, six questions about Rust, "why not", no more sheet music, "cook it", nobody says the name at the end, a better voice |
| Git? | A branch and a pull request |

## What was decided without the owner

| # | Question | Chosen | Why | How to change it |
|---|---|---|---|---|
| 1 | What is the idea? | The logo is the cast. The circle is the human, the square is the AI that repeats it, changed. The human conducts and only ever says "again", which is *iterum* in Latin | It is true, it is a joke about vibe-coding, and it explains the name and the logo at the same time. Nobody else can use it | – |
| 2 | What does the page do that no other does? | Visitors vibe-code it: a box takes wishes, really changes the page, shows the "line of config" and can undo everything | It is the parody, and it shows what the system promises: change anything, take it back | `public/js/prompt.js` |
| 3 | A real AI behind the box? | No. A list of words, and the source says so | Free, private, instant, and it can't say something embarrassing | – |
| 4 | Which typeface? | Our own, Da Capo, made of the logo's bars, circle and square. A letter that comes back in a word turns square by itself | A bought or common one would look like every other page. It is 5 KB | `public/js/glyphs.js` |
| 5 | Which colours? | Each part takes them from one wallpaper of the system | The IterumOS design does the same. Black with amber alone would have looked like every page for developers | `public/style.css` |
| 6 | Drawings or real pictures? | Only photographs of the real desktop, 23 on the page, taken by a script | People decide by them. A drawing would be a promise | `tools/capture.sh` |
| 7 | How honest? | Very. The risks come before the instructions, "153 options are missing" is on the page, and so is "nobody has read it all" | Somebody will put this on a PC they love. And it is funnier | `public/index.html` |
| 8 | Which numbers? | Counted by a script up to one commit, `e2388d2`: 71,631 lines of Rust, 38 commits, 42 hours. A test compares them with git. The narrator says them too, so a new count means recording one line again | The owner wanted the newest ones. 42 is a good place to stop, and the film says so | `node site/tools/numbers.mjs` |
| 9 | "Built in Rust"? | "Built in Rust. Not only Rust.", with every part and its language | The kernel, GTK and most of the rest are C | – |
| 10 | Where does the music come from? | Written as code, from the two notes that DESIGN.md plans as the startup sound, and played with public-domain recordings of a real orchestra | No licence can ever be a problem, on any platform | `trailer/score.py` |
| 11 | Which voice? | Ming 3.0 with its voice "George". In blind tests the best rated free voice that fits into this laptop and may be used in public. He laughs and sighs out loud | The owner found Kokoro too much like an AI, and Maya1 good but not the best. ElevenLabs had credits for about one sentence | `say` in `trailer/script.json` |
| 12 | How long is the film? | 2 minutes | Six questions about Rust instead of three, and a laptop in a frying pan need time | `stretch` in `trailer/script.json` |
| 13 | How fast may it cut? | Never more than three flashes in a second, and a test measures it | The first version flashed eight times. That can cause seizures | – |
| 14 | Which ISO? | None yet. The owner decided on 2027-01-01 that the session that builds the system does it later, with [MERGE.md](MERGE.md). The page says so, and one command puts an ISO on it | The system changes every hour | `tools/release.mjs` |
| 15 | Is a server needed? | No. Files, and forty lines that send the film in pieces | Safari doesn't play it otherwise | `src/worker.js` |
| 16 | Count visitors? | No. No cookies, no fonts or scripts from others | The system promises no tracking, so its page can't do it | – |
| 17 | Is sound on? | Off until somebody turns it on. Pressing Play or Conduct turns it on | Nobody likes a page that starts to play | – |
| 18 | README said "virtual machines only" | Changed to one real PC, as the owner said | Two pages that disagree cost trust | – |

## What the owner should look at

- **The installation on the laptop** is on the page because the owner said so. [PROGRESS.md](../PROGRESS.md) still says that a physical PC isn't tested, in 1.2 and other places. That should be updated by somebody who knows what worked there.
- **The laptop's model** is on the page. It was already public in SPEC.md.
- **The name.** SPEC.md asks for a trademark search before the first release.
- **Rufus and the removal steps** are described from documentation and from the installer's code. Nobody has followed them on a real PC yet.
