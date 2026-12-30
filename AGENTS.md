# Rules for working on IterumOS

These apply to every person and every AI agent that changes this repository. If a rule and a deadline conflict, the rule wins.

## Before you start

1. Read [PROGRESS.md](PROGRESS.md) for the current state and [SPEC.md](SPEC.md) for the task you are doing.
2. Work on one task ID at a time, such as `1.2`. If the work has no ID, add it to the spec first.

## Testing

Every implementation is tested. No exceptions for small or obvious changes.

1. Write tests for what the task's "Finished when" says, for failure cases, and for each bug fixed.
2. Run the tests yourself and read the output before saying anything passes.
3. Test the real thing where possible. A mock of the part being tested proves nothing.

**Never cheat a test.** That means never:

- delete, skip, mute or weaken a test to make it pass
- write code that detects a test or returns the expected answer
- change the expected result to match wrong behaviour
- swallow an error, or retry until a flaky test happens to pass
- say "passed" for something that was not run

If a test is truly wrong, fix it in its own commit and explain why. If something can't be tested yet, write **Not tested** and the reason in PROGRESS.md. A failing test reported honestly is fine. A hidden one is not.

## Documentation

Documentation is part of the change, not a later step.

- Every feature explains what it does, how to use it and how to test it.
- Every setting has help text a new user can understand.
- Comments explain why, not what.

## Keeping the plan true

| When | Update |
|---|---|
| The plan or a decision changes | SPEC.md **first**, then the code |
| A task starts, finishes or gets stuck | PROGRESS.md |
| Something a visitor would notice changes | README.md |
| Look, logo or wording rules change | DESIGN.md |

SPEC.md and PROGRESS.md must list the same phases and tasks. `python tools/check_docs.py` checks this.

A task is **Done** only when its "Finished when" is met, its tests pass and its documentation is written.

## Commits and checkpoints

1. Commit each working step. Don't save up a day of changes.
2. Before each commit run `python tools/check_docs.py` and the tests for what changed.
3. Push to `main` after each checkpoint, then check that the GitHub checks pass. If they fail, fixing them comes first.
4. If unfinished work must be saved, commit it with `WIP:` and say what is broken.
5. Never force-push `main`, and never skip hooks or checks.
6. Commit messages say what changed and why, starting with the task ID: `1.2: build ISO with archiso`.

## Safety

- This repository is **public**. Never commit passwords, keys, tokens or personal information.
- Never add Microsoft or Apple logos, icons, fonts, sounds or wallpapers, or anything else without a clear licence. Record the source and licence of every asset.
- Never test disk, boot or installer code on a real computer without its owner's clear permission. Use a virtual machine.
- Build only from sources with a pinned version and checksum.
- `unsafe` Rust needs a written reason and a second reviewer.

## Licences

- Contributions use the licence of the folder they are in: GPL-3.0-or-later, or MIT OR Apache-2.0 in `kit/`.
- Every new code file starts with an `SPDX-License-Identifier` line.
- Nothing in `kit/` may depend on or copy from GPL code, or add-ons would have to be GPL too.
- Before adding a library or copying code, check that its licence fits and keep its notices.

## Quality

- A change that breaks a speed budget in SPEC section 9 is not finished.
- Everything a user can do in a window must also be possible in a file or by command, and the other way round.
- Everything works with the keyboard and a screen reader.
- Prefer deleting code to adding it, and an existing library to a new one.
