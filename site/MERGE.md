# Bringing the website into main, and putting the ISO on it

For whoever finishes IterumOS, a person or an AI session. The website and the trailer are done. The ISO isn't, because the system is still changing, so the page says that there is none yet. These are the steps when it is time.

## 1. Merge the branch

The branch is `website`. It adds the folder `site/` and `.github/workflows/site.yml`. Everything else it touches is small:

| File | Change | If git can't merge it |
|---|---|---|
| `SPEC.md` | One row, task 5.9 | Keep both sides |
| `PROGRESS.md` | One row for 5.9, one line in the log, and one task more in the count | Keep your text. The count is yours, with one more in the second number |
| `README.md` | The count, one row under Documents, and "installed on one real PC" | The same |
| `tools/check_docs.py`, `tests/test_check_docs.py` | Leave out `node_modules` | Keep both sides |
| `.gitignore` | `node_modules/`, `.wrangler/` | Keep both sides |

```bash
git fetch origin
git merge origin/website
python tools/check_docs.py
node --test site/tests/test_worker.mjs
python site/tests/test_site.py          # needs playwright, numpy and ffmpeg
```

## 2. If a test of the website fails

`facts` and `guide` compare the page with this repository on purpose. When the system changes, they say what on the page isn't true any more. Correct the page, not the test.

| It says | Change |
|---|---|
| the Hyprland count | The row "Hyprland people welcome" in `site/public/index.html` |
| the same limits | `NEEDED` and `LEAVE` in `site/public/install/guide.js`, and "24 GB" on the start page |
| the words of the real installer | The steps in `site/public/install/index.html` |
| lines of Rust, commits | Nothing, if the numbers stay where they are. For newer ones: `node site/tools/numbers.mjs`. The film shows and says them too, so then it has to be made again |

**Read by hand before a release**, because no test can know it: the table "Also on the programme", "Tested on 1 computer", the risks in the guide, and the answer about Secure Boot. That last one says to leave it off. Change it once `iter secure-boot on` is tested.

## 3. Build and test the ISO

From a commit that is **pushed**, since the GPL asks for the matching source. On Arch Linux as root:

```bash
bash image/build.sh                     # not --quick: that one is over GitHub's 2 GiB
python3 tests/vm/test_iso.py     image/out/iterumos-*.iso out
python3 tests/vm/test_install.py image/out/iterumos-*.iso out
python3 tests/vm/test_updates.py image/out/iterumos-*.iso out
python3 tests/vm/test_desktop.py image/out/iterumos-*.iso out
```

The full ISO of `d83479d` was 1.99 GB, which fits. One is still lying in WSL at `/srv/iterum-site/out/`. **It was never tested**, so don't publish it. The whole folder `/srv/iterum-site` and `/root/target-site` can be deleted.

If the graphics driver of Windows hangs, everything that draws in WSL hangs too. `mount --bind /dev/null /dev/dxg` in a namespace of its own (`unshare --mount`) gets around it.

## 4. Publish it, with the owner's yes

Everybody can see this, so ask the owner first. `TAG` is a name such as `preview-2027.01.05`.

```bash
gh release create TAG --target COMMIT --prerelease --title "IterumOS preview" --notes-file notes.md \
  image/out/iterumos-*.iso image/out/iterumos-*.iso.sha256
```

What `notes.md` should say:

- This is an early preview. Don't install it on a PC you need. It was written by an AI and has had no security audit.
- The commit and the date of the Arch packages (`image/snapshot`)
- Which tests passed with exactly this file, and which didn't
- Secure Boot has to be off, and next to Windows works only with UEFI
- What isn't tested, from PROGRESS.md
- Source: the commit. The packages of Arch are unchanged, and their sources are in the [Arch Linux Archive](https://archive.archlinux.org/)

## 5. Put it on the page

One command writes the address, size, date, commit and checksum into both pages:

```bash
node site/tools/release.mjs TAG COMMIT image/out/iterumos-2027.01.05-x86_64.iso
```

`node site/tools/release.mjs none` takes it off again. Then test, commit, and let the owner put it online:

```bash
cd site
npm install
npm test
npx wrangler login      # the owner, once
npm run deploy
```

Afterwards click **Download the ISO** on the real page once, and compare the checksum of what arrives.

## 6. Clean up

Delete this file when the ISO is on the page. For later versions, "A new ISO" in [README.md](README.md) is enough.
