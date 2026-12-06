# Putting the library live on Cloudflare R2

**In short**
- music2's library (the registry) is built and tested but not live. This is the brief for putting it live:
  - Cloudflare R2's bucket and its web addresses;
  - music2 reading the library by default, in a new release;
  - the registry repo;
  - the 11 recorded packs listed (84 instruments), waiting on the project's server.
- The owner asked for it on 2026-12-05 and leaves the technical choices to you: decide by best practice, write down why, and keep what you tell them short and plain.
- Work on this branch, `r2-deploy`. It holds this brief, and the music2 changes in step 2 go here too.

## Read first

1. [AGENTS.md](../AGENTS.md): the repo's rules, which all hold.
2. [HANDOFF.md](../HANDOFF.md): the owner's items, "The registry, live".
3. [registry/README.md](../registry/README.md): the plan. Its "Setting it up" section is the checklist; this brief adds what it lacks.
4. [The packs design](designs/packs/design.md), decisions D1 (R2), D2 (names), D6 (licences), D9 (10 GB) and D10 (the address).
5. [The contract's Registry rules](architecture.md#registry), REG-1 to REG-11.

## Where things stand (2026-12-05)

- **The repo moved on 2026-12-05.** It is `BreadBowlAI/music2-daw`: the org is named `BreadBowlAI` again (it was `BreadBowl-AI`), and the repo `music2-daw`. The guide's website is https://breadbowlai.github.io/music2-daw/.
  - GitHub forwards the old repo addresses, but only until someone takes the free name `BreadBowl-AI`. Use only the new ones.
  - `OURS = "BreadBowlAI"` in `core/song/src/registry.rs` is right as it is: `@m2/` packs come from `https://github.com/BreadBowlAI/…`.
  - Merge `main` into this branch before you start.
- **The latest release, 0.3.0, has `m2 registry`.** Tested on the server:
  - its `m2 pack check` passes all 11 packs below;
  - its `m2 registry add`, `pending` and `build` listed and built `@m2/basses` into a scratch bucket (4 items, 4 previews, 738 files), and the pack's hash didn't change (`~/m2-runs/instruments/inst2/r2test/`).
- **Pull request #183** (branch `instruments`: `@m2/keys`, the organ and electric pianos tuned against recordings) waits for the owner's verdict by ear. Don't merge it unless the owner says so.
- **The registry template** is `registry/`: README, `tags.txt`, `.github/workflows/{pull-request,main}.yml`, `CODEOWNERS`, `dependabot.yml`. `main.yml` has placeholders: `M2_VERSION`, `M2_SHA256`, `BUCKET_URL`, and `R2_BUCKET: "music2-packs"`.
- **`DEFAULT_REGISTRY` is empty** (`crates/editor/src/get.rs`; `get_tests.rs` asserts it until the owner picks the address). Today the library works only with `M2_REGISTRY` or `registry` in `~/.music2/settings.json`.

### The packs to list

All are version 0.1.0, outside the repo, under `~/m2-runs/instruments/` on the server. Each has an `m2pkg.toml`, README, LICENSE and `m2pack.json`. Every source, its licence and sha256 are in `inst2/sources.md` (the keys' references: `inst2/sources/sources.md`).

| Pack | Folder | Instruments | Licence | `.tar.gz` |
|---|---|---|---|---|
| `@m2/guitars` | `inst2/packs/guitars` | 6 | CC0-1.0 | 107 MB |
| `@m2/basses` | `inst2/packs/basses` | 4 | CC0-1.0 | 136 MB |
| `@m2/mallets` | `inst2/packs/mallets` | 7 | CC0-1.0 (its steel pan is Unlicense; both texts in LICENSE) | 137 MB |
| `@m2/world` | `inst2/packs/world` | 14 | CC0-1.0 | 107 MB |
| `@m2/woodwinds` | `inst2/packs/woodwinds` | 14 | CC0-1.0 | 107 MB |
| `@m2/orchestral-percussion` | `inst2/packs/orchestral-percussion` | 6 | CC0-1.0 | 87 MB |
| `@m2/strings` | `orch/packs/strings` | 13 | CC0-1.0 | 119 MB |
| `@m2/brass` | `orch/packs/brass` | 9 | CC0-1.0 | 76 MB |
| `@m2/classic-keys` | `world/packs/classic-keys` | 6 | CC0-1.0 | 95 MB |
| `@m2/hollow-body-guitars` | `world/packs/hollow-body-guitars` | 4 | CC0-1.0 | 61 MB |
| `@m2/grand-piano` | `world/grand-piano` | 1 | CC-BY-3.0 (Salamander: keep its credit) | 247 MB |

About 1.3 GB in all. Every licence is one D6 allows.

Not these, which the second round replaced:
- `world/packs/orchestral-extras`: its instruments moved into other packs;
- `orch/packs/woodwinds`, `orch/packs/orchestral-percussion` and `world/packs/world`: older copies.

## Ask the owner first, in one short message, with a recommendation each

1. **The app's address for the library.** It is `packs.<a domain on their Cloudflare account>`; ask which domain. The bucket's `r2.dev` address is only for the robot: Cloudflare limits its rate, and it has no cache.
2. **How Cloudflare gets set up.** Recommend that the owner clicks step 1 in Cloudflare's dashboard (about 10 minutes; you write each click out for them), and types the R2 key into GitHub themselves, so no agent sees it. The other way: a Cloudflare API token limited to R2 and that one name, given to you in an environment variable, never in chat or a file.
3. **OK to make these public:**
   - the repos `BreadBowlAI/music2-registry` and `BreadBowlAI/music2-packs`;
   - the bucket;
   - music2 **0.4.0**, with step 2's changes and #183 if they approve it.
4. **Who reviews the registry's pull requests.** CODEOWNERS needs a GitHub user or team. The template's `@BreadBowlAI` isn't one: it is the org itself, which GitHub reports as an unknown owner.

## Rules

- **Secrets.**
  - Never put a secret in a file, a commit, a log, a command line, or a message.
  - The R2 key goes only into the registry repo's `bucket` environment: typed there by the owner, or by `gh secret set --env bucket` reading an environment variable.
  - Never print one to check it.
- **Scratch `HOME`** for anything that runs music2, with `M2_AUDIO=none`, `M2_MIDI=none` and `M2_REGISTRY=none` (unless it reads a registry on purpose), and `CARGO_HOME` and `RUSTUP_HOME` set to the real ones. Never touch the real `~/.music2` or `~/Music`.
- **Building:** `--locked`, never `cargo update`. Tests first. Never weaken a test. Contract first.
- **One check at a time:** one `ci/check.sh --pr` at a time on the server (`flock ~/m2-runs/check.lock`).
- **Long jobs and waits:** run long jobs where the owner can watch them (`~/m2-runs/tw`, tmux session `m2-sh`). Never send keys to a tmux session you didn't start. Every wait has a time limit. Never `pkill` by pattern.
- **The packs' sounds:** don't change them. Report a real problem instead.

## Steps

### 1. Cloudflare: the bucket and its two addresses

- An R2 bucket named `music2-packs` (the name `main.yml` uses), location automatic.
- Its **public development URL (`r2.dev`)** turned on. That is `BUCKET_URL`, which the robot reads with `--from`: the bucket itself, never a cache in front of it.
- A **custom domain** `packs.<domain>` connected to the bucket (R2, the bucket, Settings, Custom Domains). That is the app's address.
- An **R2 API token** with Object Read & Write on that one bucket. It gives `R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY`, and the endpoint `https://<account id>.r2.cloudflarestorage.com` (`R2_ENDPOINT`).
- The copy job sets each file's cache itself (read `main.yml`): blobs for a year, `catalog.json` for 300 s. Add no cache rule that overrides that.

### 2. music2: the default address and the reviewer (on this branch)

> **Done (2026-12-06).** The address is `https://music2-packs.suite2.app` (Cloudflare's free certificate covers one level under `suite2.app`). The reviewer is the owner's account, `@jerrydough`. With a default, every test, suite and check runs with `M2_REGISTRY=none`, which REG-11 now names, so none reaches the internet.

- **`registry/.github/CODEOWNERS`**: the reviewer from question 4, in place of `@BreadBowlAI`.
- **`DEFAULT_REGISTRY`** = `"https://packs.<domain>"`. Also change:
  - REG-11's "stays empty until the owner picks the bucket's address", to name it;
  - `get_tests.rs`'s assertion, to the address (the test was waiting for this; it isn't weakened);
  - [the guide's library page](guide/library.md): the library now works with no setting.
- **The bundled packs' `repository` lines** say `https://github.com/BreadBowlAI/music2`: the right owner, and the repo's old name, which GitHub forwards to `music2-daw`. Changing them changes released versions' bytes, which needs a version bump each (P5). Leave them for each pack's next real change, and add a line to [gaps.md](gaps.md).
- **Land it:** run `ci/check.sh --pr`, open the pull request, then `~/m2-runs/land.sh <pr> <worktree> <branch>`. It waits for `ci-ok`, merges `main` in only on a conflict, then merges through the merge queue.

### 3. music2 0.4.0

- Follow the release process: `.github/workflows/release.yml`, [docs/releases/](releases/), and how 0.3.0 was cut (HANDOFF.md).
- Note the SHA-256 of `m2-0.4.0-linux-x86_64.tar.gz` from the release's `SHA256SUMS`.
- If the owner doesn't want a release yet, the robot can run on 0.3.0 (tested): its owner check names `BreadBowlAI`, the org's name again. But the app still needs `M2_REGISTRY` until a release sets `DEFAULT_REGISTRY`. Say so, and recommend the release.

### 4. The registry repo

- Make `BreadBowlAI/music2-registry` (public) from `registry/`, as it is after step 2.
- In both workflows:
  - `M2_VERSION` = `0.4.0`, `M2_SHA256` = its hash;
  - `BUCKET_URL` = the `r2.dev` address;
  - in `main.yml`, `R2_BUCKET` = `music2-packs`.
- An environment `bucket` whose deployment branches are `main` only, with the three secrets `R2_ENDPOINT`, `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY` (see Rules).
- Protect `main` exactly as the README's table says. Leave auto-merge off. Don't make the robot's check required.

### 5. The packs: their repo, their releases, their listing

- **The packs' repo.** Make `BreadBowlAI/music2-packs` (public): a folder for each pack, with its README, LICENSE, and the tools and specs that built it (on the server: `inst2/guitars/tools`, `inst2/mallets/tools`, `orch/tools`, `world/tools`). No recordings: they ship in each release's `.tar.gz`.
- **Each pack in the table.** Work on a copy, since `registry add` writes `m2pack.json`:
  1. In its `m2pkg.toml`, set `repository = "https://github.com/BreadBowlAI/music2-packs"`. `@m2/grand-piano` has no `repository` line yet: add one.
  2. In a clone of the registry repo: `m2 registry add <registry> <copy> --source https://github.com/BreadBowlAI/music2-packs/releases/download/<name>-0.1.0/<name>-0.1.0.tar.gz`. It checks the pack, writes its `m2pack.json`, and writes the pack's file in `packs/@m2/`.
  3. Change nothing in the copy after that. From the folder that holds it, run `tar -czf <name>-0.1.0.tar.gz --exclude='.*' <name>`: the folder named as the pack's last part, as the README's step 5 says.
  4. Make the release `<name>-0.1.0` in `music2-packs`, with the `.tar.gz` attached.
- **The listing.**
  - Open one pull request to the registry with all 11 pack files.
  - Read the robot's summary: each version fetched, its files the ones its hash names, checked, and previewed.
  - The owner (or the reviewer from question 4) merges it.
  - `main.yml` then builds and copies into the bucket. Read its summary: a version left out makes its last job fail.

### 6. Check it from outside

- `curl -sI https://packs.<domain>/catalog.json` and the `r2.dev` address both answer 200.
- In a fresh scratch `HOME`, with `m2` from the 0.4.0 release and no `M2_REGISTRY`:
  - `m2 pack get @m2/<name>` installs each of the 11;
  - a song that plays one renders;
  - the app, under Xvfb, shows them in ⌘F's "From the library", with previews.
- Use a fresh `HOME` each time: a store never replaces a version it already holds, even when its files differ.

### 7. Write it down

- `HANDOFF.md`: the owner's item "The registry, live" is done, and how. `docs/gaps.md` #39: what's left.
- `registry/README.md`'s "Setting it up": which steps are done.
- Ask before deleting anything on the server, such as the packs' folders once they are live.

## Known, and not part of this

- **Previews:** a registry's preview plays around middle C, so the glockenspiel, piccolo and tubular bells get none (gaps.md).
- **Tags:** the packs use only words already in `tags.txt`. New words (folk, country, mallets, harp, baroque) are the owner's call: a pull request to the registry's `tags.txt`.
- **Levels:** the recorded packs follow two level rules. The orchestra's sets a note at −20 LUFS, the others a phrase at −22 (gaps.md).
- **The University of Iowa's recordings** (every marimba note) aren't used: their terms name no licence. That's the owner's call.

## Report to the owner

Keep it short and plain. Say:
- the two addresses;
- what is live: packs, instruments, MB;
- what you checked from outside;
- what is left for them, such as a Cloudflare cache purge after a take-down (the README says how).
