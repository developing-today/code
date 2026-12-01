//! Split from `default_home.rs` for the production-line guard (#18189).

use super::*;

// =============================================================================
// D5 Polar Radial Graph Engine (`GET/POST /api/graph*`)
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct D5Object {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) author: String,
    #[serde(default)]
    pub(crate) created_claim: String,
    #[serde(default)]
    pub(crate) readable_by: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct D5Link {
    pub(crate) id: String,
    pub(crate) verb: String,
    pub(crate) source: String,
    pub(crate) target: String,
    pub(crate) author: String,
    #[serde(default)]
    pub(crate) created_claim: String,
    #[serde(default)]
    pub(crate) readable_by: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct D5Dataset {
    pub(crate) objects: Vec<D5Object>,
    pub(crate) links: Vec<D5Link>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct D5FrameRequest {
    pub(crate) viewer: Option<String>,
    pub(crate) focus: Option<String>,
    pub(crate) radius: Option<i64>,
    pub(crate) budget: Option<i64>,
    pub(crate) verbs: Option<Vec<String>>,
    pub(crate) authors: Option<Vec<String>>,
    pub(crate) since: Option<String>,
    pub(crate) until: Option<String>,
    pub(crate) within: Option<String>,
    pub(crate) dataset: Option<D5Dataset>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct D5IntentRequest {
    pub(crate) intent: String,
    #[serde(rename = "targetId")]
    pub(crate) target_id: String,
    pub(crate) frame: Value,
    pub(crate) dataset: Option<D5Dataset>,
}

pub(crate) fn default_d5_dataset() -> D5Dataset {
    let ab = Some(vec!["alice".to_owned(), "bob".to_owned()]);
    let abm = Some(vec![
        "alice".to_owned(),
        "bob".to_owned(),
        "mallory".to_owned(),
    ]);
    let a_only = Some(vec!["alice".to_owned()]);
    D5Dataset {
        objects: vec![
            D5Object {
                id: "obj-root".to_owned(),
                kind: "note".to_owned(),
                label: "Root Design Note".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-01T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-root-v2".to_owned(),
                kind: "note".to_owned(),
                label: "Root Design Note v2".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-02T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-hijack".to_owned(),
                kind: "note".to_owned(),
                label: "Unauthorized Supersede Attempt".to_owned(),
                author: "mallory".to_owned(),
                created_claim: "2026-11-03T10:00:00Z".to_owned(),
                readable_by: abm.clone(),
            },
            D5Object {
                id: "obj-reply-1".to_owned(),
                kind: "note".to_owned(),
                label: "Peer Review Comment".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-04T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-quote-1".to_owned(),
                kind: "note".to_owned(),
                label: "Spec Excerpt".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-05T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-embed-1".to_owned(),
                kind: "note".to_owned(),
                label: "Embedded Diagram".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-06T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-child-2".to_owned(),
                kind: "note".to_owned(),
                label: "Second-Hop Detail".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-07T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-container".to_owned(),
                kind: "folder".to_owned(),
                label: "Workspace Container".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-10-20T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-private".to_owned(),
                kind: "note".to_owned(),
                label: "Top Secret Private Note".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-08T10:00:00Z".to_owned(),
                readable_by: a_only.clone(),
            },
        ],
        links: vec![
            D5Link {
                id: "lnk-sup-valid".to_owned(),
                verb: "supersede".to_owned(),
                source: "obj-root-v2".to_owned(),
                target: "obj-root".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-02T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-sup-bad".to_owned(),
                verb: "supersede".to_owned(),
                source: "obj-hijack".to_owned(),
                target: "obj-root".to_owned(),
                author: "mallory".to_owned(),
                created_claim: "2026-11-03T10:01:00Z".to_owned(),
                readable_by: abm,
            },
            D5Link {
                id: "lnk-reply".to_owned(),
                verb: "reply".to_owned(),
                source: "obj-reply-1".to_owned(),
                target: "obj-root".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-04T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-quote".to_owned(),
                verb: "quote".to_owned(),
                source: "obj-root".to_owned(),
                target: "obj-quote-1".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-05T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-embed".to_owned(),
                verb: "embed".to_owned(),
                source: "obj-root".to_owned(),
                target: "obj-embed-1".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-06T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-mention-cross".to_owned(),
                verb: "mention".to_owned(),
                source: "obj-reply-1".to_owned(),
                target: "obj-quote-1".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-06T12:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-hop2".to_owned(),
                verb: "reply".to_owned(),
                source: "obj-child-2".to_owned(),
                target: "obj-reply-1".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-07T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-nest".to_owned(),
                verb: "nest".to_owned(),
                source: "obj-root".to_owned(),
                target: "obj-container".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-01T10:05:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-unknown-verb".to_owned(),
                verb: "teleport_future".to_owned(),
                source: "obj-reply-1".to_owned(),
                target: "obj-embed-1".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-07T11:00:00Z".to_owned(),
                readable_by: ab,
            },
            D5Link {
                id: "lnk-priv".to_owned(),
                verb: "mention".to_owned(),
                source: "obj-root".to_owned(),
                target: "obj-private".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-08T10:01:00Z".to_owned(),
                readable_by: a_only,
            },
        ],
    }
}

pub(crate) const fn d5_verb_rank(verb: &str) -> u8 {
    match verb.as_bytes() {
        b"reply" => 0,
        b"quote" => 1,
        b"embed" => 2,
        b"mention" => 3,
        b"attach" => 4,
        b"nest" => 5,
        b"endpoint" => 6,
        _ => 99,
    }
}

pub(crate) const fn d5_verb_style(verb: &str) -> &'static str {
    match verb.as_bytes() {
        b"reply" => "conversation",
        b"quote" => "pinned-reference",
        b"embed" => "transclusion",
        b"attach" => "carry",
        b"nest" => "containment",
        b"endpoint" => "link-endpoint",
        _ => "reference",
    }
}

pub(crate) fn is_readable_by(readers: Option<&[String]>, viewer: &str) -> bool {
    readers.is_none_or(|list| list.iter().any(|r| r == viewer))
}

#[derive(Clone)]
pub(crate) struct D5NormLink {
    pub(crate) id: String,
    pub(crate) verb: String,
    pub(crate) source: String,
    pub(crate) target: String,
    pub(crate) author: String,
    pub(crate) created_claim: String,
}

pub(crate) struct D5Incident {
    pub(crate) link: D5NormLink,
    pub(crate) other: String,
    pub(crate) direction: &'static str,
}

pub(crate) struct D5VisitInfo {
    pub(crate) hop: usize,
    pub(crate) parent: Option<String>,
    pub(crate) via: Option<(String, String, &'static str)>,
}

#[derive(Clone)]
pub(crate) struct D5OutNode {
    pub(crate) id: String,
    pub(crate) shows: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) author: String,
    pub(crate) created_claim: String,
    pub(crate) hop: usize,
    pub(crate) role: &'static str,
    pub(crate) dim: bool,
    pub(crate) ring: usize,
    pub(crate) angle: u32,
    pub(crate) parent: Option<String>,
    pub(crate) via: Option<(String, String, &'static str)>,
    pub(crate) badges: Vec<&'static str>,
    pub(crate) more: usize,
}

pub(crate) fn d5_count_leaves(
    id: &str,
    children: &BTreeMap<String, Vec<String>>,
    leaf_count: &mut BTreeMap<String, u128>,
) -> u128 {
    let Some(kids) = children.get(id) else {
        leaf_count.insert(id.to_owned(), 1);
        return 1;
    };
    if kids.is_empty() {
        leaf_count.insert(id.to_owned(), 1);
        return 1;
    }
    let mut sum = 0u128;
    for k in kids {
        sum = sum.saturating_add(d5_count_leaves(k, children, leaf_count));
    }
    leaf_count.insert(id.to_owned(), sum);
    sum
}

pub(crate) fn d5_assign_angles(
    parent_id: &str,
    start_num: u128,
    width_num: u128,
    denom: u128,
    children: &BTreeMap<String, Vec<String>>,
    leaf_count: &BTreeMap<String, u128>,
    angles: &mut BTreeMap<String, u32>,
) {
    let Some(kids) = children.get(parent_id) else {
        return;
    };
    if kids.is_empty() {
        return;
    }
    let total_leaves = leaf_count.get(parent_id).copied().unwrap_or(1).max(1);
    let mut cur_num = start_num.saturating_mul(total_leaves);
    let next_denom = denom.saturating_mul(total_leaves).max(1);
    for k in kids {
        let k_leaves = leaf_count.get(k).copied().unwrap_or(1).max(1);
        let k_width = width_num.saturating_mul(k_leaves);
        let mid_num = cur_num.saturating_mul(2).saturating_add(k_width);
        let mid_den = next_denom.saturating_mul(2).max(1);
        let ang_u128 = (mid_num.saturating_mul(65536) / mid_den) % 65536;
        let ang = u32::try_from(ang_u128).unwrap_or(0);
        angles.insert(k.clone(), ang);
        d5_assign_angles(k, cur_num, k_width, next_denom, children, leaf_count, angles);
        cur_num = cur_num.saturating_add(k_width);
    }
}

pub(crate) fn d5_describe_node(n: &D5OutNode) -> String {
    let mut s = format!("{} [{}]", n.label, n.kind);
    for b in &n.badges {
        let _ = write!(s, " ({b})");
    }
    if n.more > 0 {
        let _ = write!(s, " (+{} more)", n.more);
    }
    s
}

pub(crate) fn d5_walk_tree(
    id: &str,
    depth: usize,
    node_map: &BTreeMap<&str, &D5OutNode>,
    children: &BTreeMap<String, Vec<String>>,
    lines: &mut Vec<String>,
) {
    let Some(&n) = node_map.get(id) else {
        return;
    };
    if depth == 0 {
        lines.push(d5_describe_node(n));
    } else if let Some((_, ref verb, dir)) = n.via {
        let arrow = if dir == "in" { "<-" } else { "->" };
        lines.push(format!(
            "{}{arrow} {verb}: {}",
            "  ".repeat(depth),
            d5_describe_node(n)
        ));
    }
    if let Some(kids) = children.get(id) {
        let mut sorted_kids = kids.clone();
        sorted_kids.sort_by(|a, b| {
            let na = node_map.get(a.as_str());
            let nb = node_map.get(b.as_str());
            let aa = na.map_or(0, |x| x.angle);
            let ab = nb.map_or(0, |x| x.angle);
            aa.cmp(&ab).then_with(|| a.cmp(b))
        });
        for k in sorted_kids {
            d5_walk_tree(&k, depth + 1, node_map, children, lines);
        }
    }
}

pub(crate) fn compute_d5_frame(req: &D5FrameRequest, dataset: &D5Dataset) -> Value {
    let viewer = req.viewer.as_deref().unwrap_or("bob");
    let radius_i = req.radius.unwrap_or(2);
    let budget_i = req.budget.unwrap_or(200);
    if !(0..=4).contains(&radius_i) {
        return json!({ "ok": false, "error": "radius_out_of_range" });
    }
    if !(1..=2000).contains(&budget_i) {
        return json!({ "ok": false, "error": "budget_out_of_range" });
    }
    let radius = usize::try_from(radius_i).unwrap_or(2);
    let budget = usize::try_from(budget_i).unwrap_or(200);

    let requested_verbs: Vec<String> = req.verbs.clone().unwrap_or_else(|| {
        D5_DRAWN_VERBS
            .iter()
            .map(|v| (*v).to_owned())
            .collect()
    });
    for v in &requested_verbs {
        if !D5_DRAWN_VERBS.contains(&v.as_str()) {
            return json!({ "ok": false, "error": "verb_not_drawable" });
        }
    }
    let allowed_verbs: BTreeSet<&str> = requested_verbs.iter().map(String::as_str).collect();
    let authors_filter: Option<BTreeSet<&str>> = req
        .authors
        .as_ref()
        .map(|list| list.iter().map(String::as_str).collect());

    let mut readable_objs: BTreeMap<&str, &D5Object> = BTreeMap::new();
    for o in &dataset.objects {
        if is_readable_by(o.readable_by.as_deref(), viewer) {
            readable_objs.insert(&o.id, o);
        }
    }

    let mut valid_sup_parent: BTreeMap<&str, &str> = BTreeMap::new();
    let mut valid_sup_children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut ignored_supersedes: Vec<String> = Vec::new();
    let mut skipped_unknown_verbs: u64 = 0;
    let mut readable_links: Vec<&D5Link> = Vec::new();

    for l in &dataset.links {
        if !is_readable_by(l.readable_by.as_deref(), viewer) {
            continue;
        }
        let (Some(src), Some(tgt)) = (
            readable_objs.get(l.source.as_str()),
            readable_objs.get(l.target.as_str()),
        ) else {
            continue;
        };
        if l.verb == "supersede" {
            if src.author == tgt.author && l.author == tgt.author {
                valid_sup_parent.insert(&l.source, &l.target);
                valid_sup_children
                    .entry(&l.target)
                    .or_default()
                    .push(&l.source);
            } else {
                ignored_supersedes.push(l.id.clone());
            }
            continue;
        }
        if !D5_DRAWN_VERBS.contains(&l.verb.as_str()) && l.verb != "endpoint" {
            skipped_unknown_verbs += 1;
            continue;
        }
        readable_links.push(l);
    }
    ignored_supersedes.sort();

    let chain_root = |id: &str| -> String {
        let mut cur = id;
        let mut seen = BTreeSet::new();
        while let Some(&parent) = valid_sup_parent.get(cur) {
            if !seen.insert(cur) {
                break;
            }
            cur = parent;
        }
        cur.to_owned()
    };

    let mut root_members: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for &id in readable_objs.keys() {
        root_members.entry(chain_root(id)).or_default().push(id);
    }

    let mut root_shown: BTreeMap<String, (&D5Object, Vec<&'static str>)> = BTreeMap::new();
    for (root, members) in &root_members {
        let mut heads: Vec<&str> = members
            .iter()
            .copied()
            .filter(|m| valid_sup_children.get(m).is_none_or(Vec::is_empty))
            .collect();
        heads.sort_unstable();
        let shown_id = heads.first().copied().unwrap_or(root.as_str());
        let mut badges = Vec::new();
        if members.len() > 1 {
            badges.push("edited");
        }
        if heads.len() > 1 {
            badges.push("fork");
        }
        if let Some(&obj) = readable_objs.get(shown_id) {
            root_shown.insert(root.clone(), (obj, badges));
        }
    }

    // Strict existence-oracle-free focus check!
    let Some(focus_req) = req.focus.as_deref() else {
        return json!({ "ok": false, "error": "focus_unavailable" });
    };
    if !readable_objs.contains_key(focus_req) {
        return json!({ "ok": false, "error": "focus_unavailable" });
    }
    let focus_root = chain_root(focus_req);

    // Optional `within` containment filter
    let within_allowed: Option<BTreeSet<String>> = if let Some(within_id) = req.within.as_deref() {
        if !readable_objs.contains_key(within_id) {
            return json!({ "ok": false, "error": "within_unavailable" });
        }
        let within_root = chain_root(within_id);
        let mut set = BTreeSet::new();
        set.insert(within_root);
        let mut changed = true;
        while changed {
            changed = false;
            for l in &readable_links {
                if l.verb == "nest" {
                    let s = chain_root(&l.source);
                    let t = chain_root(&l.target);
                    if set.contains(&t) && set.insert(s) {
                        changed = true;
                    }
                }
            }
        }
        if !set.contains(&focus_root) {
            return json!({ "ok": false, "error": "focus_outside_within" });
        }
        Some(set)
    } else {
        None
    };

    let claims_untrusted = req.since.is_some() || req.until.is_some();
    let passes_node_filters = |root_id: &str| -> bool {
        if root_id == focus_root {
            return true;
        }
        if let Some(allowed) = &within_allowed
            && !allowed.contains(root_id)
        {
            return false;
        }
        let Some((shown, _)) = root_shown.get(root_id) else {
            return false;
        };
        if let Some(auths) = &authors_filter
            && !auths.contains(shown.author.as_str())
        {
            return false;
        }
        if let Some(since) = req.since.as_deref()
            && shown.created_claim.as_str() < since
        {
            return false;
        }
        if let Some(until) = req.until.as_deref()
            && shown.created_claim.as_str() >= until
        {
            return false;
        }
        true
    };

    let mut adj: BTreeMap<String, Vec<D5Incident>> = BTreeMap::new();
    for r in root_shown.keys() {
        adj.insert(r.clone(), Vec::new());
    }
    let mut canonical_links = Vec::new();
    for l in &readable_links {
        if !allowed_verbs.contains(l.verb.as_str()) {
            continue;
        }
        let s = chain_root(&l.source);
        let t = chain_root(&l.target);
        if s == t || !passes_node_filters(&s) || !passes_node_filters(&t) {
            continue;
        }
        let nl = D5NormLink {
            id: l.id.clone(),
            verb: l.verb.clone(),
            source: s.clone(),
            target: t.clone(),
            author: l.author.clone(),
            created_claim: l.created_claim.clone(),
        };
        canonical_links.push(nl.clone());
        adj.entry(s.clone()).or_default().push(D5Incident {
            link: nl.clone(),
            other: t.clone(),
            direction: "out",
        });
        adj.entry(t).or_default().push(D5Incident {
            link: nl,
            other: s,
            direction: "in",
        });
    }

    for list in adj.values_mut() {
        list.sort_by(|a, b| {
            d5_verb_rank(&a.link.verb)
                .cmp(&d5_verb_rank(&b.link.verb))
                .then_with(|| {
                    let da = u8::from(a.direction != "in");
                    let db = u8::from(b.direction != "in");
                    da.cmp(&db)
                })
                .then_with(|| a.link.created_claim.cmp(&b.link.created_claim))
                .then_with(|| a.other.cmp(&b.other))
                .then_with(|| a.link.id.cmp(&b.link.id))
        });
    }

    let mut visited: BTreeMap<String, D5VisitInfo> = BTreeMap::new();
    visited.insert(
        focus_root.clone(),
        D5VisitInfo {
            hop: 0,
            parent: None,
            via: None,
        },
    );
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    children.insert(focus_root.clone(), Vec::new());
    let mut queue = VecDeque::new();
    queue.push_back(focus_root.clone());
    let mut budget_cut = false;
    let mut radius_cut = false;
    let mut more_counts: BTreeMap<String, usize> = BTreeMap::new();

    while let Some(cur) = queue.pop_front() {
        let cur_hop = visited.get(&cur).map_or(0, |v| v.hop);
        if let Some(incs) = adj.get(&cur) {
            for inc in incs {
                if visited.contains_key(&inc.other) {
                    continue;
                }
                if cur_hop >= radius {
                    radius_cut = true;
                    *more_counts.entry(cur.clone()).or_insert(0) += 1;
                    continue;
                }
                if visited.len() >= budget {
                    budget_cut = true;
                    *more_counts.entry(cur.clone()).or_insert(0) += 1;
                    continue;
                }
                visited.insert(
                    inc.other.clone(),
                    D5VisitInfo {
                        hop: cur_hop + 1,
                        parent: Some(cur.clone()),
                        via: Some((inc.link.id.clone(), inc.link.verb.clone(), inc.direction)),
                    },
                );
                children.entry(cur.clone()).or_default().push(inc.other.clone());
                children.entry(inc.other.clone()).or_default();
                queue.push_back(inc.other.clone());
            }
        }
    }

    let mut leaf_count = BTreeMap::new();
    d5_count_leaves(&focus_root, &children, &mut leaf_count);
    let mut angles = BTreeMap::new();
    angles.insert(focus_root.clone(), 0);
    d5_assign_angles(&focus_root, 0, 1, 1, &children, &leaf_count, &mut angles);

    let mut nodes: Vec<D5OutNode> = Vec::with_capacity(visited.len());
    for (id, info) in &visited {
        let Some((shown, badges)) = root_shown.get(id) else {
            continue;
        };
        let role = match info.hop {
            0 => "focus",
            1 => "neighbour",
            _ => "context",
        };
        nodes.push(D5OutNode {
            id: id.clone(),
            shows: shown.id.clone(),
            kind: shown.kind.clone(),
            label: truncate_ellipsis(&shown.label, 60),
            author: shown.author.clone(),
            created_claim: shown.created_claim.clone(),
            hop: info.hop,
            role,
            dim: info.hop > 1,
            ring: info.hop,
            angle: angles.get(id).copied().unwrap_or(0),
            parent: info.parent.clone(),
            via: info.via.clone(),
            badges: badges.clone(),
            more: more_counts.get(id).copied().unwrap_or(0),
        });
    }
    nodes.sort_by(|a, b| {
        a.ring
            .cmp(&b.ring)
            .then_with(|| a.angle.cmp(&b.angle))
            .then_with(|| a.id.cmp(&b.id))
    });

    let node_map: BTreeMap<&str, &D5OutNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let tree_link_ids: BTreeSet<&str> = nodes
        .iter()
        .filter_map(|n| n.via.as_ref().map(|(id, _, _)| id.as_str()))
        .collect();

    let mut edges: Vec<(&D5NormLink, bool)> = canonical_links
        .iter()
        .filter_map(|l| {
            let src = node_map.get(l.source.as_str())?;
            let tgt = node_map.get(l.target.as_str())?;
            Some((l, src.hop.max(tgt.hop) > 1))
        })
        .collect();
    edges.sort_by(|a, b| a.0.id.cmp(&b.0.id));

    let mut tree_lines = Vec::new();
    d5_walk_tree(&focus_root, 0, &node_map, &children, &mut tree_lines);
    let non_tree_edges: Vec<&D5NormLink> = edges
        .iter()
        .filter(|(e, _)| !tree_link_ids.contains(e.id.as_str()))
        .map(|(e, _)| *e)
        .collect();
    if !non_tree_edges.is_empty() {
        tree_lines.push("also linked:".to_owned());
        for e in non_tree_edges {
            if let (Some(sn), Some(tn)) = (
                node_map.get(e.source.as_str()),
                node_map.get(e.target.as_str()),
            ) {
                tree_lines.push(format!("  {} -{}-> {}", sn.label, e.verb, tn.label));
            }
        }
    }
    if budget_cut {
        tree_lines.push("(node budget reached)".to_owned());
    }

    let nodes_json: Vec<Value> = nodes
        .iter()
        .map(|n| {
            let via_val = n.via.as_ref().map(|(link, verb, direction)| {
                json!({ "link": link, "verb": verb, "direction": direction })
            });
            json!({
                "id": n.id,
                "shows": n.shows,
                "kind": n.kind,
                "label": n.label,
                "author": n.author,
                "created_claim": n.created_claim,
                "hop": n.hop,
                "role": n.role,
                "dim": n.dim,
                "ring": n.ring,
                "angle": n.angle,
                "parent": n.parent,
                "via": via_val,
                "badges": n.badges,
                "more": n.more
            })
        })
        .collect();

    let edges_json: Vec<Value> = edges
        .iter()
        .map(|(e, dim)| {
            json!({
                "id": e.id,
                "verb": e.verb,
                "style": d5_verb_style(&e.verb),
                "source": e.source,
                "target": e.target,
                "author": e.author,
                "dim": dim
            })
        })
        .collect();

    json!({
        "ok": true,
        "viewer": viewer,
        "query": {
            "focus": focus_req,
            "radius": radius,
            "budget": budget,
            "verbs": requested_verbs,
            "since": req.since,
            "until": req.until,
            "within": req.within
        },
        "focus": focus_root,
        "nodes": nodes_json,
        "edges": edges_json,
        "cuts": { "budget": budget_cut, "radius": radius_cut },
        "claims_untrusted": claims_untrusted,
        "skipped_unknown_verbs": skipped_unknown_verbs,
        "ignored_supersedes": ignored_supersedes,
        "treeFloor": tree_lines.join("\n")
    })
}

pub(crate) async fn api_graph_get(Query(req): Query<D5FrameRequest>) -> impl IntoResponse {
    let mut effective = req;
    if effective.focus.is_none() {
        effective.focus = Some("obj-root".to_owned());
    }
    let frame = compute_d5_frame(&effective, &default_d5_dataset());
    let status = if frame.get("ok").and_then(Value::as_bool) == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(frame))
}

pub(crate) async fn api_graph_frame_post(Json(req): Json<D5FrameRequest>) -> impl IntoResponse {
    let default_ds = default_d5_dataset();
    let ds = req.dataset.as_ref().unwrap_or(&default_ds);
    let frame = compute_d5_frame(&req, ds);
    let status = if frame.get("ok").and_then(Value::as_bool) == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(frame))
}

pub(crate) async fn api_graph_intent(Json(req): Json<D5IntentRequest>) -> impl IntoResponse {
    let default_ds = default_d5_dataset();
    let ds = req.dataset.as_ref().unwrap_or(&default_ds);
    let nodes = req
        .frame
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let edges = req
        .frame
        .get("edges")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let find_node = |id: &str| {
        nodes
            .iter()
            .find(|n| n.get("id").and_then(Value::as_str) == Some(id))
    };
    let find_edge = |id: &str| {
        edges
            .iter()
            .find(|e| e.get("id").and_then(Value::as_str) == Some(id))
    };

    let res = match req.intent.as_str() {
        "identify" => {
            if let Some(n) = find_node(&req.target_id) {
                json!({
                    "ok": true,
                    "intent": "identify",
                    "frame_changes": false,
                    "claim_untrusted": true,
                    "node": {
                        "id": n.get("id"),
                        "shows": n.get("shows"),
                        "label": n.get("label"),
                        "author": n.get("author"),
                        "created_claim": n.get("created_claim")
                    }
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        "identify-link" => {
            if let Some(e) = find_edge(&req.target_id) {
                json!({
                    "ok": true,
                    "intent": "identify-link",
                    "frame_changes": false,
                    "edge": {
                        "id": e.get("id"),
                        "verb": e.get("verb"),
                        "style": e.get("style"),
                        "source": e.get("source"),
                        "target": e.get("target"),
                        "author": e.get("author")
                    }
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        "open" => {
            if let Some(n) = find_node(&req.target_id) {
                let is_edited = n
                    .get("badges")
                    .and_then(Value::as_array)
                    .is_some_and(|b| b.iter().any(|x| x.as_str() == Some("edited")));
                json!({
                    "ok": true,
                    "intent": "open",
                    "frame_changes": false,
                    "uri_shape": if is_edited { "head" } else { "obj" },
                    "target": if is_edited { n.get("id") } else { n.get("shows") }
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        "inspect-link" => {
            if let Some(e) = find_edge(&req.target_id) {
                json!({
                    "ok": true,
                    "intent": "inspect-link",
                    "frame_changes": false,
                    "uri_shape": "obj",
                    "target": e.get("id")
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        "focus" => {
            if let Some(n) = find_node(&req.target_id) {
                let new_focus = n
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or(&req.target_id)
                    .to_owned();
                let q = req.frame.get("query");
                let next_req = D5FrameRequest {
                    viewer: req
                        .frame
                        .get("viewer")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    focus: Some(new_focus),
                    radius: q.and_then(|v| v.get("radius")).and_then(Value::as_i64),
                    budget: q.and_then(|v| v.get("budget")).and_then(Value::as_i64),
                    verbs: q
                        .and_then(|v| v.get("verbs"))
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(str::to_owned))
                                .collect()
                        }),
                    authors: None,
                    since: q
                        .and_then(|v| v.get("since"))
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    until: q
                        .and_then(|v| v.get("until"))
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    within: q
                        .and_then(|v| v.get("within"))
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    dataset: None,
                };
                let next_frame = compute_d5_frame(&next_req, ds);
                json!({
                    "ok": true,
                    "intent": "focus",
                    "frame_changes": true,
                    "frame": next_frame
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        _ => json!({ "ok": false, "error": "unknown_intent" }),
    };

    let status = if res.get("ok").and_then(Value::as_bool) == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(res))
}
