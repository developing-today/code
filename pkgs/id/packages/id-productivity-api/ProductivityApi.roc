import primitives.Primitives
import widgets.AutoHints

## Unified public cross-app ref contract for productivity apps:
## - `contacts` (`kind`: `contact`)
## - `bookmarks` (`kind`: `bookmark`)
## - `checklist` (`kind`: `item`)
## - `timers` (`kind`: `timer`)
## - `cal-personal` (`kind`: `event`)
ProductivityApi := {}.{
    Domain := [Contacts, Bookmarks, Checklist, Timers, CalPersonal].{}

    ItemRef := {
        domain : Domain,
        kind : Str,
        id : Str,
        uri : Str,
    }.{}

    domain_app_id : Domain -> Str
    domain_app_id = |d| match d {
        Domain.Contacts => "contacts"
        Domain.Bookmarks => "bookmarks"
        Domain.Checklist => "checklist"
        Domain.Timers => "timers"
        Domain.CalPersonal => "cal-personal"
    }

    domain_kind : Domain -> Str
    domain_kind = |d| match d {
        Domain.Contacts => "contact"
        Domain.Bookmarks => "bookmark"
        Domain.Checklist => "item"
        Domain.Timers => "timer"
        Domain.CalPersonal => "event"
    }

    parse_domain : Str -> Try(Domain, [UnknownDomain])
    parse_domain = |raw| match Primitives.canonical_app_id(raw) {
        "contacts" => Ok(Domain.Contacts)
        "bookmarks" => Ok(Domain.Bookmarks)
        "checklist" => Ok(Domain.Checklist)
        "timers" => Ok(Domain.Timers)
        "cal-personal" => Ok(Domain.CalPersonal)
        _ => Err(UnknownDomain)
    }

    ## Build canonical URI for a productivity item.
    ref_uri : Domain, Str -> Str
    ref_uri = |domain, id| {
        Primitives.canonical_uri(domain_app_id(domain), domain_kind(domain), id)
    }

    ## Canonical alias for `ref_uri` matching productivity app call sites.
    item_uri : Domain, Str -> Str
    item_uri = |domain, id| ref_uri(domain, id)

    ## Canonical contact URI: `id.contacts/v1:contact:<id>`.
    contact_uri : Str -> Str
    contact_uri = |id| item_uri(Domain.Contacts, id)

    ## Canonical bookmark URI: `id.bookmarks/v1:bookmark:<id>`.
    bookmark_uri : Str -> Str
    bookmark_uri = |id| item_uri(Domain.Bookmarks, id)

    ## Canonical checklist item URI: `id.checklist/v1:item:<id>`.
    checklist_uri : Str -> Str
    checklist_uri = |id| item_uri(Domain.Checklist, id)

    ## Canonical timer URI: `id.timers/v1:timer:<id>`.
    timer_uri : Str -> Str
    timer_uri = |id| item_uri(Domain.Timers, id)

    ## Canonical personal calendar event URI: `id.cal-personal/v1:event:<id>`.
    event_uri : Str -> Str
    event_uri = |id| item_uri(Domain.CalPersonal, id)

    ## Build a typed `ItemRef` with canonical kind and URI populated.
    make_ref : Domain, Str -> ItemRef
    make_ref = |domain, id| {
        clean_id = Primitives.trim_ascii(id)
        {
            domain,
            kind: domain_kind(domain),
            id: clean_id,
            uri: item_uri(domain, clean_id),
        }
    }

    ## Parse a productivity URI into a typed `ItemRef`.
    parse_item_ref : Str -> Try(ItemRef, [InvalidItemRef])
    parse_item_ref = |raw| match Primitives.parse_uri(raw) {
        Ok(ref) => match parse_domain(ref.app_id) {
            Ok(domain) => Ok({ domain, kind: ref.kind, id: ref.id, uri: ref.canonical })
            Err(UnknownDomain) => Err(InvalidItemRef)
        }
        Err(_) => Err(InvalidItemRef)
    }

    ## Parse a canonical productivity URI OR shorthand ref (`contacts:ada`,
    ## `contact:ada`, `bookmarks:b1`, `bookmark:b1`, `checklist:c1`, `item:c1`,
    ## `timers:t1`, `timer:t1`, `cal-personal:e1`, `event:e1`).
    parse_shorthand_ref : Str -> Try(ItemRef, [InvalidItemRef])
    parse_shorthand_ref = |raw| {
        trimmed = Primitives.trim_ascii(raw)
        if Str.starts_with(trimmed, "id.") {
            parse_item_ref(trimmed)
        } else {
            match Str.split_first(trimmed, ":") {
                Err(_) => Err(InvalidItemRef)
                Ok({ before: head_raw, after: id_raw }) => {
                    head = Primitives.lower_ascii(Primitives.trim_ascii(head_raw))
                    clean_id = Primitives.trim_ascii(id_raw)
                    if clean_id == "" {
                        Err(InvalidItemRef)
                    } else if head == "contact" or head == "contacts" {
                        Ok(make_ref(Domain.Contacts, clean_id))
                    } else if head == "bookmark" or head == "bookmarks" {
                        Ok(make_ref(Domain.Bookmarks, clean_id))
                    } else if head == "item" or head == "checklist" {
                        Ok(make_ref(Domain.Checklist, clean_id))
                    } else if head == "timer" or head == "timers" {
                        Ok(make_ref(Domain.Timers, clean_id))
                    } else if head == "event" or head == "cal-personal" {
                        Ok(make_ref(Domain.CalPersonal, clean_id))
                    } else {
                        Err(InvalidItemRef)
                    }
                }
            }
        }
    }

    ## Emit newline-delimited ID-graph triples (`subject\tpredicate\tjson_value`)
    ## for a productivity item, including optional `label` and `detail`.
    to_graph_record : ItemRef, Str, Str -> Str
    to_graph_record = |ref, label, detail| {
        app_name = domain_app_id(ref.domain)
        subject = if Primitives.trim_ascii(ref.uri) == "" { item_uri(ref.domain, ref.id) } else { Primitives.trim_ascii(ref.uri) }
        base = [
            Primitives.graph_triple(subject, "type", Primitives.json_quote(ref.kind)),
            Primitives.graph_triple(subject, "domain", Primitives.json_quote(app_name)),
            Primitives.graph_triple(subject, "ref", Primitives.json_quote("${app_name}:${ref.id}")),
        ]
        label_lines = if Primitives.trim_ascii(label) == "" { [] } else { [Primitives.graph_triple(subject, "label", Primitives.json_quote(label))] }
        detail_lines = if Primitives.trim_ascii(detail) == "" { [] } else { [Primitives.graph_triple(subject, "detail", Primitives.json_quote(detail))] }
        Str.join_with(List.concat(base, List.concat(label_lines, detail_lines)), "\n")
    }

    ## Build an `AutoHints.Hint` item for a productivity ref.
    to_hint : ItemRef, Str, Str, AutoHints.Source -> AutoHints.Hint
    to_hint = |ref, label, detail, source| {
        ref: "${domain_app_id(ref.domain)}:${ref.id}",
        label,
        source,
        detail,
    }
}

# --- Unit tests ---

expect {
    ProductivityApi.ref_uri(ProductivityApi.Domain.Contacts, "ada") == "id.contacts/v1:contact:ada"
        and ProductivityApi.item_uri(ProductivityApi.Domain.Contacts, "ada") == "id.contacts/v1:contact:ada"
        and ProductivityApi.contact_uri("ada") == "id.contacts/v1:contact:ada"
        and ProductivityApi.bookmark_uri("b1") == "id.bookmarks/v1:bookmark:b1"
        and ProductivityApi.checklist_uri("c1") == "id.checklist/v1:item:c1"
        and ProductivityApi.timer_uri("t1") == "id.timers/v1:timer:t1"
        and ProductivityApi.event_uri("e1") == "id.cal-personal/v1:event:e1"
}

expect {
    (match ProductivityApi.parse_item_ref("id.checklist/v1:item:task-7") {
        Ok(r) => (match r.domain { ProductivityApi.Domain.Checklist => Bool.True, _ => Bool.False }) and r.kind == "item" and r.id == "task-7"
        Err(_) => Bool.False
    })
        and (match ProductivityApi.parse_shorthand_ref("contact:ada") {
            Ok(r) => r.uri == "id.contacts/v1:contact:ada"
            Err(_) => Bool.False
        })
        and (match ProductivityApi.parse_shorthand_ref("cal-personal:standup") {
            Ok(r) => r.uri == "id.cal-personal/v1:event:standup"
            Err(_) => Bool.False
        })
        and (match ProductivityApi.parse_shorthand_ref("unknown:x") {
            Err(InvalidItemRef) => Bool.True
            Ok(_) => Bool.False
        })
}

expect {
    ref = ProductivityApi.make_ref(ProductivityApi.Domain.CalPersonal, "standup")
    hint = ProductivityApi.to_hint(ref, "Daily Standup", "09:30", AutoHints.Source.Cache)
    rec = ProductivityApi.to_graph_record(ref, "Daily Standup", "09:30")
    hint.ref == "cal-personal:standup"
        and hint.label == "Daily Standup"
        and Str.contains(rec, "id.cal-personal/v1:event:standup\ttype\t\"event\"")
        and Str.contains(rec, "\tdomain\t\"cal-personal\"")
        and Str.contains(rec, "\tlabel\t\"Daily Standup\"")
        and Str.contains(rec, "\tdetail\t\"09:30\"")
}
