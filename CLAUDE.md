# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Docs

- **`docs/CURRENT_STATUS.md`** — tracks builtin command coverage (registered vs. upstream counts per group), multicall lowering correctness per context (`d`/`f`/`p`/`t`), and known gaps. Read this before adding multicall features or registering builtins in bulk.

## What this is

`rtcc` is a transpiler that translates a typed, Rust-inspired language into [rtorrent](https://github.com/rakshasa/rtorrent/wiki/Config-Guide) config files (`.rtcc` → `.rc`). The rtorrent config format is itself a command language; rtcc adds static typing, scoping, and ergonomic syntax on top, then lowers everything back to raw `method.insert`/`branch`/`schedule2` command calls.

## Commands

```bash
cargo build                       # build
cargo test                        # run all tests (unit tests live in #[cfg(test)] modules per source file)
cargo test --lib lexer            # run tests in one module (lexer/parser/typeck/codegen)
cargo test codegen_quote_depth    # run a single test by name

cargo run -- examples/config.rtcc                 # compile → examples/config.rc
cargo run -- examples/config.rtcc out.rc          # compile to a chosen path
cargo run -- --check examples/config.rtcc         # type-check only, no output written
```

## Pipeline

`main.rs` runs four stages in order, bailing out the moment a stage produces error diagnostics: `Lexer::lex` → `Parser::parse` → `TypeChecker::check` → `CodeGen::generate`. Each stage returns `(result, Vec<Diagnostic>)`; diagnostics carry byte `Span`s and are rendered via `ariadne` (`diagnostics::render_diagnostics`). The library crate (`lib.rs`) exposes every stage as a public module so tests can drive them directly.

## The Context model (central concept)

rtorrent commands are only valid in certain *contexts*: `Global` commands work everywhere, but `d.*` (Download), `f.*` (File), `p.*` (Peer), `t.*` (Tracker) commands require their matching context. This invariant is enforced end-to-end and is the main thing the type system exists to check.

- **`registry.rs`** is the source of truth: a hardcoded table (`register_builtins`) mapping every known rtorrent command name to its `Context`, parameter types, return type, and a `variadic` flag. Adding support for a new builtin command means adding a line here. See `docs/CURRENT_STATUS.md` for a coverage table showing what is registered vs. what rtorrent exposes.
- A context is entered by **binding a named receiver** in one of three places: a `fn move_completed(dl: Download) { ... }` declaration, an `#[on(event.download.finished)] fn ...(dl: Download)` handler, or a multicall iterator closure `view("seeding").each |dl: Download| { ... }`. The receiver is detected by its *type* — a context type (`Download`/`File`/`Peer`/`Tracker`) marks a receiver, anything else is a value parameter — and it must be the first parameter.
- The bound parameter (`dl`) is a *receiver*: `dl.name()` resolves to `d.name`. The typechecker (`check_call`) and codegen (`resolve_call_name`) both perform this `receiver.method` → `prefix+method` rewrite, driven by `Context::command_prefix`. (Bare `d.*` inside a receiver-bound body still works too, since the active `Context` is entered as well.)

### Schedules & event hooks (attributes)

Schedules and event handlers are plain functions decorated with Rust-style attributes; `schedule`/`on` are **not** keywords. `parse_attribute` parses `#[ name ( args ) ]` generically, then `lower_fn_attrs` turns it into `ast::FnAttr`:

```
#[schedule(delay = 10, interval = 10)]   priv fn watch_start() -> void { ... }
#[on(event.download.finished)]           priv fn move_complete(dl: Download) { ... }
```

Every `fn` lowers to a `method.insert`; the attribute only *adds a registration line that references it by name* — `schedule2 = <key>, <delay>, <interval>, "<fn>="` or `method.set_key = <event>, <key>, "<fn>="`. The rtorrent key derives from the **fn name** by default; override with a positional string (`#[schedule("key", ...)]`) or `key = "..."` (`#[on(evt, key = "...")]`). Attributes are validated in `typeck::check_fn_attrs` (schedule fns take no receiver/params; an `on` receiver must match the event's context). Value attributes (`#[static]`/`#[rlookup]`) on `let`/`const` are a *separate* `ast::Attr` — don't conflate them with `FnAttr`.

## Type system (`typeck.rs`)

Two passes: pass 1 collects all top-level declaration signatures into `symbols` (so forward references work — see `forward_reference` in `examples/config.rtcc`); pass 2 checks bodies. Types are `value`, `bool`, `string`, `list`, `void`, and tuples. Coercions live in `types_compatible`: `value`↔`bool`, anything→`string` (rtorrent stringifies freely via `cat`), and `void` is compatible with everything (a deliberate escape hatch — unknown idents currently resolve to `void` rather than erroring, to stay permissive).

## Codegen (`codegen.rs`) — the subtle part

The same expression lowers to *different syntax* depending on where it lands, tracked by the `EmitCtx` enum:
- `TopLevel` → `cmd = arg1, arg2`
- `Nested` (argument position) → `(cmd, arg1, arg2)`
- `Quoted` (inside a function body string) → statements joined with ` ; `

**String escaping is depth-sensitive.** Function bodies, branch arms, etc. are emitted as quoted strings that nest. `quote_depth` tracks nesting and `escaped_quote()` computes the right number of backslashes (depth 0 → `"`, depth 1 → `\"`, depth 2 → `\\\"`, doubling each level). When adding emission paths that introduce a new quoting level, increment/decrement `quote_depth` around them or escaping will be wrong. The `codegen_quote_depth_escaping` test guards this.

**Multicall surface (`view(...)`/`.files()/.peers()/.trackers()`):** multicalls use a typed iterator with `.each`. The *source* (an `ast::MulticallSource`, built by `parser.rs::classify_multicall_source`) drives codegen — never the closure param type alone: `view(V)` → `d.multicall2`/`d.multicall.filtered` with `V` as the view; `<dl>.files()/.peers()/.trackers()` → `f./p./t.multicall` with the current download's hash threaded as the target (`$d.hash=`). `.filter(...)` supplies the view predicate (→ `d.multicall.filtered`) or the file glob slot. `emit_multicall` derives `(command, lead_args)` from the source, then reuses the column/anon machinery below. (The old `d.each(...) |..|` call form was removed; postfix `.each`/`.filter` chaining needs the lexer `Dot` token.) See `docs/CURRENT_STATUS.md` → Multicalls.

**Auto-lifting:** multicall closures too complex to inline get hoisted into generated `__rtcc_anon_N` methods (collected in `anon_methods` and prepended to the output). Because an anon method is its own top-level `method.insert`, `emit_multicall` resets `quote_depth` to 0 before emitting the lifted body, so its escaping doesn't inherit the enclosing context. Simple multicalls instead compile to direct column lists (`try_simple_multicall`). `let` bindings in bodies are not emitted as variables — they are inlined at use sites via `local_exprs`. `save_state`/`restore_state` snapshot the alias/context maps around any scoped emission.

## Adding a language feature

A new construct typically touches the whole pipeline in order: token in `lexer.rs` (note: dotted identifiers like `d.name` are lexed as a single `Ident`; keywords are checked *before* consuming dots) → AST node in `ast.rs` → parse rule in `parser.rs` (expressions use Pratt parsing, `infix_bp` defines precedence) → type rule in `typeck.rs` → emission in `codegen.rs`. Builtin command additions are the exception — they only need a line in `registry.rs`.
