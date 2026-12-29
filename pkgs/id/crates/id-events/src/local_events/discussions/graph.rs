//! A read-only projection of the verified p2panda chat history into portable
//! graph descriptors. An id-willow/v1 Area selects a narrower topic. It does
//! not establish membership or change what range sync sends to peers.

use id_core::cap_area::{Area, TimeRange};
use id_core::hex::hex_encode;
use id_core::portable_graph::{self as graph, Objects};
use p2panda_core::Hash;
use serde_json::{Value, json};

use super::{DiscussionError, DiscussionPost, LocalEvents, category_ok, discussion_target};

const ROOT: &str = "discussions";
const UNTAGGED: &str = "_untagged";

impl DiscussionPost {
    /// Select a group, one normalized target, or a category below that target.
    /// A canonical Area received from a peer may further narrow any selector.
    /// Time bounds are refused until events have a trustworthy clock.
    pub fn graph_area(
        group: Hash,
        target: Option<&str>,
        category: Option<&str>,
        within: Option<&Area>,
    ) -> Result<Area, DiscussionError> {
        let mut area = Area::whole_namespace(group.to_hex());
        area.path_prefix.push(ROOT.into());
        if let Some(raw) = target {
            area.path_prefix
                .push(graph::cid(discussion_target(raw)?.as_bytes()));
        }
        if let Some(slug) = category {
            if target.is_none() || !category_ok(slug) {
                return Err(DiscussionError::Invalid("category (requires a target)"));
            }
            area.path_prefix.push(slug.into());
        }
        if let Some(filter) = within {
            validate_area(group, filter)?;
            area = area
                .intersect(filter)
                .ok_or(DiscussionError::Invalid("area"))?;
        }
        Ok(area)
    }
}

fn validate_area(group: Hash, area: &Area) -> Result<(), DiscussionError> {
    let path = &area.path_prefix;
    if area.namespace != group.to_hex()
        || area.time != TimeRange::all()
        || path.first().map(String::as_str) != Some(ROOT)
        || path.len() > 3
        || path.get(1).is_some_and(|id| graph::digest(id).is_err())
        || path
            .get(2)
            .is_some_and(|s| s != UNTAGGED && !category_ok(s))
    {
        return Err(DiscussionError::Invalid("area"));
    }
    Ok(())
}

impl LocalEvents {
    /// Produce a bounded graph page from this node's authorized discussion
    /// history. The cursor is the oldest included event when more remain.
    /// Only the immutable event ID of an out-of-scope citation appears.
    pub fn discussion_graph(
        &self,
        group: Hash,
        area: &Area,
        before: Option<Hash>,
        limit: usize,
        include_text: bool,
    ) -> Result<(Objects, Option<Hash>), DiscussionError> {
        validate_area(group, area)?;
        if !(1..=200).contains(&limit) {
            return Err(DiscussionError::Invalid("limit"));
        }
        select(
            group,
            &self.discussions(group)?,
            area,
            before,
            limit,
            include_text,
        )
    }
}

fn select(
    group: Hash,
    posts: &[DiscussionPost],
    area: &Area,
    before: Option<Hash>,
    limit: usize,
    include_text: bool,
) -> Result<(Objects, Option<Hash>), DiscussionError> {
    let mut pending = before;
    let mut objects = Objects::new();
    let mut count = 0;
    let mut oldest = None;
    for post in posts.iter().rev() {
        let topic = graph::cid(post.draft.target.as_bytes());
        let mut point = Area::whole_namespace(group.to_hex());
        point.path_prefix = vec![
            ROOT.to_owned(),
            topic.clone(),
            post.draft
                .category
                .as_deref()
                .unwrap_or(UNTAGGED)
                .to_owned(),
        ];
        if !area.contains(&point) {
            continue;
        }
        if let Some(cursor) = pending {
            if cursor == post.id {
                pending = None;
            }
            continue;
        }
        if count == limit {
            return Ok((objects, oldest));
        }
        append(&mut objects, group, post, &topic, include_text)?;
        oldest = Some(post.id);
        count += 1;
    }
    if pending.is_some() {
        return Err(DiscussionError::Reference);
    }
    Ok((objects, None))
}

// Each file descriptor describes the exact UTF-8 locator, never absent
// image bytes or a fabricated size. The typed label separates, for example,
// a URL somebody discusses from an event whose locator is that same URL.
fn add(objects: &mut Objects, obj: Value) -> anyhow::Result<String> {
    let id = graph::validate(&obj)?;
    objects.insert(id.clone(), obj);
    Ok(id)
}

fn node(
    objects: &mut Objects,
    kind: &str,
    locator: &str,
    key: &str,
    value: &str,
) -> anyhow::Result<String> {
    let file = graph::file(
        &graph::cid(locator.as_bytes()),
        u64::try_from(locator.len())?,
        kind,
        &[],
        "text",
    )?;
    let id = add(objects, file)?;
    add(objects, graph::property(&id, key, &json!(value))?)?;
    Ok(id)
}

fn event(objects: &mut Objects, group: Hash, id: Hash) -> anyhow::Result<String> {
    node(
        objects,
        "message",
        &format!("id:discussion/{group}/{id}"),
        "event",
        &id.to_hex(),
    )
}

fn append(
    objects: &mut Objects,
    group: Hash,
    post: &DiscussionPost,
    topic: &str,
    include_text: bool,
) -> anyhow::Result<()> {
    let draft = &post.draft;
    let message = event(objects, group, post.id)?;
    let target = node(objects, "target", &draft.target, "target", &draft.target)?;
    let key = hex_encode(&post.author);
    let signer = node(objects, "author", &key, "author", &key)?;
    add(
        objects,
        graph::link(&message, "discusses", &target, "", false)?,
    )?;
    add(
        objects,
        graph::link(&message, "authoredBy", &signer, "", false)?,
    )?;
    add(
        objects,
        graph::property(&message, "group", &json!(group.to_hex()))?,
    )?;
    add(objects, graph::property(&message, "topic", &json!(topic))?)?;
    if let Some(category) = &draft.category {
        add(
            objects,
            graph::property(&message, "category", &json!(category))?,
        )?;
    }
    if include_text {
        add(
            objects,
            graph::property(&message, "text", &json!(draft.text))?,
        )?;
    }
    for (relation, cited) in [("replyTo", draft.reply_to), ("quotes", draft.quote)] {
        if let Some(id) = cited {
            let reference = event(objects, group, id)?;
            add(
                objects,
                graph::link(&message, relation, &reference, "", false)?,
            )?;
        }
    }
    if let Some(image) = &draft.image {
        let reference = node(objects, "image", image, "content", image)?;
        add(
            objects,
            graph::link(&message, "embeds", &reference, "", false)?,
        )?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::local_events::DiscussionDraft;
    use id_core::portable_graph::{query, syntax};
    use p2panda_core::SigningKey;

    fn draft(target: &str, text: &str) -> DiscussionDraft {
        DiscussionDraft {
            target: target.into(),
            text: text.into(),
            category: Some("photos".into()),
            image: None,
            reply_to: None,
            quote: None,
        }
    }

    #[test]
    fn test_discussion_graph_authorized_areas_and_cursors() {
        // Oracle: only the scoped event has a body, target and signer.
        // A referenced event outside the selected page is an ID-only stub.
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let c = tempfile::tempdir().unwrap();
        let (mut node, _other, group) = LocalEvents::discussion_pair(a.path(), b.path());
        let source = node
            .send_discussion(group, draft("https://other.example/", "omitted source"))
            .unwrap();
        let mut first = draft("id:app/forum", "selected message");
        first.quote = Some(source.id);
        first.image = Some(graph::cid(b"photo"));
        let selected = node.send_discussion(group, first).unwrap();
        let mut reply = draft("id:app/forum", "follow up");
        reply.reply_to = Some(selected.id);
        let latest = node.send_discussion(group, reply).unwrap();
        let mut outside = draft("id:app/forum", "omitted category");
        outside.category = Some("other".into());
        node.send_discussion(group, outside).unwrap();

        let area =
            DiscussionPost::graph_area(group, Some("id:app/forum"), Some("photos"), None).unwrap();
        let copy = Area::from_canonical_bytes(&area.to_canonical_bytes().unwrap()).unwrap();
        assert_eq!(
            DiscussionPost::graph_area(group, None, None, Some(&copy)).unwrap(),
            area
        );
        let outsider = LocalEvents::open(c.path(), SigningKey::from_bytes(&[73; 32])).unwrap();
        assert!(matches!(
            outsider.discussion_graph(group, &area, None, 10, true),
            Err(DiscussionError::Forbidden)
        ));
        assert!(
            node.discussion_graph(group, &area, Some(source.id), 10, false)
                .is_err()
        );
        let (newer, before) = node.discussion_graph(group, &area, None, 1, false).unwrap();
        assert_eq!(before, Some(latest.id));
        let metadata = serde_json::to_string(&newer).unwrap();
        assert!(!metadata.contains("follow up"));
        assert!(!metadata.contains("selected message"));
        assert!(metadata.contains("replyTo"));
        let (older, before) = node
            .discussion_graph(group, &area, before, 1, true)
            .unwrap();
        assert_eq!(before, None);
        let serialized = serde_json::to_string(&older).unwrap();
        assert!(serialized.contains("selected message"));
        assert!(serialized.contains(&source.id.to_hex()));
        for excluded in [
            "omitted source",
            "omitted category",
            "other.example",
            "follow up",
        ] {
            assert!(!serialized.contains(excluded));
        }
        // Oracle: query the exact signed event IDs and raw image reference.
        let request =
            syntax::parse("MATCH (q)-[e:quotes]->(p) RETURN q.event AS post, p.event AS source")
                .unwrap();
        assert_eq!(
            query::query(&older, &request).unwrap(),
            json!([{"post":selected.id.to_hex(), "source":source.id.to_hex()}])
        );
        let image = syntax::parse(
            "MATCH (m)-[e:embeds]->(i) WHERE m.category='photos' RETURN i.content AS image",
        )
        .unwrap();
        assert_eq!(
            query::query(&older, &image).unwrap(),
            json!([{"image":graph::cid(b"photo")}])
        );
        assert!(
            graph::reference_pack(&older)
                .unwrap()
                .starts_with(graph::MAGIC_V2)
        );
    }

    #[test]
    fn test_discussion_graph_never_widens_an_area() {
        // Oracle: intersection is component-wise, closed to unrelated paths,
        // different group namespaces and unsupported time restrictions.
        let group = Hash::digest(b"group");
        let mut area =
            DiscussionPost::graph_area(group, Some("https://EXAMPLE.org"), None, None).unwrap();
        let narrow = DiscussionPost::graph_area(
            group,
            Some("https://example.org/"),
            Some("news"),
            Some(&area),
        )
        .unwrap();
        assert!(area.contains(&narrow));
        assert!(!narrow.contains(&area));
        assert!(
            DiscussionPost::graph_area(group, Some("id:app/other"), None, Some(&area)).is_err()
        );
        assert!(
            DiscussionPost::graph_area(Hash::digest(b"elsewhere"), None, None, Some(&area))
                .is_err()
        );
        area.time.start = Some(0);
        assert!(DiscussionPost::graph_area(group, None, None, Some(&area)).is_err());
    }
}
