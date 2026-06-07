# rtcc — Current Status vs. rtorrent Command Reference

_Last reviewed: 2026-06-06, against the [rtorrent Command Reference (Complete)](https://github.com/rakshasa/rtorrent/wiki/Command%E2%80%90Reference%E2%80%90Complete)._

This document tracks how much of rtorrent's command surface and feature set `rtcc`
currently understands, and — most importantly — how faithfully the **multicall**
machinery is lowered. The source of truth for builtin coverage is
`src/registry.rs` (`register_builtins`); 212 commands are registered today.

> **TL;DR on multicalls:** All of `d.multicall2`, `d.multicall.filtered`,
> `f.multicall`, `p.multicall`, and `t.multicall` are lowered correctly via the
> typed **iterator surface** (`view(...)` for downloads;
> `<download>.files()/.peers()/.trackers()` for children). The source — not a
> decorative command prefix — determines the multicall command and its target;
> children iterators thread the current download's hash (`$d.hash=`)
> automatically, and `.filter(...)` supplies the view predicate / file glob.
> `p.call_target`/`d.call_target` remain unsupported. See
> [Multicalls](#multicalls-the-important-part) below.

---

## Coverage by command group

Counts are registered builtins in `registry.rs` vs. the approximate group sizes
documented on the wiki. "Approx. upstream" is the wiki's own rough count and is
indicative, not exact.

| Group        | Registered | Approx. upstream | Status |
|--------------|-----------:|-----------------:|--------|
| `d.*`        | 80         | 130+             | Good breadth; metadata/lifecycle/throttle/custom/views covered. Missing many `d.timestamp.*`, `d.group.*`, `d.bytes_*`, `d.chunks_*`, `d.peer_exchange*`, `d.accepting_seeders`, ratio-group bindings. |
| `p.*`        | 18         | 20+              | Most peer getters + `disconnect`/`banned`/`snubbed`. |
| `t.*`        | 14         | 25+              | Core tracker getters + enable/scrape. Missing `t.*` setters, `t.latest_*`, `t.success/failed_*`, `t.disable`. |
| `f.*`        | 12         | 20+              | Path/size/priority/flags. Missing `f.range_*`, `f.match_depth_*`, `f.last_touched`, `f.completed_*` variants, `f.prioritize_*`. |
| `throttle.*` | 12         | 30+              | Global up/down + per-download max peers/uploads. Missing named throttle groups (`throttle.up/down`, `throttle.ip`, `throttle.unchoked_*`). |
| `system.*`   | 9          | 25+              | hostname/pid/version/cwd/umask/file.allocate. Missing `system.shutdown*`, `system.daemon`, `system.env`, `system.time*`, `system.capabilities`. |
| `math.*`     | 9          | 10+             | add/sub/mul/div/mod/min/max/cnt/avg. |
| `network.*`  | 7          | 45+              | port range/random, max open files/sockets, http max, scgi, buffers. Missing the large `network.http.*`, `network.bind*`, `network.listen.*`, `network.proxy*` surface. |
| `protocol.*` | 5          | 6+               | pex (get/set), encryption, leech/seed connection. |
| `session.*`  | 4          | 8+               | path (get/set), use_lock, on_completion. Missing `session.save`, `session.name`. |
| `execute.*`  | 4 (+`execute2`) | n/a         | throw/nothrow/capture/capture_nothrow. |
| `view.*`     | 3          | 15+              | sort/sort_new/sort_current. Missing `view.add`, `view.filter`, `view.filter_on`, `view.event_*`, `view.persistent`. |
| `load.*`     | 3          | several          | start/start_verbose/normal. Missing `load.raw*`, `load.verbose`. |
| `pieces.*`   | 2          | 15+              | hash.on_completion, memory.max. |
| `method.*`   | 2          | 15+              | insert, set_key (the two the compiler itself emits). Missing `method.const*`, `method.rlookup*`, `method.has_key`, `method.erase`, `method.get`. |
| `dht.*`      | 2          | several          | mode.set, port.set. Missing `dht.add_node`, `dht.statistics`. |
| `convert.*`  | 0          | 8+               | Not registered. |
| `choke_group.*` | 0       | 20+              | Not registered. |
| `ui.*`       | 0          | 12+              | Not registered (interactive UI — low priority for config transpilation). |
| `log.*`      | 2          | 12+              | open_file, add_output. |
| `strings.*` / `color.*` / `scheduler.*` / `lua.*` / `group.*` | 0 | — | Not registered. |
| Logic/compare | `if`, `branch`, `and`, `or`, `not`, `equal`, `greater`, `less` | — | `try`/`catch`, `match`, `compare`, `false`/`true` builtins not registered. |
| Conversion   | `cat`, `value`, `to_string` | — | Core present. |

Adding a missing builtin is a one-line change in `registry.rs` (name, context,
param types, return type, variadic flag) — see `CLAUDE.md` → "Adding a language
feature".

---

## Multicalls — the important part

### How rtcc exposes multicalls

The ergonomic surface is a typed **iterator** with an `.each` combinator. The
*source* expression is what makes the form unambiguous — it determines both the
rtorrent multicall command and its target. There is no decorative command
prefix and no implicit binding:

```rtcc
// downloads in a named view  -> d.multicall2 / d.multicall.filtered
view("seeding").each |dl: Download| {
    if dl.complete() && dl.ratio() > 200 {
        dl.stop();
    }
};
view("seeding").filter(d.ratio() > 200).each |dl: Download| { dl.stop(); };

// children of the *current* download -> f./p./t.multicall, target = $d.hash=
view("seeding").each |dl: Download| {
    dl.files().filter("*.mkv").each |f: File|    { f.priority.set(0); };
    dl.peers().each              |p: Peer|       { p.disconnect(); };
    dl.trackers().each           |t: Tracker|    { t.scrape(); };
};
```

Parsing: the lexer emits a `Dot` token, and `parser.rs::parse_postfix`
recognizes the `<source>.filter(<pred>).each |p: Type| { body }` chain,
classifying the source via `classify_multicall_source` into
`ast::MulticallSource::{View, Children}` and producing
`ExprKind::Multicall { source, filter, param_name, param_type, ret_ty, body }`.
The registered `*.multicall*` builtins remain a direct-call escape hatch.

(The old `d.each("view") |dl: Download| {}` call form is **removed** — it now
fails to parse.)

### Scope / context handling

- **Type-check** (`typeck.rs`, `ExprKind::Multicall` arm): the source is
  validated against the closure's declared param type (`view(...)` must bind
  `Download`; `dl.files()` must bind `File`; etc.). `Children` sources require a
  `Download` receiver in scope *and* an active `Download` context (so `$d.hash=`
  resolves). `.filter` is a `bool` predicate for views, a glob `string` for
  files, and an error for peers/trackers. The closure parameter is then inserted
  into `locals` as a `Symbol::Param` carrying the context type and the body is
  checked in `inner_ctx = Context::from_context_type(param_type)` — so inside
  `|dl: Download|` only `Download` + `Global` commands are in scope.
- **Receiver rewrite**: `dl.method` resolves to `d.method` in both the
  typechecker (`check_call`) and codegen (`resolve_call_name`), driven by
  `Context::command_prefix`. Bare `d.*` also works because the active context is
  entered.
- **Codegen** (`codegen.rs::emit_multicall`): derives the command + leading
  positional args (target [, filter]) from the source, then:
  - *Simple* bodies (a tail tuple/call, or a flat sequence of receiver calls)
    lower to a **direct column list** via `try_simple_multicall`, e.g.
    `d.multicall2 = seeding, d.name=, d.size_bytes=`.
  - *Complex* bodies (branches, locals, nested calls) are **auto-lifted** into a
    generated `__rtcc_anon_N` `method.insert` and referenced as
    `d.multicall2 = seeding, __rtcc_anon_N=`. `quote_depth` is reset to 0 before
    emitting the lifted body so escaping doesn't inherit the enclosing nesting.

### Per-command status

| Source | rtorrent output | Correct? |
|--------|-----------------|----------|
| `view(V).each` | `d.multicall2 = <V>, <cols/anon>` | ✅ |
| `view(V).filter(P).each` | `d.multicall.filtered = <V>, <P>, <cols/anon>` | ✅ |
| `dl.files().each` | `f.multicall = $d.hash=, , <cols/anon>` (empty glob = all) | ✅ |
| `dl.files().filter(G).each` | `f.multicall = $d.hash=, <G>, <cols/anon>` | ✅ |
| `dl.peers().each` | `p.multicall = $d.hash=, <cols/anon>` | ✅ |
| `dl.trackers().each` | `t.multicall = $d.hash=, <cols/anon>` | ✅ |
| `p.call_target` / `d.call_target` | `<...>= <hash>, <peer-id>, <cmd>, <args>...` | ❌ Not supported. |

### Remaining gaps / things to verify

- **Empty `f.multicall` filter slot:** rtcc emits `$d.hash=, , <cmd>` when no
  `.filter` is given. Confirm rtorrent treats the empty slot as "match all"; if
  not, change the default in `emit_multicall` to `*`.
- **`$d.hash=` target:** children iterators rely on rtorrent evaluating
  `$d.hash=` to the enclosing download's hash. This is the documented threading
  mechanism but should be smoke-tested against a live rtorrent.
- **`p.call_target` / `d.call_target`** remain unsupported (no surface).
- **Multicall return values** can't be bound/consumed beyond column extraction /
  side effects.

---

## Language features (rtcc layer over the raw config)

These are rtcc additions on top of the rtorrent command language; all are
implemented and exercised by tests in the respective `#[cfg(test)]` modules.

| Feature | Status | Notes |
|---------|--------|-------|
| Typed `const` / `let` declarations | ✅ | Lower to `method.insert = name, …|const|<type>, value`. |
| Value attributes `#[static]`, `#[rlookup]` | ✅ | `ast::Attr` on `let`/`const`. |
| Functions → `method.insert` | ✅ | Every `fn` becomes a real callable method. |
| Receiver-bound fns `fn f(dl: Download)` | ✅ | Enters Download context; `dl.x` → `d.x`. |
| `#[schedule(delay, interval)]` (+ key override) | ✅ | Emits `schedule2 = key, delay, interval, "fn="`. |
| `#[on(event.*)]` event handlers (+ key override) | ✅ | Emits `method.set_key = event, key, "fn="`; receiver context validated against event. |
| Multicall iterators `view(...)`/`dl.files()….each |p: T| {…}` | ✅ | Source-driven dispatch; d/f/p/t + filtered all lowered correctly. See Multicalls section. |
| `if`/`else` → `branch` | ✅ | Depth-sensitive quoting handled by `quote_depth`/`escaped_quote`. |
| Operators (`+ - * / %`, `== != < > <= >=`, `&& || !`) | ✅ | Lower to `math.*`/`equal`/`greater`/`less`/`and`/`or`/`not`; `!=`,`<=`,`>=` synthesized via `not`. |
| Tuples | ✅ | Used for multicall column lists. |
| `let` inlining in bodies | ✅ | Locals are inlined at use sites (`local_exprs`), not emitted as variables. |
| Forward references | ✅ | Two-pass typeck collects signatures first. |
| Raw passthrough | ✅ | `DeclKind::Raw` emits verbatim. |
| Type coercions | ✅ | `value`↔`bool`, anything→`string`, `void` permissive. |

### Pipeline & tooling

- Four stages, fail-fast on error diagnostics: `Lexer::lex` → `Parser::parse` →
  `TypeChecker::check` → `CodeGen::generate` (`main.rs`).
- Diagnostics carry byte spans, rendered via `ariadne`.
- CLI: `cargo run -- in.rtcc [out.rc]`, `--check` for type-check only.
- 42 unit tests passing as of this review.

---

## Summary of notable gaps

1. **`p.call_target` / `d.call_target`** — unsupported (no surface). _(Multicall
   correctness for d/f/p/t + filtered is now handled via the iterator surface —
   see Multicalls above.)_
2. **Large unregistered groups**: `convert.*`, `choke_group.*`, `ui.*`,
   `strings.*`, `color.*`, `scheduler.*`, `lua.*`, `group.*`, and the bulk of
   `network.*`, `throttle.*` (named groups), `system.*`, `method.*`, `view.*`.
3. **Multicall return values** can't be bound/consumed in rtcc beyond column
   extraction / side effects.
