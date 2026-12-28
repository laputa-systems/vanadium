# Architecture contract

This page is binding. It fixes what every unit builds on: values, the heap, exceptions, builtin calls, crate borders, the embedder and the page protocol. Change it only on purpose, together with all code that relies on the changed part, and never inside a worker's unit.

## In one page

- One thread runs one agent: the windows of a page, or a worker. It has one `Context` and one heap, and shares neither with another thread.
- Objects never move. Aligned native stack words are scanned. Use leases for unaligned or off-stack storage as described under [Heap](#heap).
- Everything takes `cx: &Context`. State inside the engine is in cells with interior mutability, and no borrow outlives one accessor call.
- Every function that can run script returns `JsResult<T>`. A missing feature is an error too, and scripts cannot catch it.
- The DOM lives in the same heap as JavaScript.
- Only the crate `js-heap` contains `unsafe` code.
- Engine crates get bytes and give messages. Only the embedder touches the system.

## Crates

[`crates.tsv`](../crates.tsv) lists every crate, what it holds and what it may depend on. `make check` enforces it, also for crates from outside, so a new dependency starts with a change to that table.

In layers, from the bottom:

1. **Without a heap:** `js-numbers`, `js-regexp`, `js-parser`. Plain Rust over slices. The parser reports bad regular expression literals through a check that its caller passes in.
2. **`js-heap`:** values, references, the collector, and the containers that it can search. All unsafe code is here.
3. **`js-runtime`:** everything that two families share. Each change rebuilds all that follows, so it must settle early.
   - `src/types/` holds every cell type that a second crate must recognize or create: functions, promises, array buffers, typed arrays, data views, regular expressions, proxies, errors, dates, maps, sets, generators, module namespaces and primitive wrappers.
   - `src/operations/` holds the abstract operations of ECMA-262, one file for each chapter.
4. **`js-interpreter` and `js-builtins-*`:** side by side. They never depend on each other. A builtin crate holds functions and tables, and only those cell types that nothing else needs.
5. **`js-engine`:** the one interface for embedders. `vsh` and the web crates use nothing below it.
6. **`web-*`:** the page. Their rows are a first draft, to be settled when that work starts.

The browser is another repository, Manganese. It depends on this one, never the reverse. The leaf crates it already has, such as shaping, rasterizing and image decoding, move here when the web crates start. The libraries moved from Manganese retain [its Apache-2.0 license](../LICENSE.manganese). The embedder supplies font bytes to both the shell and the browser. The engine never opens a font path.

## Values

`Value` is `Copy` and 8 bytes. Doubles are stored as themselves. Everything else is a quiet NaN with a tag in the upper 16 bits: a 32-bit integer, a cell address of 48 bits, or one of undefined, null, true, false and hole.

- A number that fits a 32-bit integer is stored as one, except -0. `Value::number(f64)` does this. Never test how a number is stored outside the runtime: use `as_number`.
- Every NaN is stored as one bit pattern. `Value::number` and the reads of float arrays do this: otherwise a script could forge a reference.
- `hole` marks an absent array element or an uninitialized binding. It never reaches a script. Accessors turn it into undefined or an error.
- `Value` has no `==`. Say which comparison you mean: `strict_equals`, `same_value`, `same_value_zero` or `same_bits`.
- `Gc<T>` is an eight-byte, copyable, thread-local cell address. `value.downcast::<Map>()` gives `Option<Gc<Map>>`. To read fields, call `gc.borrow()`. It checks the live allocation and its type and returns an `Option<Lease<T>>`. Only the lease dereferences to `&T`. Keep it for the duration of the read.
- A property key is `Key`: an array index below 2^32 - 1, or an interned string or symbol. Two keys are equal when their bits are.

## Heap

- **Collector.** Mark and sweep, stopping the thread, without moving anything. Cells of one size share a 64 KiB block; large cells have blocks of their own. A generational mode may come later, so every write to a cell goes through a cell type that could hold a barrier.
- **When it runs.** Only inside an allocation, or when the embedder asks between tasks.
- **Stack scan.** It covers aligned machine words from the current position to the thread's real stack start. The heap reads both bounds before the sandbox closes. First, every callee-saved register is written to the stack, on arm64 also d8 to d15. A word counts, with or without a value's tag, if it lies anywhere from the start of a cell to one past its end. A packed field can straddle two words. Hold a lease across every possible collection if an unaligned copy would otherwise be the only reference.
- **Exact roots.** The interpreter's register stack up to its top, the job queue, and one cell that belongs to the embedder. New frames are filled with undefined first.
- **Borrowed cells.** Each lease pins its allocation and the collector traces its fields, including during reentrant calls. Pinning does not freeze a field. Read it again after calling script. A lease keeps its allocation alive even during thread-local destruction.
- **One per thread, as long as the thread.** Creating a second `Context` on a thread panics. References cannot be sent to another thread. The heap is freed when the thread ends, not when the `Context` is dropped, because safe code may still hold references then.
- **Addresses.** Only `js-heap` turns a reference into bits and back, and it exposes the pointer's provenance when it does. Compressed or otherwise changed addresses are not allowed: the scan would miss them.
- **Weak references.** The heap offers `Weak<T>` and `WeakTable<K, V>` as field types. A table entry lives as long as its key, also when the value refers to the key. Creating or reading a live weak reference marks its target as kept until the current job ends. Repeated reads consume no extra storage.

### Collector evolution

Keep collection nonmoving while native code can hold copied addresses.
The current full mark and sweep remains the correctness control. Measure
pause distributions, the longest pause, allocation rate and live bytes
after repeated interactions on long-lived pages. If short-lived objects
dominate, compare a nonmoving young generation with remembered writes.
If tracing still stalls input, evaluate incremental marking with bounded
slices, a marking barrier and an explicit final pause. Account for root
scanning, weak processing and sweeping too. A slice budget alone cannot
guarantee a pause bound. Require the same reachability, weak lifetime,
termination and memory-limit tests in each mode, including writes during
marking and cross-generation references.

### Storage

The memory behind `Slots`, `List`, strings and tables is itself a cell. A pointer into it therefore keeps it alive, also while it is only in a local variable. Growing allocates first and borrows afterwards, so a collection never meets a borrowed cell.

`ArrayBuffer` bytes, `Buf` and `Shared` lie outside the heap, and nothing outside the heap is ever borrowed through a cell:

- `ArrayBuffer` bytes are copied in and out, never lent as a slice.
- `cell!` rejects a `Buf` field. Use `Shared<Buf<T>>`, whose only read, `get()`, returns a counted copy. The caller holds that copy while using it.

### Cell types

`cell! { struct Map: Object { entries: Slots, ... } }` defines a cell and traces every field. The type after the colon is its base and comes first in memory. `js-heap` knows only that a cell type may have a base, not what an object is. `map.upcast()` and `value.downcast::<Object>()` work over several levels. An object's cell type names its `ObjectKind` in the same place.

`Trace` is an unsafe trait that only `cell!` implements. Cells cannot have `Drop`.

### Limits

- Each heap has a limit in bytes, which includes `ArrayBuffer` contents. Past it, after one collection, the heap sets a pending stop (see [Stops](#stops)).
- Ordinary allocations do not fail. An allocation whose size a script controls returns `JsResult`.
- Single strings and arrays have V8's length limits, which throw a `RangeError` before anything is allocated.
- A hard ceiling above the limit ends the process.

### Rules for code that uses the heap

| Do | Do not |
|---|---|
| Keep `Value` and `Gc<T>` in locals, parameters, arrays on the stack, and cells | Use `Vec`, `Box`, `Rc` or the standard maps in a crate above `js-heap` |
| Collect values in `List`: `let list = cx.list();` | Store a Rust closure that captured a value |
| Use `Buf<T>` and `Shared<T>` for other data. The compiler rejects a `T` that contains a value | Work around that error |
| Define cells with `cell!` | Implement `Trace` or `Drop` for a cell |
| Read and write fields with `get` and `set`; `Slots` has `get`, `set`, `push`, `len` | Hold a borrow of a cell's contents across anything that can allocate or run script |
| Read a length again after every call that can run script | Trust an index from before the call |

`vsh --gc-stress` collects at every allocation and fills freed cells with a pattern. `climb run --gc-stress` runs cases that way. Use an optimized build as well: some mistakes show only there.

## Strings

A string cell is flat (Latin-1 or UTF-16), a rope, or a slice of a flat string. `cx.flatten(s)` makes it flat, and `flat.with(|chars| ...)` gives its characters. Characters never change after creation. Property names are interned. Lone surrogates are kept.

## Objects

- An object has a shape and slots. The shape is a hidden class: it holds the prototype, the keys and attributes, and transitions to other shapes. Objects with many or deleted keys switch to a table of their own.
- Array elements live apart: packed, with holes, or sparse.
- Exotic objects implement the internal methods of the standard through an `ObjectKind`: a constant table of functions that any crate can define for its own cell type. Named properties of the DOM and `window` work this way. Everything else calls `object.get(cx, key)?` and the like, and never looks at the kind.
- Shapes, slots and elements change through one write path inside `js-runtime`. No other crate can change them directly.
- Property loads and stores have inline caches keyed by shape, with their state in the function's feedback cell. A load that found its property on a prototype also depends on that prototype's validity cell. The write path clears that cell on every change to an object that is used as a prototype.
- The order of keys, of steps and of conversions is observable. Follow the standard's order, and V8 where the standard leaves it open.

## Exceptions

`JsResult<T>` is `Result<T, Throw>`. A `Throw` is either an exception, which is a value that scripts can catch, or a stop, which they cannot. Its content is private:

```rust
match iterator.step(cx) {
    Ok(item) => ...,
    Err(throw) => {
        let error = throw.exception()?;
        reject(cx, error)
    }
}
```

- `throw.exception()?` gives the thrown value, or passes a stop on. There is no other way to look inside. Never drop an error unseen, as `.ok()` and `Err(_)` do.
- Throw with `return Err(cx.type_error("..."))` and its siblings. Messages are V8's.
- Close an iterator with `iterator.close_on(cx, result)`, which follows the standard for each outcome.
- **Missing features:** `return Err(cx.unsupported("Array.prototype.flat"))`.
- A Rust panic is a bug and ends the process: the embedder installs a hook that aborts. Script input must never cause one. No unchecked index, no unchecked arithmetic on script numbers.

### Stops

There are three: a missing feature, the memory limit, and termination by the embedder.

- Each is noted in the context when it occurs. `cx.poll()?` returns it every time until the embedder has received it. The outermost call reports a noted stop even if the code in between returned a value.
- The interpreter polls at calls and backward jumps. Every native loop whose count a script controls calls `cx.poll()?`, and so do `js-regexp` and `js-numbers` through a callback that they are given.
- After a stop, running generators are completed, waiting jobs stay queued, and the context can be used again.
- A failed browser transaction has a separate lifetime. If a cookie or storage exchange fails internally or hits a transport limit, the page must discard that turn's unstarted jobs once script execution unwinds. They must never borrow authority from the next command. Preserve the failure until the embedder receives it. Denied access and quota errors are ordinary script exceptions.

### Stack depth

`cx.call` and `cx.construct` check the native stack and throw a `RangeError` when little is left. Other recursion over script data calls `cx.check_stack()?`. Crates without a heap take the depth limit as a parameter.

## Builtins

```rust
fn has(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    let map = args.this().downcast::<Map>().and_then(|gc| gc.borrow())
        .ok_or_else(|| cx.incompatible("Map.prototype.has", args.this()))?;
    Ok(Value::bool(map.entries().contains(cx, args.get(0))))
}

pub const MAP_PROTOTYPE: &[Entry] = &[
    method("has", 1, has),
    method("entries", 0, entries),
    alias(Symbol::Iterator, "entries"),
    getter("size", size),
    constant(Symbol::ToStringTag, "Map"),
];

pub const MAP: Constructor = constructor("Map", 0, construct, MAP_STATICS, MAP_PROTOTYPE);
```

- `Args` borrows the register stack, which never moves. `get(i)` gives undefined past the end. `count()`, `this()`, `new_target()` and `callee()` give the rest.
- Tables like these are the only way a builtin becomes visible. The entries are `method`, `getter`, `accessor`, `constant` and `alias`. An alias is the same function object under another key, and may name a function of another table by its intrinsic.
- Attributes are the standard's usual ones. `.attributes(...)` changes them. `.parent(...)` gives a constructor another parent than `Function.prototype`. `.when(...)` limits an entry to realms with a certain feature.
- The order in a table is the order of the keys. `js-engine` reads the tables of every crate and creates realms from them.
- **Names that are planned exist from the start,** with length and attributes, and report themselves as unsupported until their unit lands. **Names that the product cuts are absent,** so that a page can test for them. `SharedArrayBuffer` is one.
- A builtin reaches another object of the standard by its intrinsic: `cx.intrinsic(Intrinsic::ArrayPrototype)`. All intrinsics are listed in `js-runtime`.
- A function that must remember values is `cx.native_function(builtin, &[a, b])`. It reads them with `args.captured(0)`.
- A job is a builtin with values and a realm, never a Rust closure.

## How the runtime reaches the interpreter

`js-runtime` does not know the interpreter or the parser. `js-engine` gives the context a table with these functions, and there are no others:

| Hook | Used by |
|---|---|
| `call`, `construct` | Everything that calls script |
| `compile_function`, `eval` | `Function` and its relatives, `eval` |
| `resume` | Generators, async functions |
| `capture_stack` | Error objects |
| `import`, `evaluate_module` | Dynamic import, module loading |

The function type in `js-runtime` holds its source text and range, for `Function.prototype.toString`.

## Bytecode and execution

- V8's Ignition design: a register machine with an accumulator, a constant pool and a handler table. JavaScript frames live on a register stack of fixed, reserved size, so calls between scripts do not use the native stack.
- Generators and async functions copy their frame into a cell when they stop.
- The opcode list is complete from the start and belongs to `core`. So is the function that maps each syntax node to the module that compiles it.
- Each language unit owns one directory, `js-interpreter/src/<unit>/`, with `compile.rs` and `execute.rs`. Both exist from the start and report their nodes and opcodes as unsupported.

The unit `core` creates all these files, and also every builtin crate, with all dependencies that its row allows and with every planned name in its tables. After it has landed, each part belongs to its own unit.

### Execution tiers

The interpreter is the semantic reference and must remain independently
runnable. Keep a path to competitive JavaScript and Wasm performance. The
following constraints apply when extending bytecode and the runtime now.
They require no compiler, profiling overhead or native ABI today.

- **Instruction identity.** A site belongs to one version of one function.
  Preserve the source range and logical operation when lowering it. A
  continuation must distinguish before an effect, after it and throwing
  from it. Today the dispatcher advances the PC before execution and
  unwinds against the preceding instruction. A return to bytecode cannot
  repeat a getter, conversion, iterator step, store or call. Preserve
  handler coverage, finally state and any pending completion.
- **Calls.** Direct script calls in `js-interpreter` and entry through
  `js-runtime` must agree on the realm, environment, callee, receiver,
  arguments, construction and return rules. Keep the accumulator,
  registers, logical caller and resume position recoverable for each
  active frame, including inlined and suspended frames. The interpreter's
  stable register stack, stack limits and interrupt checks still apply.
  No tier may turn an engine stop into a catchable exception, silently
  drop a job or skip a poll on a call, back edge or long native operation.
- **Values.** `js-heap` owns the representation. Today it distinguishes
  integer, cell and special tags from doubles, canonicalizes numeric NaN
  and preserves negative zero. Any unboxed path must rejoin that same
  representation. Keep Wasm numeric and trap rules at their own boundary.
  No pointer bits in untraced constant pools or executable bytes.
- **Feedback.** A site can run with empty, stale or discarded feedback.
  Function feedback currently covers monomorphic named data access.
  Check the key, shape, access kind and prototype dependencies. Dictionary
  storage can change in place. Treat callbacks as invalidating assumptions
  unless the runtime proves otherwise. Guards lead to the same generic
  operation or a safe return to the interpreter. An unsupported operation
  stays visible in all tiers.
- **Collection.** Every store of a managed reference, including bulk
  writes and compiled stores, must go through a heap operation where an
  old-to-young or marking barrier can run. Keep weak and ephemeron
  semantics separate. A native frame must publish all live references
  before any call, allocation, poll or exit that can collect. First spill
  into initialized exact root slots. Keeping references only in machine
  registers or spills requires precise stack maps for every such point,
  including suspended callers and values needed to reconstruct frames.
  Register roots and metadata before entry and retain them until no
  activation can use the code. The conservative Rust scan alone cannot
  meet this contract.

The candidate has three tiers. Tier 0 runs canonical register bytecode.
Tier 1 translates hot bytecode with small templates and calls the same
runtime helpers. Tier 2 lowers profiled sites to guarded SSA and may inline
or eliminate allocations only with a complete reconstruction path. Share
instruction selection, register allocation, relocation and code lifetime
with Wasm where the proof obligations match. Wasm still needs validated
input, memory bounds, traps and its own calling rules. Preserve a single
implementation of each language operation. Keep the Rust layout of
`Code`, `Frame`, feedback and helper arguments private.

Today `Code` has function source ranges and handlers. It lacks per-site
source positions, live reference maps and deoptimization records. Add
those with their first consumer. No tier, threshold or backend earns a
place through this design alone. See [qualification](roadmap.md#compiler-qualification).

## Realms and worlds

- A realm is a cell. Its functions, running code or the embedder keep it alive, so a document that is gone can be collected.
- A realm has a global object and, separately, a global `this`. For a window they differ, because the window proxy survives navigation.
- A world is the page itself or one extension's isolated scripts. It has one realm for each window.
- Same-origin windows share the context, so they use each other's objects directly. Any other window is a remote proxy that offers only what the standard allows.

## The embedder

An embedder uses `js-engine` and implements one trait:

| Host function | For |
|---|---|
| `now`, `time_zone` | `Date`, `Temporal`; zones by name, with their transitions |
| `random_seed` | `Math.random`, hash seeds |
| `load_module`, `import_meta` | Imports; a module may arrive later |
| `may_compile_strings` | `eval` and `Function` under a content security policy |
| `job_queued`, `rejection_changed`, `cleanup_ready` | The event loop, `FinalizationRegistry` |
| `console` | `print`, `console` |

- The engine never runs jobs by itself. The embedder calls `cx.run_jobs()` when no script is on the stack. Its own microtasks, such as mutation records, go into the same queue.
- The embedder has one cell in the context, which is a root. Timers, listeners and documents hang from it.
- Another thread may touch exactly one thing: the flag that asks a script to stop.
- Embedders define cells, kinds and builtin tables just as builtin crates do. The DOM is one such embedder.

## The DOM and scripts

- Nodes are cells in the page's heap, so one collector sees every cycle between scripts and the document.
- A node gets its script object when a script first asks for it. The page's own is in the node. Each other world has a `WeakTable` from node to script object, shared by all its realms.
- Style, layout and paint data are not cells. They live in arenas of `web-layout`, keyed by the node's number, and are rebuilt from the document. Script never runs while they are computed.
- What scripts can observe of layout goes through one function that brings it up to date first.

### Incremental rendering

A fresh style, layout and paint pass is the reference and is the current
implementation. Keep semantic state in the DOM. Derived data can always
be discarded. Use document identity and stable node identity for retained
work. A snapshot's preorder numbers are local to that snapshot.

Mutations, font and image completions, viewport changes and script-visible
style changes must identify what they can invalidate. Recompute dependent
styles, reflow affected formatting contexts and propagate changed sizes
to dependent ancestors and siblings. If the dependency is unknown, widen
to a complete pass. Publish geometry, hit tests and pixels from a consistent
document state. Never expose a partial update after cancellation.

When retained paint earns its cost, keep it independent of viewport offset.
Scroll an unchanged document by moving its viewport, repainting exposed
or damaged tiles and updating scroll-dependent content. Include old and
new ink bounds, clips and transforms in damage. Evict background tiles
under a byte budget without losing DOM or scroll state. Compare every
incremental step with a full pass for geometry, hits and every pixel.
Count restyled nodes, reflowed boxes and repainted pixels on scroll,
typing, selection and transform changes. Verify that unrelated content
is reused before claiming an incremental path.

## Processes

| Process | Trust | Holds |
|---|---|---|
| Browser | Trusted | Window, profile, storage, permissions, cookies, origins, WebAuthn, extensions' privileges, automation |
| Network | Partly trusted | Sockets, TLS, HTTP, the cache |
| Page | Hostile | Same-origin documents that can reach each other, and their dedicated workers. Shared and service workers have a process of their own |

- A page process is locked to one origin for its whole life. A navigation to another origin gets another process. The browser computes each document's origin:
  - `about:blank` and `srcdoc` inherit their creator's origin. A `blob:` document has the origin that created the blob. These stay in that process, also when the origin is opaque.
  - A sandboxed frame without `allow-same-origin` and a `data:` document get a new opaque origin, and so a new process, whatever their URL.
  - `document.domain` never widens access.
- Script navigation proposes a destination. The browser derives the initiator from the current document and checks each hop. The static trial separates a same-origin path from a new HTTP origin on `127.0.0.1` or `localhost`. A different port changes origin even if it keeps the same site. Apply the browser's referrer policy to the network request and the new document before any script runs.
- The page creates the first empty document of a same-origin frame itself and reports it, because a script may use it at once. The browser checks the report against the parent it knows.
- A frame of another origin is a page process whose pixels its parent places.
- A page process starts from the same program, gets one socket, and enters its sandbox before it reads a byte that the web controls. After that it cannot open files, connect, start programs, or map executable memory.
- If a page process ends, its tab shows that, and nothing else is affected.

## The page protocol

`web-protocol` is the complete list of what a page can ask for. It holds plain types and their encoding, and depends on nothing. Two enums, `ToPage` and `FromPage`, are grouped like this:

| Group | Page asks or reports | Browser answers or tells |
|---|---|---|
| Life | loaded, title, failed script, wants to close, delay until the next turn | start, show, hide, resize, freeze, stop, check for work |
| Navigation | go to, history change, open window, frame created with its sandbox flags, frame removed | committed document, traverse |
| Resources | fetch, cancel, body credit | response head, body part, failure |
| WebSocket | open by path, send, close, abort | opened, sent byte count, message, peer close, failure |
| Worker | start by path and kind, report service lifecycle, post message, terminate | start in a new process with source, deliver message, report installation, activation, close or failure |
| Input | cursor, focus moved, drag, unhandled key | mouse, keys, text, wheel, files |
| Pixels | frame ready with damage | frame used, child frame's surface |
| Storage | transaction, cookie read and write, quota | records, change by another page |
| Messages | post to window, worker, port, channel, extension | delivery with sender's origin |
| Permissions | clipboard, notification, download, dialog, file choice | decision |
| Credentials | WebAuthn create and get | result or refusal |
| Media | audio samples, playing state | device clock, underrun |
| Automation | evaluation result, console, DOM answer | evaluate, inspect, dispatch |

Rules for the browser side:

1. Treat each message as written by an attacker. A malformed or impossible one ends the page process.
2. Never take an origin, URL, user gesture or frame identity from the page when the browser knows it.
3. Bound everything: bytes, count, outstanding requests, handles. Large data goes through sealed shared memory.
4. Every request has a number, and gets exactly one final answer, also when it is cancelled.
5. Apply CORS, `HttpOnly` and response blocking before data enters a page process. What the page may not read, it never receives.
6. A message from a content script proves only that the extension may run in that document. Never give it the extension's own privileges.

For a WebSocket the browser binds a fresh socket serial to the committed
document. Resolve a path and optional query against that document. Check
the resulting URL, origin and port before dialing. Only the browser may
supply handshake headers and the connected stream to the network worker.
A page can send whole messages after the validated upgrade. Bound queued
messages and bytes, match each acknowledgement to a pending send, and
retire the connection on termination or document replacement. A late
event cannot address a new document.

For a cross-site child the browser binds one confined process to
each document. A parent can request a URL, never a process or origin
assignment. The browser supplies both origins. Keep child markup,
pixels and storage out of the parent process. Route messages only
between the two live endpoints. Require a checked structured record
in both directions and reject transferables, shared state and
unrecognized tags. Derive the message origin and sender window from
the receiving graph. A reload may replace only the child at the
bound address. Detach, tab closure and document replacement retire
its pending loads, messages and renderer.

For capture the browser can composite a sealed parent image with a
separate opaque child image. A visible opening may expose only the
bound child's viewport at the position reported by the parent.
Require premultiplied channels and the exact frame sizes. Reject
layers from a child or an unpaired document. Never expose the
composite to either page.

For a dedicated worker the browser binds the owner's serial to its
document and a separate confined process. Resolve the script against
the committed origin and apply normal script fetch checks. Install
the same resource limits and syscall filter before reading the script
and its environment. A worker cannot use its port to ask for another
process. Carry each clone record between the two matching endpoints
only. Never use the serialized environment or clone data as evidence
of origin, permission or routing. Reject descriptors on the relay.
Release the process on termination, document replacement and timeout.

The static service worker experiment uses a separate agent and a
registration scoped to one client document. The browser validates
the origin, script type and default directory scope against its own
committed URL. Only the browser may report script type rejection.
It binds requests to the service target so the
client can intercept that agent's network traffic. Accept lifecycle
reports only from the registered agent and only in order. Deliver
queued messages after activation. Claim applies only to this client.
Drop all state on navigation. Persistent registrations, updates,
multiple clients and fetch event dispatch need browser-owned
registration storage and lifetime rules before enabling them.

A page may wait for dialogs, synchronous `XMLHttpRequest`, `document.cookie` and synchronous first-party local storage operations. The browser owns each storage mutation and derives the origin from the committed document. In the current implementation a read also visits the browser, so a change by another tab is immediately visible. A page cache must preserve ordering and invalidation across tabs, quota failures and restart. It must never become the authority for a write.

## Credentials

WebAuthn runs in the browser process. The page sends the options, and the browser adds the origin, asks the person and talks to the phone or security key. The page never sees a device. Manganese's roadmap names the transports and libraries.

## Enforced

| Rule | By |
|---|---|
| Unsafe code only in `js-heap` | Lint |
| Dependencies as in `crates.tsv` | Lint |
| No files, network, processes, threads, clocks or environment in engine crates | Lint |
| No `Vec`, `Box`, `Rc`, `Arc`, standard maps or `thread_local!` in engine crates above `js-heap` | Lint |
| No values inside `Buf` and `Shared` | Compiler: `auto trait Plain`. `Value`, `Gc`, `Key`, `Weak` and every other type that holds a cell's address in any form opt out |
| No hand-written `Trace` or `Drop` for cells | Compiler: `Trace` is unsafe, and `cell!` conflicts with `Drop` |
| Every file below `crates/` belongs to a unit | `climb check` |

The rest is for reviewers.

## Why

- **Conservative scanning.** Rooting mistakes are the most common and worst memory bugs of engines, and weak agents would make many. A prototype in Rust ran 5,544 forced collections with plain copied references, in debug and optimized builds on arm64 macOS and x86-64 musl. The same code failed on arm64 once the stack scan was turned off. WebKit and v8-blood work this way. The price is that objects cannot move, and that a dead object sometimes survives a little longer.
- **Checked access.** A safe caller outside the engine can hide a copy in untraced storage. A direct `Deref` on that copy could read freed memory. Checking the type on lookup and owning the allocation throughout each borrow makes that misuse memory safe. An unrooted address may still name a later allocation of the same type. It cannot implement identity or weak-reference semantics. Keep the storage rules above and use `Weak` for weak references.
- **Storage as cells.** In the prototype, buffers owned by cells lost their contents when only a local variable held them, and one such failure showed in optimized builds alone.
- **`&Context` instead of `&mut`.** Exclusive borrows would fight every callback from native code into script.
- **Unsupported as an error.** The harness can only sort missing work if the engine names it.
- **One heap for DOM and script.** Two collectors need a protocol for cycles between them. Blink's is among its hardest parts.
- **One crate for unsafe code** keeps the part that can corrupt memory small enough for a strong reviewer to read whole.
- **One origin per process,** not one site: it is the simpler rule, and access checks between origins need not exist inside the engine. It costs memory on pages with many frames.
