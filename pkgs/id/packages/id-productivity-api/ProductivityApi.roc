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

    ## Parse a productivity URI into a typed `ItemRef`.
    parse_item_ref : Str -> Try(ItemRef, [InvalidItemRef])
    parse_item_ref = |raw| match Primitives.parse_uri(raw) {
        Ok(ref) => match parse_domain(ref.app_id) {
            Ok(domain) => Ok({ domain, kind: ref.kind, id: ref.id, uri: ref.canonical })
            Err(UnknownDomain) => Err(InvalidItemRef)
        }
        Err(_) => Err(InvalidItemRef)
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
        and ProductivityApi.ref_uri(ProductivityApi.Domain.Bookmarks, "b1") == "id.bookmarks/v1:bookmark:b1"
        and ProductivityApi.ref_uri(ProductivityApi.Domain.Checklist, "c1") == "id.checklist/v1:item:c1"
        and ProductivityApi.ref_uri(ProductivityApi.Domain.Timers, "t1") == "id.timers/v1:timer:t1"
        and ProductivityApi.ref_uri(ProductivityApi.Domain.CalPersonal, "e1") == "id.cal-personal/v1:event:e1"
}

expect {
    match ProductivityApi.parse_item_ref("id.checklist/v1:item:task-7") {
        Ok(r) => (match r.domain { ProductivityApi.Domain.Checklist => Bool.True, _ => Bool.False }) and r.kind == "item" and r.id == "task-7"
        Err(_) => Bool.False
    }
}

expect {
    uri = ProductivityApi.ref_uri(ProductivityApi.Domain.CalPersonal, "standup")
    ref = { domain: ProductivityApi.Domain.CalPersonal, kind: "event", id: "standup", uri }
    hint = ProductivityApi.to_hint(ref, "Daily Standup", "09:30", AutoHints.Source.Cache)
    hint.ref == "cal-personal:standup" and hint.label == "Daily Standup"
}
