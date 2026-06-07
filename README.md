# rtcc - rtorrent config compiler

rtcc is a compiler (well, really, a transpiler) for the [rtorrent config format](https://github.com/rakshasa/rtorrent/wiki/Config-Guide). It translates a typed, Rust-inspired syntax into an equivalent real rtorrent configuration.

:warning: Early in development! Design decisions may change a lot without warning, and I haven't really tested out all of the generated code.

## Features

rtcc supports:

- Rust-like syntax for variable assignments (`priv const cfg.myvariable: string = "foo"`)
- Function calls (`protocol.pex.set(false)`)
- Reusable function definitions
- Strong typing
- for-each style syntax for multicall methods

## Examples

### Basic variables and functions

Variables are declared with modifiers and types. Known rtorrent attributes are called like
functions; variable references are automatically dereferenced at point-of-use.

```
priv const cfg.basedir: string = "/rtorrent/";
priv const cfg.download: string = cat(cfg.basedir, "download/");
priv const cfg.session: string = cat(cfg.basedir, "session/");
priv const cfg.watch: string = cat(cfg.basedir, "watch/");

session.path.set(cfg.session);
directory.default.set(cfg.download);

network.port_range.set("50000-50000");
network.port_random.set(false);
protocol.pex.set(false);
```

Outputs:

```
method.insert = cfg.basedir, private|const|string, "/rtorrent/"
method.insert = cfg.download, private|const|string, (cat, (cfg.basedir), "download/")
method.insert = cfg.session, private|const|string, (cat, (cfg.basedir), "session/")
method.insert = cfg.watch, private|const|string, (cat, (cfg.basedir), "watch/")

session.path.set = (cfg.session)
directory.default.set = (cfg.download)

network.port_range.set = 50000-50000
network.port_random.set = 0
protocol.pex.set = 0
```

### Function definitions

Function declarations use the same modifiers as variable declarations.

```
priv fn my_function(dl: Download) -> void {
    dl.save_full_session();
}
```

Outputs:

```
method.insert = my_function, simple|private, "d.save_full_session="
```

### Scheduled commands

Scheduled commands are defined using Rust-style attributes:

```
#[schedule(delay = 10, interval = 10)]
priv fn watch_start() -> void {
    load.start_verbose(cat(cfg.watch, "*.torrent"));
}
```

Outputs:

```
method.insert = watch_start, simple|private, "load.start_verbose = (cat, (cfg.watch), \"*.torrent\")"
schedule2 = watch_start, 10, 10, "watch_start="
```

### Events

Event hooks are also defined using Rust-style attributes:

```
#[on(event.download.finished)]
priv fn dedupe_files(dl: Download) -> void {
    dl.files().filter("*.nfo").each |f: File| {
        f.priority.set(0);
    };
}
```

Outputs:

```
method.insert = dedupe_files, simple|private, "f.multicall = $d.hash=, *.nfo, f.priority.set=0"
method.set_key = event.download.finished, dedupe_files, "dedupe_files="
```
