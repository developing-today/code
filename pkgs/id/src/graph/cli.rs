//! Thin CLI adapter over the graph library.
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use id_cli::cli::graph::{GraphArgs, GraphCommand, Selection, ShareArgs};
use id_core::json_unique::parse_json_without_duplicate_keys;
use id_core::portable_graph::{MAX_HEADER, file, inventory, link, property};

use super::{GraphStore, Objects, pack, peer, plan, syntax};

fn input(source: impl Read) -> Result<Value> {
    let mut buf = Vec::new();
    source.take((MAX_HEADER + 1) as u64).read_to_end(&mut buf)?;
    ensure!(buf.len() <= MAX_HEADER, "graph input exceeds 8 MiB");
    Ok(parse_json_without_duplicate_keys(std::str::from_utf8(
        &buf,
    )?)?)
}

pub(super) fn request(path: &Path) -> Result<Value> {
    ensure!(path.is_file(), "expected a regular request file");
    input(File::open(path)?)
}

fn select(store: &GraphStore, args: Selection) -> Result<(Objects, String)> {
    let mut roots = args.root;
    if let Some(owner) = args.owner {
        ensure!(
            args.name.is_some() || args.prefix.is_some(),
            "choose --name or --prefix for this owner"
        );
        ensure!(
            roots.is_empty()
                && args.pattern.is_none()
                && !args.aliases
                && !args.properties
                && args.key.is_empty(),
            "namespace sharing includes only signed heads and their dependencies"
        );
        let heads = store.names(
            &owner,
            args.name.as_deref(),
            args.prefix.as_deref(),
            args.since,
            args.before,
        )?;
        ensure!(!heads.is_empty(), "no matching signed heads");
        roots.extend(heads.into_iter().map(|b| b.id));
    }
    if let Some(pattern) = args.pattern {
        let statement = syntax::parse(&pattern)?;
        ensure!(
            statement.get("view").is_none() && statement.get("scan").is_none(),
            "sharing requires a link pattern returning only descriptor IDs"
        );
        let rows = store.query(&statement)?;
        for row in rows.as_array().context("expected query rows")? {
            for id in row.as_object().context("expected ID bindings")?.values() {
                roots.push(id.as_str().context("expected ID")?.to_owned());
            }
        }
        ensure!(!roots.is_empty(), "no paths matched, nothing to share");
    }
    let objects = store.select(&roots, args.aliases, args.properties, &args.key)?;
    let pin = pack::pin(&objects)?;
    if let Some(expected) = args.expect_pin {
        ensure!(pin == expected, "selection changed since preview");
    }
    Ok((objects, pin))
}

fn share(store: &GraphStore, args: ShareArgs) -> Result<Value> {
    let (mut objects, pin) = select(store, args.selection)?;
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

/// Dispatch identity and peer operations on ID's runtime. Ordinary commands
/// keep the synchronous host interface and pure evaluation stays I/O free.
pub async fn dispatch(args: GraphArgs) -> Result<()> {
    use GraphCommand as Cmd;
    if let Cmd::DocumentMerge(opts) = args.command {
        let root = args
            .store
            .context("choose a private collection with id graph --store PATH")?;
        let report = super::document::merge::run(&root, &opts).await?;
        println!("{report}");
        return Ok(());
    }
    if !matches!(
        args.command,
        Cmd::Bind { .. }
            | Cmd::Fork(_)
            | Cmd::Offer(_)
            | Cmd::Fetch(_)
            | Cmd::Federate(_)
            | Cmd::QueryHost(_)
    ) {
        return run(args);
    }
    let root = args
        .store
        .context("choose a private collection with id graph --store PATH")?;
    let mut store = GraphStore::open(&root, args.inline)?;
    let report = match args.command {
        Cmd::Fork(opts) => super::fork::run(&mut store, opts).await?,
        Cmd::Federate(opts) => {
            let query = match &opts.pattern {
                Some(pattern) => syntax::parse(pattern)?,
                None => input(io::stdin().lock())?,
            };
            super::federation::run(&mut store, &query, &opts).await?
        }
        Cmd::QueryHost(opts) => super::federation::host(&store, &opts).await?,
        Cmd::Bind {
            path,
            target,
            replace,
        } => {
            let key = id_store::store::load_or_create_keypair(id_core::KEY_FILE).await?;
            let secret = zeroize::Zeroizing::new(key.to_bytes());
            let signer = ed25519_dalek::SigningKey::from_bytes(&secret);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs();
            serde_json::to_value(store.bind_name(
                &signer,
                &path,
                &target,
                &replace,
                i64::try_from(now)?,
            )?)?
        }
        Cmd::Offer(options) => {
            let (objects, pin) = select(&store, options.selection)?;
            let auth = peer::Access {
                peer: options.peer,
                group: options.group,
                events: options.events,
            };
            peer::offer(
                &store,
                objects,
                &pin,
                &auth,
                &options.ticket,
                &options.transfer,
            )
            .await?
        }
        Cmd::Fetch(options) => {
            let ticket = request(&options.ticket)?;
            peer::fetch(&mut store, &ticket, &options).await?
        }
        _ => anyhow::bail!("unexpected graph operation"),
    };
    println!("{report}");
    Ok(())
}

/// Run one native graph operation.
pub fn run(args: GraphArgs) -> Result<()> {
    use GraphCommand as Cmd;
    if matches!(args.command, Cmd::Eval) {
        return run_eval(&args);
    }
    if let Cmd::QueryIr(opts) = args.command {
        return id_cli::commands::graph_query::cmd_graph_query(&opts);
    }
    // The journal store is named by each action's own path, not by
    // `--store`, so it never opens a graph collection.
    if let Cmd::Journal { action } = args.command {
        return id_cli::commands::graph_journal::cmd_graph_journal(&action);
    }
    let root = args
        .store
        .context("choose a private collection with id graph --store PATH")?;
    if let Cmd::DocumentHistory {
        doc,
        note_owner,
        editor_build,
        authority,
    } = args.command
    {
        let report = super::document::history(&root, &doc, &note_owner, &editor_build, &authority)?;
        println!("{report}");
        return Ok(());
    }
    if let Cmd::DocumentFork {
        doc,
        left,
        right,
        note_owner,
        editor_build,
        authority,
    } = args.command
    {
        let path = super::document::fork(
            &root,
            &doc,
            [&left, &right],
            &note_owner,
            &editor_build,
            &authority,
        )?;
        let mut out = io::stdout().lock();
        serde_json::to_writer(&mut out, &path)?;
        return Ok(());
    }
    let mut store = GraphStore::open(&root, args.inline)?;
    match args.command {
        Cmd::Eval => anyhow::bail!("eval cannot use storage"),
        Cmd::DocumentHistory { .. } | Cmd::DocumentFork { .. } | Cmd::DocumentMerge(_) => {
            anyhow::bail!("document review uses the private log")
        }
        Cmd::QueryIr(_) => anyhow::bail!("query-ir is dispatched before opening GraphStore"),
        Cmd::Journal { .. } => anyhow::bail!("journal is dispatched before opening GraphStore"),
        Cmd::Apply => {
            let raw = input(io::stdin().lock())?;
            ensure!(raw.is_object(), "expected a graph proposal");
            let ids = store.apply(&serde_json::from_value(raw)?)?;
            println!("{}", json!({"ids":ids}));
        }
        Cmd::Resolve { path, owner } => println!("{}", store.resolve(&path, &owner)?),
        Cmd::Names(a) => println!(
            "{}",
            if let Some(limit) = a.limit {
                store.names_page(
                    &a.owner,
                    a.prefix.as_deref(),
                    a.since,
                    a.before,
                    a.after.as_deref(),
                    limit,
                )?
            } else {
                serde_json::to_value(store.names(
                    &a.owner,
                    a.name.as_deref(),
                    a.prefix.as_deref(),
                    a.since,
                    a.before,
                )?)?
            }
        ),
        Cmd::Bind { .. }
        | Cmd::Fork(_)
        | Cmd::Offer(_)
        | Cmd::Fetch(_)
        | Cmd::Federate(_)
        | Cmd::QueryHost(_) => {
            anyhow::bail!("use graph::dispatch for identity and peer commands")
        }
        Cmd::Snapshot => println!("{}", json!({"objects":store.snapshot()?})),
        Cmd::Show { id } => println!("{}", store.show(&id)?),
        Cmd::Node { namespace, name } => {
            let ids = store.apply(&plan::Plan {
                operations: vec![plan::Operation::Node { namespace, name }],
            })?;
            println!("{}", ids.first().context("missing node result")?);
        }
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
            println!("{}", store.insert(property(&subject, &key, &value)?)?);
        }
        Cmd::Path {
            from,
            to,
            relations,
            direction,
            max_hops,
            also,
        } => {
            let request = super::PathQuery {
                from,
                to,
                relations,
                direction,
                max_hops,
            };
            request.validate()?;
            println!(
                "{}",
                with_stores(&store, also, |stores| GraphStore::path_union(
                    stores, &request
                ))?
            );
        }
        Cmd::Match { pattern, also } => {
            println!("{}", combined(&store, &syntax::parse(&pattern)?, also)?)
        }
        Cmd::Query { also } => println!("{}", combined(&store, &input(io::stdin().lock())?, also)?),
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

fn combined(store: &GraphStore, query: &Value, also: Vec<std::path::PathBuf>) -> Result<Value> {
    with_stores(store, also, |stores| GraphStore::query_union(stores, query))
}

fn with_stores(
    store: &GraphStore,
    also: Vec<std::path::PathBuf>,
    read: impl FnOnce(&[&GraphStore]) -> Result<Value>,
) -> Result<Value> {
    ensure!(also.len() <= 7, "expected at most seven additional stores");
    let other = also
        .iter()
        .map(|p| GraphStore::open_read_only(p))
        .collect::<Result<Vec<_>>>()?;
    let all = std::iter::once(store)
        .chain(other.iter())
        .collect::<Vec<_>>();
    read(&all)
}
