# One sandbox per package on the web

**In short**
- On the web, every kernel state of one package in a plan lives in one sandbox: one WebAssembly instance and its one memory, as a voice pool's states already share one. The app doesn't change: there each box keeps a sandbox of its own.
- **Why:** each sandbox is a WebAssembly memory, and Chrome 133 reserves 8 GiB of address space for each one. A tab holds about 125 ([web-engine.md](web-engine.md), its risks; [gaps.md](../../gaps.md) #64). `examples/sounds` needs 139, so it can't play in a tab, and a real song of 50 tracks would need hundreds. With one sandbox per package, a song needs as many sandboxes as the packages whose kernels it plays: `sounds` needs 4.
- **The owner's choice, 2026-11-28** ("Okay just do the web only"). Sharing in the app would cost two things. Speed: the app plays kernels on several cores at once, and one sandbox is entered by one thread at a time. Isolation: one crash would silence every state of that package. The web runs on one thread anyway (the web engine note, decision 5).
- **How:** the kernel host decides. The web's host (the Cargo feature `web-host`) hands each box its own *share* of the plan's one instance for its package. A share keeps the box's own seal, its birth cap and its fault, so the runtime's layout code (boxes, moves, drops) doesn't change. wasmtime's host shares nothing.
- **The same bits:** a state's results depend only on its own bytes, its inputs and the module's sandbox-wide data, all of which ABI-5 already makes the same in any sandbox. One thing had to change for that: the web keeps one asset table per instance, not per box, because a kernel may key its sandbox-wide data by an asset's handle (`@m2/wavetable`'s shelf does).
- Status: **built, 2026-11-28** (track `web-share`), after the owner's yes to the direction. Measured, sandboxes once a song plays, the app's against the web's: `examples/sounds` 139 against 4, `templates/starter` 37 against 3, `examples/first-song` 26 against 2; every one of the 13 songs holds no more than its modules. All 26 renders keep their bits in Node and in a Chrome Worker, and `starter` plays 30 s in real time with no underrun. What is left is for the day the web swaps plans ([the table](#4-the-build-in-small-tracks)).

## Words used here

| Word | Meaning |
|---|---|
| kernel | a small sound part in WebAssembly, such as a filter ([kernel-abi.md](../../kernel-abi.md)) |
| state | one kernel's data for one use of it: a filter on Bass and the same filter on Keys are two states |
| sandbox | one instance of a package's kernel module and its one memory, the only bytes that code can touch ([RENDER-32](../../architecture.md#engine-shape-step-7)) |
| box | what a live edit moves whole between plans: a kernel outside an instrument, or an instrument's voice pool |
| plan | one build of the song's graph, with its boxes; a live edit makes a new plan and moves the boxes it keeps |
| kernel host | the code that makes sandboxes and calls into them: wasmtime in the app, the browser's WebAssembly on the web |
| share | on the web, one box's handle on its plan's instance for its package: its own seal and limits, the instance's memory |
| seal | the point after a sandbox's birth from which its memory may not grow |
| sandbox-wide data | data a module keeps in its own static memory for every state of the sandbox, made only at a birth (ABI-5) |
| trap | a WebAssembly call that fails: a crash, or an `unreachable` from a Rust panic |

## 1. What a sandbox holds today, and why

**One box, one sandbox** ([RENDER-32](../../architecture.md#engine-shape-step-7)). A kernel outside an instrument has a sandbox of its own (`KernelInst::own`). An instrument's voice pool has one sandbox for each package its voices run kernels of (`VoicePool::sandboxes`, built by `Builder::in_pool`), and every voice's state of that package is born in it. So `p50` holds 202 sandboxes: 152 kernels outside instruments and 50 pools.

The reasons are the app's:
- A box is what a live edit moves, what frees memory when it drops, and what one thread enters. A sandbox per box keeps all three as they were in step 7.
- The app plays a block's boxes on several threads at once ([RENDER-2](../../architecture.md#offline), the partitions). A sandbox can't be entered by two threads at once, so two boxes on two threads need two sandboxes.
- A box that crashes or runs too long stops alone ([RENDER-25](../../architecture.md#plans-data-and-arrangement-swaps), [ABI-7](../../architecture.md#kernel-abi-reservations)); the rest of the song plays on.

**How a state is laid out** (ABI-2, ABI-5, `core/runtime/src/sandbox.rs`). For each state the host asks the module's allocator for one block (`m2_alloc`): the state's port buffers, its settings and its port table. Then `k_new` builds the state, taking what it needs from the same allocator, and returns its handle. The kit's allocator only moves forward, and works only in `k_new`, so a state's bytes are new memory: zero until it writes them, and never another state's. Memory may grow while a sandbox is born, up to 256 MiB (`KERNEL_MEMORY`, the birth cap); then it is sealed and never grows again. Every call names its state, so ABI v1 already lets many states share a sandbox (`docs/designs/kernel-layout/report.md`). Each sandbox keeps a table of the assets its states read; a state's settings name each asset by its place in that table.

**What a kernel may keep across states** (ABI-5, rule 5). Nothing per state in statics. It may keep sandbox-wide data: made only while a state is born, never changed after, the same for the same settings whatever order the states are born in, and found through the settings each time. `@m2/wavetable` is the one user: its shelf keeps a sound's tables once for all 16 voices, each found by what it was made from, a built-in table's place or a file's asset handle.

**Time limits and faults** (ABI-6, ABI-7). In the app a stranger's kernel runs with a deadline; a call past it marks its sandbox stuck, and the box goes silent. On the web there is no time limit (the web engine note, decision 6), and none is needed: a bundle holds only std and music2's own packs, which run with no deadline in the app too ([WEB-4](../../architecture.md#the-web), [ABI-11](../../architecture.md#kernel-abi-reservations)), and the web's host refuses to compile any other.

**What the web plays today.** One plan per song: `m2_web::Song` renders or streams through `m2_runtime::export::Export`, which builds one `Renderer` and never activates another. Opening another song, or playing from another time, builds a new one and drops the old. So a plan swap doesn't happen on the web yet; [web-player.md](web-player.md) keeps it so (a setting change is refused there, a knob writes a cell).

## 2. The proposal

**On the web, every state of one package in one plan is born in one sandbox.** Kernels outside instruments, every voice pool's states and note effects alike. The app keeps one sandbox per box.

**The host decides, by its Cargo feature** (PLAT-2: never by target). `KernelHost` gains one associated type, `Share`: what one plan's build holds while it makes sandboxes. The builder (`Builder` in `core/runtime/src/lib.rs`, one per plan) holds one, and gives it to every sandbox it makes. wasmtime's `Share` is `()`, and each sandbox is a new `Store`, as today. The web's keeps, for each module, the instance this plan made of it: the first box of that package makes it, and every later box of the plan gets a new share of it. An offline kernel (`std:stretch`, `core/runtime/src/offline.rs`) is born outside any plan, runs and is dropped: it keeps an instance of its own.

**A share is the runtime's sandbox, as before.** The runtime's `Sandbox` stays one per box. On the web it is a share: its own seal, birth cap and stuck mark, over the instance's one memory. So nothing in the layout code changes: a box still moves whole between plans with its share, and dropping a box drops its share. The instance goes when its last share does, and its memory with it.

| What | The app (wasmtime) | The web |
|---|---|---|
| Sandboxes a plan holds | one per box: a kernel outside an instrument, or a pool's package | one per package |
| `sounds` / `starter` / `first-song` | 139 / 37 / 26 | 4 / 3 / 2: the packages whose kernels each plays (measured) |
| A box's states | in its own sandbox | in the plan's sandbox for its package |
| Assets' table | one per sandbox | one per instance, for all its shares |
| Threads that enter one sandbox | one at a time; boxes on several threads | one at a time; the web has one thread |
| The seal | the sandbox's memory never grows after it | a call through a sealed share must not grow the memory |
| The birth cap | 256 MiB a sandbox while it is born | 256 MiB a share while its states are born |
| A crash | stops that box | ends the render (every fault on the web does today); live, it will stop every box of the instance |
| The time limit | std and music2's own packs: none; others: ABI-6 | none (decision 6); only std's and music2's own packs run |

### The seal and the birth cap, per share

A box is born and sealed while other boxes of its package are still to be born in the same instance, so the instance's memory may grow after a box was sealed. The web's host already can't stop a memory from growing; it finds a grow as the call returns (each `call` gives the size after it). So:
- the host keeps the instance's size as it was after its last call;
- a call through a sealed share that leaves the memory a different size grew it: that call's `OutOfMemory`, in the runtime's words, as today;
- a call through a share not yet sealed (a birth) may grow it, by up to 256 MiB counted from the size the instance had when that share was made: past that, the same `OutOfMemory`. A box's births run together (a voice pool's voices are all built before the next node), so this is the box's own growth, as today's cap is.
- The instance as a whole has no cap of music2's own: it may grow as far as the browser lets a memory grow (4 GiB for a 32-bit memory). A memory the browser won't grow makes the allocator fail in `k_new`, which fails that birth in its own words, and the plan isn't made. For scale: `starter`'s 37 sandboxes held 28 MB in all.

### The asset table, per instance

Today each sandbox numbers its assets from 0 (`sandbox::Assets::handle`). If each share kept its own table, two wavetable sounds reading two files would both call theirs handle 0 in one instance, and the second would find the first's table on the shelf, keyed by handle 0: other bits. So the web keeps one table per instance, in the instance's record, and every share's states number their assets in it. A handle then names one audio in the whole instance, as ABI-5's sandbox-wide data needs. The wavetable's shelf has room for 4 tables (a sandbox "holds one sound's voices"); with several sounds in one instance, a later sound's tables are made in its voices' own memory, which plays the same bits (PACK-27's own rule), at the cost of memory.

### Bits: RENDER-33 and PLAT-4 hold

A state's output can't depend on its neighbours, by the rules kernels already keep:
- **its own bytes:** it reads its ports' addresses from `io` at each call and keeps none (ABI-5 rule 3); it keeps nothing per state in statics (rule 5); every byte the allocator gives it is new memory, zero as in a fresh instance, because the kit's allocator never gives memory back (so never another state's);
- **sandbox-wide data:** the same for the same settings whatever order the states are born in (rule 5), and found by settings; an asset's handle is one of them, so the table is per instance (above);
- **addresses:** a state's bytes sit at other addresses than in a sandbox of its own, and no kernel reads an address as a number (rule 5: "never through an address it keeps"); a test found one before: the wavetable's shelf, fixed in track wavetable, and `a_voice_moved_into_a_sandbox_born_in_another_order_plays_the_same_bits` holds it.

A kernel that breaks a rule could read a neighbour's bytes, where in a sandbox of its own it read zeros. That is a bug in that kernel, and it is one today already in any voice pool. The proof is measured, not argued: the 26 renders, in Node and in Chrome, from the web-host build; and a song in `web_host.rs` with kernels outside instruments, an instrument, and two wavetable sounds reading two files, through both hosts, to one hash.

### Threads

Two shares of one instance must not be entered at once. The web runs on one thread (decision 5); still, the instance's record is behind a lock that each call holds, so the runtime stays sound on any build: boxes of one package take turns. On the web the lock is never contended. When the web gets threads (a later note), sharing costs what it would cost the app: the scheduler would have to keep one package's boxes on one thread, or the web would make one instance per package per thread.

### Faults

- **Today**, every fault on the web ends what it was making: the web plays only through `Export`, an offline render, so the first fault fails the render, or the stream, naming the node and its package, in the words it has in the app ("so the file wasn't made", [RENDER-1](../../architecture.md#offline)). So a fault already silences every state, of that package and the rest. No new words.
- **When the web plays live plans** (a later track; Parts 3 and 4 don't), a trap in one state MUST stop every box of its instance: a trap may leave the module's own data half-written (its allocator, its sandbox-wide data), and every state of the instance shares that data. Each box is told as it is now, `sound.stopped` for its node ([RENDER-25](../../architecture.md#plans-data-and-arrangement-swaps)), so the musician sees every sound of that package stop, and why: the first's crash. A grow past the seal is not a trap and stops only its own box: nothing was half-written. ABI-7's `sound.too-slow` can't happen on the web: there is no time limit.

### Plan swaps (not built on the web)

The web makes no plan swap today. When it does, this layout gives the rule without new code:
- **Kept boxes** move whole with their shares, so their states stay where they were born, in the plan before's instance. Nothing is copied: copying a state's bytes into another instance would need the same addresses there, which a packed instance can't promise.
- **New boxes** of the new plan are born in that plan's own instance, one per package.
- **Ghosts**, a replaced box playing out the activation's window, are the old boxes themselves, in their old instances, and go with them.
- **A replaced state's memory:** a kernel's allocator can't free (it only moves forward), so a dropped box's bytes stay in its instance until the instance's last share goes. An instance holds at most one plan's states, so what it wastes is bounded by one plan.
- **The limit that remains:** each plan whose boxes are still kept holds an instance per package. A session of edits that each keep every box before could reach a tab's limit after about 125 ÷ the packages it plays. The track that makes plans swap on the web must bound it, by building a kept box fresh in the new plan's instance when its old instance holds mostly states already dropped: the box loses its state at that edit (a tail, a held note), as a box whose shape changed does. ABI-2's reserved `k_save` and `k_load` would let it move a state instead.

### What was not chosen

- **Sharing in the app too.** The owner's decision: the app's speed on several cores and each box's isolation are worth more than its address space, which holds 3,999 sandboxes.
- **The runtime holding one sandbox per package itself**, handing slices of them to every call, as voice pools do. Each top-level box would carry an index into the plan's sandboxes, which every call path, the scheduler's parallel parts and every move between plans would thread through. A share keeps all of that as it is.
- **One instance per package for the whole session.** No plan's states could ever be freed: memory would only grow, edit after edit.
- **Smaller memories.** The reservation per memory is V8's, not music2's to change: a page can't ask for less than 8 GiB of guard.

## 3. Tests, each written first and seen failing

| Test | What fails before |
|---|---|
| `every_state_of_a_package_shares_one_sandbox_on_the_web` (`core/runtime/tests/web_host.rs`, the web-host build, through its stand-in for the page): a song of std kernels outside instruments, an instrument of std's, and `@m2/effects` and `@m2/wavetable` sounds, holds one instance a package in the page and in `Renderer::sandboxes`, and plays the hash wasmtime plays | the page holds one instance per box |
| `two_wavetables_reading_two_files_play_their_own_tables` (the same file, through both hosts): two wavetable sounds, each its own file, give the hash each gives in a sandbox of its own | with a table per share, the second plays the first's table |
| `core/web/renders.sh` (the web-host build in Node; `ci/pr.sh renders`): each of the 13 songs, once it plays, holds no more WebAssembly instances than modules, and its renders are the record's | `sounds` holds 139 instances of 4 modules |
| The browser suite `web-renders`: all 26 renders in a Chrome Worker, and each song's stream | its `sounds` check is a refusal in words; changed to expect its renders once the fix is in |

`m2-runtime`'s tests can't build a song from its TypeScript (that is `m2-session`'s, which runs the app's host), so `examples/sounds` itself is checked by the web-host build where it runs: in Node and in Chrome.

## 4. The build, in small tracks

| Track | What | Its test |
|---|---|---|
| `web-share` | **Built, 2026-11-28.** `KernelHost::Share`; the builder holds one per plan; the web's host gives a share of the plan's instance for each package, its seal and birth cap per share, one asset table per instance, the instance's record behind a lock; `Renderer::sandboxes` counts memories; the glue's words when a browser makes no more memories; the contract (RENDER-32, RENDER-33, PLAT-4, WEB-7) and gap #64. Departures: the runtime's `Sandbox::new` stays a sandbox of its own (offline kernels and tests), and a plan's builder calls `Sandbox::in_plan` with its `Share`; the count is by the page's instances in `web_host.rs`'s stand-in, and by the glue's (`held()`) in Node, against the modules it compiled; the trap rule waits for live plans, as planned | the four above, each seen failing first: 11 sandboxes where 3 were wanted, and 3 instances where 2; with a table of assets per share (tried, then undone), both hashes differ; in Node every song held more instances than modules (`sounds` 139 of 4); in Chrome `sounds` was refused in words |
| later, with plan swaps on the web | a trap stops every box of its instance; the bound on instances kept by old plans | its own note |
