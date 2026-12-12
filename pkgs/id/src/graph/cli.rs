//! Thin CLI adapter over the graph library.
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use id_cli::cli::graph::{GraphArgs, GraphCommand, ShareArgs};
use id_core::json_unique::parse_json_without_duplicate_keys;
use id_core::portable_graph::{MAX_HEADER, file, inventory, link, property};

use super::{GraphStore, pack, plan, syntax};

fn input(source: impl Read) -> Result<Value> {
    let mut buf = Vec::new();
    source.take((MAX_HEADER + 1) as u64).read_to_end(&mut buf)?;
    ensure!(buf.len() <= MAX_HEADER, "graph input exceeds 8 MiB");
    Ok(parse_json_without_duplicate_keys(std::str::from_utf8(
        &buf,
    )?)?)
}

fn request(path: &Path) -> Result<Value> {
    ensure!(path.is_file(), "expected a regular request file");
    input(File::open(path)?)
}

fn share(store: &GraphStore, args: ShareArgs) -> Result<Value> {
    let mut roots = args.root;
    if let Some(pattern) = args.pattern {
        let statement = syntax::parse(&pattern)?;
        let rows = store.query(&statement)?;
        for row in rows.as_array().context("expected query rows")? {
            for id in row.as_object().context("expected ID bindings")?.values() {
                roots.push(id.as_str().context("expected ID")?.to_owned());
            }
        }
        ensure!(!roots.is_empty(), "no paths matched, nothing to share");
    }
    let mut objects = store.select(&roots, args.aliases, args.properties, &args.key)?;
    let pin = pack::pin(&objects)?;
    if let Some(expected) = args.expect_pin {
        ensure!(pin == expected, "selection changed since preview");
    }
    if let Some(path) = args.requested {
        objects = pack::requested(&objects, &request(&path)?)?;
    }
    let sizes = inventory(&objects)?;
    let bytes: u64 = sizes.values().sum();
    let mut report = json!({
        "pin":pin, "descriptors":objects.len(), "unique_hashes":sizes.len(),
        "source_bytes":bytes, "included_bytes":if args.full {bytes} else {0}
    });
    if let Some(path) = args.pack {
        store.pack(&path, &objects, args.full)?;
    } else {
        report["objects"] = serde_json::to_value(objects)?;
    }
    Ok(report)
}

/// Run the pure evaluation route before any native host initialization.
pub fn run_eval(args: &GraphArgs) -> Result<()> {
    ensure!(
        matches!(args.command, GraphCommand::Eval) && args.store.is_none(),
        "eval takes an explicit snapshot, omit --store"
    );
    let result = plan::evaluate(&input(io::stdin().lock())?)?;
    println!("{result}");
    Ok(())
}

/// Run one native graph operation.
pub fn run(args: GraphArgs) -> Result<()> {
    use GraphCommand as Cmd;
    if matches!(args.command, Cmd::Eval) {
        return run_eval(&args);
    }
    let root = args
        .store
        .context("choose a private collection with id graph --store PATH")?;
    let mut store = GraphStore::open(&root, args.inline)?;
    match args.command {
        Cmd::Eval => anyhow::bail!("eval cannot use storage"),
        Cmd::Apply => {
            let raw = input(io::stdin().lock())?;
            ensure!(raw.is_object(), "expected a graph proposal");
            let ids = store.apply(&serde_json::from_value(raw)?)?;
            println!("{}", json!({"ids":ids}));
        }
        Cmd::Snapshot => println!("{}", json!({"objects":store.snapshot()?})),
        Cmd::Show { id } => println!("{}", store.show(&id)?),
        Cmd::Add {
            path,
            label,
            source,
            format,
        } => {
            let name = label
                .as_deref()
                .or_else(|| path.file_name()?.to_str())
                .context("expected a label")?;
            println!("{}", store.add(&path, name, &source, &format)?);
        }
        Cmd::Ref {
            hash,
            label,
            size,
            source,
            format,
        } => {
            println!(
                "{}",
                store.insert(file(&hash, size, &label, &source, &format)?)?
            );
        }
        Cmd::Hydrate { hash, path } => {
            store.hydrate(&hash, &path)?;
            println!("{hash}");
        }
        Cmd::Get { id, path } => store.export(&id, &path)?,
        Cmd::Link {
            from,
            relation,
            to,
            note,
            undirected,
        } => {
            println!(
                "{}",
                store.insert(link(&from, &relation, &to, &note, undirected)?)?
            );
        }
        Cmd::Property {
            subject,
            key,
            value,
        } => {
            let value = parse_json_without_duplicate_keys(&value)?;
            println!("{}", store.insert(property(&subject, &key, value)?)?);
        }
        Cmd::Match { pattern } => println!("{}", store.query(&syntax::parse(&pattern)?)?),
        Cmd::Query => println!("{}", store.query(&input(io::stdin().lock())?)?),
        Cmd::Share(options) => println!("{}", share(&store, options)?),
        Cmd::Missing { pack: path } => {
            let objects = pack::read_reference(&path)?;
            println!("{}", pack::request(&objects, &store.missing(&objects)?)?);
        }
        Cmd::Unpack {
            path,
            expect_pin,
            requested,
        } => {
            let saved = requested.as_deref().map(request).transpose()?;
            let expected = saved
                .as_ref()
                .map(pack::reply_pin)
                .transpose()?
                .or(expect_pin.as_deref());
            println!("{}", store.unpack(&path, expected, saved.is_some())?);
        }
    }
    Ok(())
}
