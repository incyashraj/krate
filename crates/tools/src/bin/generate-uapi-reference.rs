use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use krate_manifest::supported_phase2_capability_specs;
use wit_parser::{
    Function, FunctionKind, Interface, Resolve, Type, TypeDefKind, TypeId, WorldItem,
};

fn main() -> Result<()> {
    let root = workspace_root();
    let wit_dir = root.join("wit/krate/phase2");
    let output = root.join("docs/book/src/reference/uapi/index.md");

    let mut resolve = Resolve::default();
    let (app_package, _) = resolve
        .push_dir(&wit_dir)
        .with_context(|| format!("parse WIT package at {}", wit_dir.display()))?;

    let world_id = resolve
        .select_world(&[app_package], Some("cli"))
        .context("select krate:app/cli world")?;

    let markdown = render_reference(&resolve, world_id)?;

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("create output directory {}", parent.display()))?;
    }
    fs::write(&output, markdown).with_context(|| format!("write {}", output.display()))?;

    Ok(())
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn render_reference(resolve: &Resolve, world_id: wit_parser::WorldId) -> Result<String> {
    let world = &resolve.worlds[world_id];
    let package = world
        .package
        .map(|id| resolve.packages[id].name.to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let mut out = String::new();
    writeln!(out, "# API reference")?;
    writeln!(out)?;
    writeln!(
        out,
        "Every interface and function an app without a window can call. This page is written by a tool from the definitions in `wit/krate/phase2`, so it always matches the code. Windows, drawing and widgets are in the [Rust SDK](../../uapi/rust-sdk.md)."
    )?;
    writeln!(out)?;
    writeln!(out, "The world is `{}`, from `{}`.", world.name, package)?;
    writeln!(out)?;
    writeln!(out, "It gives an app these interfaces:")?;
    writeln!(out)?;

    for (key, item) in &world.imports {
        if let WorldItem::Interface { id, .. } = item {
            let interface = &resolve.interfaces[*id];
            let name = interface_name(resolve, interface);
            writeln!(out, "- `{name}`")?;
        } else {
            writeln!(out, "- `{}`", String::from(key.clone()))?;
        }
    }

    writeln!(out)?;
    writeln!(out, "The app exports:")?;
    writeln!(out)?;
    for (key, item) in &world.exports {
        match item {
            WorldItem::Function(function) => {
                writeln!(out, "- `{}`", render_function(resolve, function))?;
            }
            _ => writeln!(out, "- `{}`", String::from(key.clone()))?,
        }
    }

    let mut interfaces = world
        .imports
        .values()
        .filter_map(|item| match item {
            WorldItem::Interface { id, .. } => Some(*id),
            _ => None,
        })
        .collect::<Vec<_>>();
    interfaces.sort_by_key(|id| interface_name(resolve, &resolve.interfaces[*id]));

    for id in interfaces {
        render_interface(resolve, id, &mut out)?;
    }

    Ok(out)
}

fn render_interface(
    resolve: &Resolve,
    id: wit_parser::InterfaceId,
    out: &mut String,
) -> Result<()> {
    let interface = &resolve.interfaces[id];
    let name = interface_name(resolve, interface);

    writeln!(out)?;
    writeln!(out, "## `{name}`")?;
    writeln!(out)?;

    if let Some(summary) = interface_summary(&name) {
        writeln!(out, "{summary}")?;
        writeln!(out)?;
    }

    let capability_patterns = capability_patterns_for_interface(&name);
    let notes = capability_notes(&name);
    if !capability_patterns.is_empty() || !notes.is_empty() {
        writeln!(out, "### Permissions")?;
        writeln!(out)?;

        if !capability_patterns.is_empty() {
            writeln!(
                out,
                "What an app can ask for here, generated from the runtime manifest table:"
            )?;
            writeln!(out)?;
            for pattern in capability_patterns {
                writeln!(out, "- `{}` - {}", pattern.capability, pattern.grant_kind)?;
            }
            writeln!(out)?;
        }

        for note in notes {
            writeln!(out, "- {note}")?;
        }
        if !notes.is_empty() {
            writeln!(out)?;
        }
    }

    if let Some(example) = rust_example(&name) {
        writeln!(out, "### In Rust")?;
        writeln!(out)?;
        writeln!(out, "```rust")?;
        write!(out, "{example}")?;
        writeln!(out, "```")?;
        writeln!(out)?;
    }

    let resource_type_ids = interface
        .types
        .values()
        .copied()
        .filter(|type_id| matches!(resolve.types[*type_id].kind, TypeDefKind::Resource))
        .collect::<Vec<_>>();

    let freestanding = interface
        .functions
        .values()
        .filter(|func| func.kind.resource().is_none())
        .collect::<Vec<_>>();

    if !freestanding.is_empty() {
        writeln!(out, "### Functions")?;
        writeln!(out)?;
        for func in freestanding {
            render_function_entry(resolve, &name, func, out)?;
        }
        writeln!(out)?;
    }

    let visible_types = interface
        .types
        .values()
        .copied()
        .filter(|type_id| is_renderable_type_def(resolve, *type_id))
        .collect::<Vec<_>>();

    if !visible_types.is_empty() {
        writeln!(out, "### Types")?;
        writeln!(out)?;
        for type_id in visible_types {
            render_type_def(resolve, type_id, out)?;
        }
    }

    for type_id in resource_type_ids {
        let methods = interface
            .functions
            .values()
            .filter(|func| func.kind.resource() == Some(type_id))
            .collect::<Vec<_>>();
        if methods.is_empty() {
            continue;
        }

        let name = resolve.types[type_id].name.as_deref().unwrap_or("resource");
        writeln!(out, "#### `{name}` methods")?;
        writeln!(out)?;
        for method in methods {
            render_function_entry(resolve, &interface_name(resolve, interface), method, out)?;
        }
        writeln!(out)?;
    }

    Ok(())
}

fn render_type_def(resolve: &Resolve, type_id: TypeId, out: &mut String) -> Result<()> {
    let ty = &resolve.types[type_id];
    let name = ty.name.as_deref().unwrap_or("anonymous");

    match &ty.kind {
        TypeDefKind::Record(record) => {
            writeln!(out, "#### `{name}` record")?;
            writeln!(out)?;
            write_docs(&ty.docs, out)?;
            for field in &record.fields {
                write_docs(&field.docs, out)?;
                writeln!(
                    out,
                    "- `{}`: `{}`",
                    field.name,
                    render_type(resolve, &field.ty)
                )?;
            }
            writeln!(out)?;
        }
        TypeDefKind::Enum(enum_) => {
            writeln!(out, "#### `{name}` enum")?;
            writeln!(out)?;
            write_docs(&ty.docs, out)?;
            for case in &enum_.cases {
                write_docs(&case.docs, out)?;
                writeln!(out, "- `{}`", case.name)?;
            }
            writeln!(out)?;
        }
        TypeDefKind::Variant(variant) => {
            writeln!(out, "#### `{name}` variant")?;
            writeln!(out)?;
            write_docs(&ty.docs, out)?;
            for case in &variant.cases {
                write_docs(&case.docs, out)?;
                if let Some(ty) = &case.ty {
                    writeln!(out, "- `{}`: `{}`", case.name, render_type(resolve, ty))?;
                } else {
                    writeln!(out, "- `{}`", case.name)?;
                }
            }
            writeln!(out)?;
        }
        TypeDefKind::Resource => {
            writeln!(out, "#### `{name}` resource")?;
            writeln!(out)?;
            write_docs(&ty.docs, out)?;
        }
        TypeDefKind::Type(inner) => {
            writeln!(out, "#### `{name}` type")?;
            writeln!(out)?;
            write_docs(&ty.docs, out)?;
            writeln!(out, "`{}`", render_type(resolve, inner))?;
            writeln!(out)?;
        }
        _ => {
            writeln!(out, "#### `{name}` {}", ty.kind.as_str())?;
            writeln!(out)?;
            write_docs(&ty.docs, out)?;
        }
    }

    Ok(())
}

fn render_function_entry(
    resolve: &Resolve,
    interface_name: &str,
    function: &Function,
    out: &mut String,
) -> Result<()> {
    write_docs(&function.docs, out)?;
    writeln!(out, "- `{}`", render_function(resolve, function))?;

    let function_name = function_note_key(resolve, function);
    for note in function_notes(interface_name, &function_name) {
        writeln!(out, "  - {note}")?;
    }

    Ok(())
}

fn function_note_key(resolve: &Resolve, function: &Function) -> String {
    let name = render_function_name(resolve, function);
    if let Some(resource_id) = function.kind.resource() {
        let resource_name = resolve.types[resource_id]
            .name
            .as_deref()
            .unwrap_or("resource");
        format!("{resource_name}.{name}")
    } else {
        name
    }
}

fn render_function(resolve: &Resolve, function: &Function) -> String {
    let mut rendered = String::new();
    rendered.push_str(&render_function_name(resolve, function));
    rendered.push('(');

    let params = function
        .params
        .iter()
        .filter(|(name, _)| !(function.kind.resource().is_some() && name == "self"))
        .collect::<Vec<_>>();

    for (index, (name, ty)) in params.iter().enumerate() {
        if index > 0 {
            rendered.push_str(", ");
        }
        rendered.push_str(name);
        rendered.push_str(": ");
        rendered.push_str(&render_type(resolve, ty));
    }

    rendered.push(')');

    if let Some(result) = &function.result {
        rendered.push_str(" -> ");
        rendered.push_str(&render_type(resolve, result));
    }

    if matches!(
        function.kind,
        FunctionKind::Constructor(_) | FunctionKind::Static(_) | FunctionKind::AsyncStatic(_)
    ) {
        rendered.push_str(" [resource]");
    }

    rendered
}

fn render_function_name(resolve: &Resolve, function: &Function) -> String {
    if let Some(resource_id) = function.kind.resource() {
        let resource_name = resolve.types[resource_id]
            .name
            .as_deref()
            .unwrap_or("resource");
        for prefix in [
            format!("[method]{resource_name}."),
            format!("[static]{resource_name}."),
        ] {
            if let Some(name) = function.name.strip_prefix(&prefix) {
                return name.to_string();
            }
        }
        if let Some(name) = function.name.strip_prefix("[constructor]") {
            return name.to_string();
        }
    }

    function.name.clone()
}

fn is_renderable_type_def(resolve: &Resolve, type_id: TypeId) -> bool {
    let ty = &resolve.types[type_id];
    match &ty.kind {
        TypeDefKind::Type(inner) => {
            let Some(name) = &ty.name else {
                return false;
            };
            render_type(resolve, inner) != *name
        }
        _ => true,
    }
}

fn write_docs(docs: &wit_parser::Docs, out: &mut String) -> Result<()> {
    let Some(contents) = docs.contents.as_deref() else {
        return Ok(());
    };

    let trimmed = contents.trim();
    if trimmed.is_empty() {
        return Ok(());
    }

    let mut text = trimmed
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n");
    for (old, now) in OUTGROWN_DOCS {
        text = text.replace(old, now);
    }
    for line in text.lines() {
        writeln!(out, "> {line}")?;
    }
    writeln!(out)?;

    Ok(())
}

/// Comments in the WIT that describe the first runtime, and what is true now.
///
/// The WIT keeps its words: they are copied into every app's generated
/// bindings, so editing one there rewrites every app. A reader of the
/// reference gets today's answer.
const OUTGROWN_DOCS: &[(&str, &str)] = &[
    (
        "Path text is not accepted by the Phase 2 path rules.",
        "The path is not one an app may use.",
    ),
    (
        "Raw argument payload for the current CLI slice.\n\nThe Phase 2 host encodes arguments as newline-separated text. SDKs should\nexpose friendlier argument helpers over this raw transport.",
        "The app's arguments as text, one per line. The SDK splits them for you.",
    ),
    (
        "Currency formatting. Currency code selection remains future work.",
        "Currency formatting, with the currency symbol of the person's locale.",
    ),
    ("HTTP method for Phase 2 client requests.", "The HTTP method."),
    (
        "URL syntax or unsupported Phase 2 URL shape.",
        "The URL is not one Krate can read.",
    ),
    (
        "TLS setup failed. HTTPS is not yet implemented in the first Phase 2 adapter slice.",
        "The secure connection could not be set up.",
    ),
];

fn interface_summary(interface: &str) -> Option<&'static str> {
    match interface {
        "krate:fs/files@0.1.0" => {
            Some("Reading and writing files, in the folders the person allowed.")
        }
        "krate:fs/types@0.1.0" => Some("The records, modes and errors the file calls share."),
        "krate:io/args@0.1.0" => Some("The app's arguments: what comes after `--` in `krate run`."),
        "krate:io/log@0.1.0" => Some("Structured logs from the app."),
        "krate:io/stdio@0.1.0" => Some("Standard input, output and error."),
        "krate:io/streams@0.1.0" => Some("The byte streams behind standard input and output."),
        "krate:io/types@0.1.0" => Some("Shared IO log and error types."),
        "krate:locale/format@0.1.0" => {
            Some("Dates and numbers, written the way the person's system writes them.")
        }
        "krate:locale/info@0.1.0" => Some("The person's language, region and time zone."),
        "krate:locale/types@0.1.0" => Some("Locale and formatting type definitions."),
        "krate:net/http-client@0.1.0" => {
            Some("HTTP and HTTPS requests, to the hosts the person allowed.")
        }
        "krate:net/types@0.1.0" => Some("Shared network request, response, and error types."),
        "krate:time/clock@0.1.0" => Some("Wall-clock and monotonic clock reads."),
        "krate:time/sleep@0.1.0" => Some("Waiting for a set time."),
        _ => None,
    }
}

fn capability_notes(interface: &str) -> &'static [&'static str] {
    match interface {
        "krate:fs/files@0.1.0" => &[
            "`open`, `stat` and `list` need a matching `fs.read:PATH` grant.",
            "Writing, making a folder, removing and renaming need a matching `fs.write:PATH` grant.",
        ],
        "krate:io/args@0.1.0" => &[
            "`io.args` is granted by default.",
            "Arguments arrive as text, one per line.",
        ],
        "krate:io/stdio@0.1.0" | "krate:io/streams@0.1.0" => &[
            "`io.stdin`, `io.stdout` and `io.stderr` are granted by default.",
        ],
        "krate:io/log@0.1.0" => &["`io.log` is granted by default."],
        "krate:net/http-client@0.1.0" => &[
            "`get` and `fetch` need a matching `net.connect:HOST:PORT` grant, checked before a connection is opened.",
            "`http://` and `https://` both work. A response holds up to 1 MiB, and redirects are not followed: the app sees the redirect and decides.",
        ],
        "krate:time/clock@0.1.0" => {
            &["`time.clock` and `time.monotonic` are default grants."]
        }
        "krate:time/sleep@0.1.0" => &["`sleep-millis` requires `time.sleep`."],
        "krate:locale/info@0.1.0" | "krate:locale/format@0.1.0" => &[
            "Granted by default.",
        ],
        _ => &[],
    }
}

struct CapabilityPattern {
    capability: String,
    grant_kind: &'static str,
}

fn capability_patterns_for_interface(interface: &str) -> Vec<CapabilityPattern> {
    let Some(module) = capability_module_for_interface(interface) else {
        return Vec::new();
    };

    supported_phase2_capability_specs()
        .filter(|spec| spec.module() == module)
        .map(|spec| {
            let grant_kind = if spec.default_granted() {
                "default grant"
            } else {
                "manifest or session grant"
            };
            CapabilityPattern {
                capability: spec.display_pattern(),
                grant_kind,
            }
        })
        .collect()
}

fn capability_module_for_interface(interface: &str) -> Option<&str> {
    let (_, rest) = interface.split_once(':')?;
    let (module, interface_name) = rest.split_once('/')?;

    if interface_name.starts_with("types@") {
        return None;
    }

    match module {
        "io" | "fs" | "net" | "time" | "locale" => Some(module),
        _ => None,
    }
}

fn rust_example(interface: &str) -> Option<&'static str> {
    match interface {
        "krate:fs/files@0.1.0" => Some(
            "let text = krate::fs::read_to_string(\"notes.txt\")?;\nkrate::io::stdio::println(&text)?;\n",
        ),
        "krate:io/args@0.1.0" => Some(
            "let raw = krate::io::args::raw();\nlet first = krate::io::args::first_raw(&raw);\n",
        ),
        "krate:io/stdio@0.1.0" => Some(
            "krate::io::stdio::println(\"Hello from Krate\")?;\nkrate::io::stdio::eprintln(\"debug line\")?;\n",
        ),
        "krate:io/streams@0.1.0" => Some(
            "use krate::io::streams::OutputStreamExt;\n\nlet out = krate::io::stdio::stdout();\nout.write_line(\"ok\")?;\nout.flush()?;\n",
        ),
        "krate:net/http-client@0.1.0" => Some(
            "let body = krate::net::get_text(\"http://127.0.0.1:8080/data.txt\")?;\nkrate::io::stdio::println(&body)?;\n",
        ),
        "krate:time/clock@0.1.0" => Some(
            "let now = krate::time::now_millis();\nlet tick = krate::time::monotonic_nanos();\n",
        ),
        "krate:time/sleep@0.1.0" => Some("krate::time::sleep_millis(100);\n"),
        "krate:locale/info@0.1.0" => Some(
            "let locale = krate::locale::current();\nlet timezone = krate::locale::timezone();\n",
        ),
        "krate:locale/format@0.1.0" => Some(
            "let locale = krate::locale::current();\nlet text = krate::locale::format_number(42.0, krate::locale::NumberStyle::Decimal, &locale);\n",
        ),
        _ => None,
    }
}

fn function_notes(interface: &str, function: &str) -> &'static [&'static str] {
    match (interface, function) {
        ("krate:fs/files@0.1.0", "open") => &[
            "Opens a host file through Krate and returns a `file` handle.",
            "`read` needs `fs.read:PATH`; `write`, `append`, and `read-write` also need the matching write grant.",
        ],
        ("krate:fs/files@0.1.0", "stat") => &[
            "Reads file metadata without opening the file body.",
            "Requires `fs.read:PATH` for the path being inspected.",
        ],
        ("krate:fs/files@0.1.0", "list") => &[
            "Returns directory entry names for a granted directory.",
            "Requires `fs.list:PATH` before the adapter reads the directory.",
        ],
        ("krate:fs/files@0.1.0", "remove-file") => &[
            "Deletes one file.",
            "Requires `fs.remove:PATH`; missing grants fail before host deletion is attempted.",
        ],
        ("krate:fs/files@0.1.0", "remove-dir") => &[
            "Deletes one directory.",
            "Requires `fs.remove:PATH`; hosts can still reject non-empty directories.",
        ],
        ("krate:fs/files@0.1.0", "mkdir") => &[
            "Creates one directory.",
            "Requires `fs.mkdir:PATH` for the directory being created.",
        ],
        ("krate:fs/files@0.1.0", "rename") => &[
            "Moves or renames a file or directory.",
            "Requires grants for both sides: remove/write style access to the source and write style access to the destination.",
        ],
        ("krate:fs/files@0.1.0", "file.read") => &[
            "Reads up to `n` bytes from an opened file handle.",
            "The runtime rechecks the handle path before each adapter read.",
        ],
        ("krate:fs/files@0.1.0", "file.write") => &[
            "Writes bytes to an opened file handle and returns the number written.",
            "The runtime rechecks write permission before each adapter write.",
        ],
        ("krate:fs/files@0.1.0", "file.seek-set") => &[
            "Moves the file cursor to an absolute byte position.",
            "The handle must still be valid and backed by a granted file.",
        ],
        ("krate:fs/files@0.1.0", "file.seek-end") => &[
            "Moves the file cursor to the end and returns the new position.",
            "Useful before append-style writes or size checks.",
        ],
        ("krate:fs/files@0.1.0", "file.stat") => &[
            "Reads metadata for the opened file handle.",
            "The runtime rechecks the handle path before the adapter stat call.",
        ],
        ("krate:io/args@0.1.0", "raw") => &[
            "Returns the app arguments passed after `--` in `krate run`.",
            "The text has one argument per line; the SDK splits it for you.",
        ],
        ("krate:io/log@0.1.0", "emit") => &[
            "Sends one structured log event to the host.",
            "Fields are plain key/value strings so native hosts can map them to their own log systems.",
        ],
        ("krate:io/stdio@0.1.0", "stdin") => &[
            "Returns an input stream connected to the host standard input.",
            "Granted by default.",
        ],
        ("krate:io/stdio@0.1.0", "stdout") => &[
            "Returns an output stream connected to host standard output.",
            "Use this for normal command output that other tools may read.",
        ],
        ("krate:io/stdio@0.1.0", "stderr") => &[
            "Returns an output stream connected to host standard error.",
            "Use this for diagnostics and permission errors.",
        ],
        ("krate:io/streams@0.1.0", "input-stream.read") => &[
            "Reads up to `n` bytes from an input stream.",
            "A short read is valid; an empty read means the stream has no more bytes right now or is closed.",
        ],
        ("krate:io/streams@0.1.0", "input-stream.read-to-string") => &[
            "Reads the stream as UTF-8 text.",
            "Invalid UTF-8 returns `io-error.invalid-utf8` instead of lossy text.",
        ],
        ("krate:io/streams@0.1.0", "output-stream.write") => &[
            "Writes bytes to an output stream and returns the number accepted.",
            "Apps that need all bytes written should use `write-all` or an SDK helper.",
        ],
        ("krate:io/streams@0.1.0", "output-stream.write-all") => &[
            "Writes the full byte buffer or returns an IO error.",
            "Use this one to print a line.",
        ],
        ("krate:io/streams@0.1.0", "output-stream.flush") => &[
            "Asks the host to push buffered output through.",
            "Use it before exiting after important diagnostics or prompts.",
        ],
        ("krate:net/http-client@0.1.0", "get") => &[
            "Performs a simple HTTP GET and returns only the response body.",
            "Needs `net.connect:HOST:PORT` for that host.",
        ],
        ("krate:net/http-client@0.1.0", "fetch") => &[
            "Performs a lower-level HTTP request and returns status, headers, and body.",
            "The app chooses the method, headers and body. Krate sets `Host`, `Connection` and `Content-Length` itself.",
            "Timeouts, oversized bodies, malformed responses, and missing grants are typed as `net-error` cases.",
        ],
        ("krate:time/clock@0.1.0", "now-millis") => &[
            "Reads host wall-clock time in milliseconds since Unix epoch.",
            "This value can move backward or forward if the host clock changes.",
        ],
        ("krate:time/clock@0.1.0", "monotonic-nanos") => &[
            "Reads a non-decreasing timer in nanoseconds.",
            "Use this for durations instead of wall-clock time.",
        ],
        ("krate:time/sleep@0.1.0", "sleep-millis") => &[
            "Blocks the calling component task for at least the requested milliseconds.",
            "Requires `time.sleep`; hosts may wake slightly later than requested.",
        ],
        ("krate:locale/info@0.1.0", "current") => &[
            "Returns the host user's preferred locale as a BCP 47 string.",
            "Good for display choices, not for security decisions.",
        ],
        ("krate:locale/info@0.1.0", "timezone") => &[
            "Returns the host timezone name.",
            "Expected form is an IANA name such as `Asia/Singapore` when the host can provide one.",
        ],
        ("krate:locale/info@0.1.0", "utc-offset") => &[
            "Returns minutes east of UTC in the person's timezone at a Unix-millisecond instant, daylight saving included.",
            "Local time is `millis + offset * 60000`; use it for \"today\", streaks and schedules, never the UTC day.",
        ],
        ("krate:locale/format@0.1.0", "format-date") => &[
            "Formats a timestamp using a requested timezone, date style, and locale.",
            "The host owns the native formatting behavior so output can match the platform.",
        ],
        ("krate:locale/format@0.1.0", "format-number") => &[
            "Formats a number using a requested style and locale.",
            "Currency uses the symbol of the person's locale.",
        ],
        _ => &[],
    }
}

fn render_type(resolve: &Resolve, ty: &Type) -> String {
    match ty {
        Type::Bool => "bool".to_string(),
        Type::U8 => "u8".to_string(),
        Type::U16 => "u16".to_string(),
        Type::U32 => "u32".to_string(),
        Type::U64 => "u64".to_string(),
        Type::S8 => "s8".to_string(),
        Type::S16 => "s16".to_string(),
        Type::S32 => "s32".to_string(),
        Type::S64 => "s64".to_string(),
        Type::F32 => "f32".to_string(),
        Type::F64 => "f64".to_string(),
        Type::Char => "char".to_string(),
        Type::String => "string".to_string(),
        Type::ErrorContext => "error-context".to_string(),
        Type::Id(id) => render_type_id(resolve, *id),
    }
}

fn render_type_id(resolve: &Resolve, id: TypeId) -> String {
    let ty = &resolve.types[id];
    if let Some(name) = &ty.name {
        return name.clone();
    }

    match &ty.kind {
        TypeDefKind::List(inner) => format!("list<{}>", render_type(resolve, inner)),
        TypeDefKind::Option(inner) => format!("option<{}>", render_type(resolve, inner)),
        TypeDefKind::Result(result) => {
            let ok = result
                .ok
                .as_ref()
                .map(|ty| render_type(resolve, ty))
                .unwrap_or_else(|| "_".to_string());
            let err = result
                .err
                .as_ref()
                .map(|ty| render_type(resolve, ty))
                .unwrap_or_else(|| "_".to_string());
            format!("result<{ok}, {err}>")
        }
        TypeDefKind::Tuple(tuple) => {
            let items = tuple
                .types
                .iter()
                .map(|ty| render_type(resolve, ty))
                .collect::<Vec<_>>()
                .join(", ");
            format!("tuple<{items}>")
        }
        TypeDefKind::Handle(handle) => match handle {
            wit_parser::Handle::Own(id) => format!("own<{}>", render_type_id(resolve, *id)),
            wit_parser::Handle::Borrow(id) => format!("borrow<{}>", render_type_id(resolve, *id)),
        },
        other => other.as_str().to_string(),
    }
}

fn interface_name(resolve: &Resolve, interface: &Interface) -> String {
    match (interface.package, interface.name.as_deref()) {
        (Some(package_id), Some(name)) => resolve.packages[package_id].name.interface_id(name),
        (_, Some(name)) => name.to_string(),
        _ => "anonymous-interface".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_reference_includes_human_context() {
        let root = workspace_root();
        let mut resolve = Resolve::default();
        let (app_package, _) = resolve
            .push_dir(root.join("wit/krate/phase2"))
            .expect("parse the WIT");
        let world_id = resolve
            .select_world(&[app_package], Some("cli"))
            .expect("select cli world");

        let reference = render_reference(&resolve, world_id).expect("render reference");

        assert!(reference.contains("### Permissions"));
        assert!(reference.contains("### In Rust"));
        assert!(reference.contains("`net.connect:<host>:<port>`"));
        assert!(reference.contains("generated from the runtime manifest table"));
        assert!(reference.contains("let text = krate::fs::read_to_string"));
        assert!(reference.contains("Opens a host file through Krate"));
        assert!(reference.contains("Timeouts, oversized bodies, malformed responses"));
        assert!(reference.contains("> Milliseconds since Unix epoch."));
        // The page describes the Krate people have, not the first one.
        for outgrown in ["Phase 2", "future work", "not yet implemented"] {
            assert!(
                !reference.contains(outgrown),
                "the reference says {outgrown:?}"
            );
        }
    }
}
