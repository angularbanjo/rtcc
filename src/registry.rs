use std::collections::HashMap;

use crate::ast::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Global,
    Download,
    File,
    Peer,
    Tracker,
}

impl std::fmt::Display for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Context::Global => write!(f, "Global"),
            Context::Download => write!(f, "Download"),
            Context::File => write!(f, "File"),
            Context::Peer => write!(f, "Peer"),
            Context::Tracker => write!(f, "Tracker"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CommandDef {
    pub name: String,
    pub context: Context,
    pub params: Vec<Type>,
    pub return_type: Type,
    pub variadic: bool,
}

pub struct Registry {
    commands: HashMap<String, CommandDef>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    pub fn new() -> Self {
        let mut reg = Self {
            commands: HashMap::new(),
        };
        reg.register_builtins();
        reg
    }

    pub fn lookup(&self, name: &str) -> Option<&CommandDef> {
        self.commands.get(name)
    }

    pub fn all_commands(&self) -> impl Iterator<Item = &CommandDef> {
        self.commands.values()
    }

    fn add(&mut self, name: &str, ctx: Context, params: Vec<Type>, ret: Type, variadic: bool) {
        self.commands.insert(
            name.to_string(),
            CommandDef {
                name: name.to_string(),
                context: ctx,
                params,
                return_type: ret,
                variadic,
            },
        );
    }

    fn register_builtins(&mut self) {
        use Context::*;
        use Type::*;

        // ── Global commands ──────────────────────────────────

        // cat: concatenate any number of values into a string
        self.add("cat", Global, vec![], String, true);

        // Math operations
        self.add("math.add", Global, vec![Value, Value], Value, true);
        self.add("math.sub", Global, vec![Value, Value], Value, false);
        self.add("math.mul", Global, vec![Value, Value], Value, true);
        self.add("math.div", Global, vec![Value, Value], Value, false);
        self.add("math.mod", Global, vec![Value, Value], Value, false);
        self.add("math.min", Global, vec![Value, Value], Value, true);
        self.add("math.max", Global, vec![Value, Value], Value, true);
        self.add("math.cnt", Global, vec![Value], Value, true);
        self.add("math.avg", Global, vec![Value], Value, true);

        // Comparison / Logic
        self.add("equal", Global, vec![Value, Value], Bool, false);
        self.add("greater", Global, vec![Value, Value], Bool, false);
        self.add("less", Global, vec![Value, Value], Bool, false);
        self.add("not", Global, vec![Bool], Bool, false);
        self.add("and", Global, vec![Bool, Bool], Bool, true);
        self.add("or", Global, vec![Bool, Bool], Bool, true);

        // Conversion
        self.add("value", Global, vec![String], Value, false);
        self.add("to_string", Global, vec![Value], String, false);

        // Control flow (used internally by codegen)
        self.add("if", Global, vec![Value], Void, true);
        self.add("branch", Global, vec![Value], Void, true);

        // Execute
        self.add("execute.throw", Global, vec![String], Void, true);
        self.add("execute.nothrow", Global, vec![String], Void, true);
        self.add("execute2", Global, vec![String], Void, true);
        self.add("execute.capture", Global, vec![String], String, true);
        self.add("execute.capture_nothrow", Global, vec![String], String, true);

        // System
        self.add("system.hostname", Global, vec![], String, false);
        self.add("system.pid", Global, vec![], Value, false);
        self.add("system.client_version", Global, vec![], String, false);
        self.add("system.library_version", Global, vec![], String, false);
        self.add("system.cwd", Global, vec![], String, false);
        self.add("system.cwd.set", Global, vec![String], Void, false);
        self.add("system.umask.set", Global, vec![Value], Void, false);
        self.add("system.file.allocate", Global, vec![], Value, false);
        self.add("system.file.allocate.set", Global, vec![Value], Void, false);

        // Print / Log
        self.add("print", Global, vec![String], Void, true);
        self.add("log.open_file", Global, vec![String, String], Void, false);
        self.add(
            "log.add_output",
            Global,
            vec![String, String],
            Void,
            false,
        );

        // method.* (used by compiler, also available to users)
        self.add("method.insert", Global, vec![String], Void, true);
        self.add("method.set_key", Global, vec![String, String], Void, true);

        // Scheduling
        self.add("schedule2", Global, vec![String, Value, Value], Void, true);
        self.add("schedule_remove2", Global, vec![String], Void, false);

        // Network
        self.add("network.port_range.set", Global, vec![String], Void, false);
        self.add("network.port_random.set", Global, vec![Bool], Void, false);
        self.add(
            "network.max_open_files.set",
            Global,
            vec![Value],
            Void,
            false,
        );
        self.add(
            "network.max_open_sockets.set",
            Global,
            vec![Value],
            Void,
            false,
        );
        self.add(
            "network.http.max_open.set",
            Global,
            vec![Value],
            Void,
            false,
        );
        self.add("network.http.dns_cache_timeout.set", Global, vec![Value], Void, false);
        self.add("network.scgi.open_local", Global, vec![String], Void, false);
        self.add("network.scgi.open_port", Global, vec![String], Void, false);
        self.add("network.send_buffer.size.set", Global, vec![Value], Void, false);
        self.add("network.receive_buffer.size.set", Global, vec![Value], Void, false);

        // Protocol
        self.add("protocol.pex.set", Global, vec![Bool], Void, false);
        self.add("protocol.pex", Global, vec![], Bool, false);
        self.add("protocol.encryption.set", Global, vec![String], Void, false);
        self.add("protocol.connection.leech.set", Global, vec![String], Void, false);
        self.add("protocol.connection.seed.set", Global, vec![String], Void, false);

        // Throttle
        self.add(
            "throttle.global_down.max_rate.set_kb",
            Global,
            vec![Value],
            Void,
            false,
        );
        self.add(
            "throttle.global_up.max_rate.set_kb",
            Global,
            vec![Value],
            Void,
            false,
        );
        self.add("throttle.global_down.max_rate", Global, vec![], Value, false);
        self.add("throttle.global_up.max_rate", Global, vec![], Value, false);
        self.add("throttle.max_uploads.set", Global, vec![Value], Void, false);
        self.add("throttle.max_downloads.set", Global, vec![Value], Void, false);
        self.add("throttle.max_uploads.global.set", Global, vec![Value], Void, false);
        self.add("throttle.max_downloads.global.set", Global, vec![Value], Void, false);
        self.add("throttle.min_peers.normal.set", Global, vec![Value], Void, false);
        self.add("throttle.max_peers.normal.set", Global, vec![Value], Void, false);
        self.add("throttle.min_peers.seed.set", Global, vec![Value], Void, false);
        self.add("throttle.max_peers.seed.set", Global, vec![Value], Void, false);
        self.add("throttle.max_uploads.div.set", Global, vec![Value], Void, false);
        self.add("throttle.max_downloads.div.set", Global, vec![Value], Void, false);

        // Session
        self.add("session.path.set", Global, vec![String], Void, false);
        self.add("session.path", Global, vec![], String, false);
        self.add("session.use_lock.set", Global, vec![Bool], Void, false);
        self.add("session.on_completion.set", Global, vec![Bool], Void, false);

        // Directory
        self.add(
            "directory.default.set",
            Global,
            vec![String],
            Void,
            false,
        );
        self.add("directory.default", Global, vec![], String, false);

        // Load commands
        self.add("load.start", Global, vec![String], Void, true);
        self.add("load.start_verbose", Global, vec![String], Void, true);
        self.add("load.normal", Global, vec![String], Void, true);

        // View
        self.add("view.sort_current", Global, vec![String, String], Void, false);
        self.add("view.sort_new", Global, vec![String, String], Void, false);
        self.add("view.sort", Global, vec![String], Void, true);

        // Encoding
        self.add("encoding.add", Global, vec![String], Void, true);

        // Pieces
        self.add("pieces.hash.on_completion.set", Global, vec![Bool], Void, false);
        self.add("pieces.memory.max.set", Global, vec![Value], Void, false);

        // DH / keys
        self.add("dht.mode.set", Global, vec![String], Void, false);
        self.add("dht.port.set", Global, vec![Value], Void, false);

        // Multicall. These are escape-hatch direct-call signatures; the
        // ergonomic surface is the `view(...)/.files()/.peers()/.trackers()`
        // iterator form (see codegen::emit_multicall).
        self.add("d.multicall2", Global, vec![String], List, true);
        self.add("d.multicall.filtered", Global, vec![String, String], List, true);
        self.add("f.multicall", Global, vec![String, String], List, true);
        self.add("p.multicall", Global, vec![String], List, true);
        self.add("t.multicall", Global, vec![String], List, true);

        // ── Download (d.*) commands ──────────────────────────

        self.add("d.name", Download, vec![], String, false);
        self.add("d.base_filename", Download, vec![], String, false);
        self.add("d.base_path", Download, vec![], String, false);
        self.add("d.directory", Download, vec![], String, false);
        self.add("d.directory.set", Download, vec![String], Void, false);
        self.add("d.directory_base", Download, vec![], String, false);
        self.add("d.directory_base.set", Download, vec![String], Void, false);
        self.add("d.hash", Download, vec![], String, false);
        self.add("d.tied_to_file", Download, vec![], String, false);
        self.add("d.tied_to_file.set", Download, vec![String], Void, false);

        self.add("d.is_active", Download, vec![], Bool, false);
        self.add("d.is_open", Download, vec![], Bool, false);
        self.add("d.is_multi_file", Download, vec![], Bool, false);
        self.add("d.is_private", Download, vec![], Bool, false);
        self.add("d.is_hash_checked", Download, vec![], Bool, false);
        self.add("d.is_hash_checking", Download, vec![], Bool, false);
        self.add("d.is_not_partially_done", Download, vec![], Bool, false);
        self.add("d.is_partially_done", Download, vec![], Bool, false);
        self.add("d.complete", Download, vec![], Bool, false);

        self.add("d.size_bytes", Download, vec![], Value, false);
        self.add("d.bytes_done", Download, vec![], Value, false);
        self.add("d.size_chunks", Download, vec![], Value, false);
        self.add("d.completed_bytes", Download, vec![], Value, false);
        self.add("d.completed_chunks", Download, vec![], Value, false);
        self.add("d.chunk_size", Download, vec![], Value, false);
        self.add("d.up.total", Download, vec![], Value, false);
        self.add("d.up.rate", Download, vec![], Value, false);
        self.add("d.down.total", Download, vec![], Value, false);
        self.add("d.down.rate", Download, vec![], Value, false);
        self.add("d.ratio", Download, vec![], Value, false);
        self.add("d.creation_date", Download, vec![], Value, false);
        self.add("d.timestamp.started", Download, vec![], Value, false);
        self.add("d.timestamp.finished", Download, vec![], Value, false);

        self.add("d.priority", Download, vec![], Value, false);
        self.add("d.priority.set", Download, vec![Value], Void, false);
        self.add("d.throttle_name", Download, vec![], String, false);
        self.add("d.throttle_name.set", Download, vec![String], Void, false);
        self.add("d.connection_current", Download, vec![], String, false);
        self.add("d.connection_current.set", Download, vec![String], Void, false);

        self.add("d.custom1", Download, vec![], String, false);
        self.add("d.custom1.set", Download, vec![String], Void, false);
        self.add("d.custom2", Download, vec![], String, false);
        self.add("d.custom2.set", Download, vec![String], Void, false);
        self.add("d.custom3", Download, vec![], String, false);
        self.add("d.custom3.set", Download, vec![String], Void, false);
        self.add("d.custom4", Download, vec![], String, false);
        self.add("d.custom4.set", Download, vec![String], Void, false);
        self.add("d.custom5", Download, vec![], String, false);
        self.add("d.custom5.set", Download, vec![String], Void, false);
        self.add("d.custom", Download, vec![String], String, false);
        self.add("d.custom.set", Download, vec![String, String], Void, false);

        // d.* actions
        self.add("d.start", Download, vec![], Void, false);
        self.add("d.stop", Download, vec![], Void, false);
        self.add("d.close", Download, vec![], Void, false);
        self.add("d.erase", Download, vec![], Void, false);
        self.add("d.pause", Download, vec![], Void, false);
        self.add("d.resume", Download, vec![], Void, false);
        self.add("d.check_hash", Download, vec![], Void, false);
        self.add("d.save_full_session", Download, vec![], Void, false);
        self.add("d.save_resume", Download, vec![], Void, false);
        self.add("d.open", Download, vec![], Void, false);

        self.add("d.peers_max", Download, vec![], Value, false);
        self.add("d.peers_max.set", Download, vec![Value], Void, false);
        self.add("d.peers_min", Download, vec![], Value, false);
        self.add("d.peers_min.set", Download, vec![Value], Void, false);
        self.add("d.peers_connected", Download, vec![], Value, false);
        self.add("d.uploads_max", Download, vec![], Value, false);
        self.add("d.uploads_max.set", Download, vec![Value], Void, false);

        self.add("d.tracker_size", Download, vec![], Value, false);
        self.add("d.message", Download, vec![], String, false);
        self.add("d.message.set", Download, vec![String], Void, false);

        self.add("d.state", Download, vec![], Value, false);
        self.add("d.state_changed", Download, vec![], Value, false);
        self.add("d.state_counter", Download, vec![], Value, false);

        self.add("d.views", Download, vec![], List, false);
        self.add("d.views.has", Download, vec![String], Bool, false);
        self.add("d.views.push_back", Download, vec![String], Void, false);
        self.add("d.views.push_back_unique", Download, vec![String], Void, false);
        self.add("d.views.remove", Download, vec![String], Void, false);

        // ── File (f.*) commands ──────────────────────────────

        self.add("f.path", File, vec![], String, false);
        self.add("f.frozen_path", File, vec![], String, false);
        self.add("f.filename_last", File, vec![], String, false);
        self.add("f.offset", File, vec![], Value, false);
        self.add("f.size_bytes", File, vec![], Value, false);
        self.add("f.size_chunks", File, vec![], Value, false);
        self.add("f.completed_chunks", File, vec![], Value, false);
        self.add("f.priority", File, vec![], Value, false);
        self.add("f.priority.set", File, vec![Value], Void, false);
        self.add("f.is_created", File, vec![], Bool, false);
        self.add("f.is_open", File, vec![], Bool, false);

        // ── Peer (p.*) commands ──────────────────────────────

        self.add("p.address", Peer, vec![], String, false);
        self.add("p.port", Peer, vec![], Value, false);
        self.add("p.client_version", Peer, vec![], String, false);
        self.add("p.id", Peer, vec![], String, false);
        self.add("p.id_html", Peer, vec![], String, false);
        self.add("p.is_encrypted", Peer, vec![], Bool, false);
        self.add("p.is_incoming", Peer, vec![], Bool, false);
        self.add("p.is_obfuscated", Peer, vec![], Bool, false);
        self.add("p.is_snubbed", Peer, vec![], Bool, false);
        self.add("p.completed_percent", Peer, vec![], Value, false);
        self.add("p.up_rate", Peer, vec![], Value, false);
        self.add("p.up_total", Peer, vec![], Value, false);
        self.add("p.down_rate", Peer, vec![], Value, false);
        self.add("p.down_total", Peer, vec![], Value, false);
        self.add("p.banned.set", Peer, vec![Value], Void, false);
        self.add("p.snubbed.set", Peer, vec![Value], Void, false);
        self.add("p.disconnect", Peer, vec![], Void, false);

        // ── Tracker (t.*) commands ───────────────────────────

        self.add("t.url", Tracker, vec![], String, false);
        self.add("t.type", Tracker, vec![], Value, false);
        self.add("t.group", Tracker, vec![], Value, false);
        self.add("t.id", Tracker, vec![], String, false);
        self.add("t.is_usable", Tracker, vec![], Bool, false);
        self.add("t.is_enabled", Tracker, vec![], Bool, false);
        self.add("t.is_enabled.set", Tracker, vec![Bool], Void, false);
        self.add("t.is_open", Tracker, vec![], Bool, false);
        self.add("t.normal.scrape_complete", Tracker, vec![], Value, false);
        self.add("t.normal.scrape_incomplete", Tracker, vec![], Value, false);
        self.add("t.scrape_complete", Tracker, vec![], Value, false);
        self.add("t.scrape_incomplete", Tracker, vec![], Value, false);
        self.add("t.activity_time_last", Tracker, vec![], Value, false);
    }
}

impl Context {
    /// Returns true if commands from `self` context are available inside `active` context.
    pub fn available_in(self, active: Context) -> bool {
        match self {
            Context::Global => true, // Global commands available everywhere
            other => other == active,
        }
    }

    pub fn from_context_type(ct: &crate::ast::ContextType) -> Context {
        match ct {
            crate::ast::ContextType::Download => Context::Download,
            crate::ast::ContextType::File => Context::File,
            crate::ast::ContextType::Peer => Context::Peer,
            crate::ast::ContextType::Tracker => Context::Tracker,
        }
    }

    /// Returns the `d.`/`f.`/`p.`/`t.` prefix for this context.
    pub fn command_prefix(self) -> &'static str {
        match self {
            Context::Download => "d.",
            Context::File => "f.",
            Context::Peer => "p.",
            Context::Tracker => "t.",
            Context::Global => "",
        }
    }
}
