import productivity_api.ProductivityApi
import widgets.AutoHints

Consumer := {}.{}

expect {
    ProductivityApi.domain_app_id(ProductivityApi.Domain.Contacts) == "contacts"
        and ProductivityApi.domain_app_id(ProductivityApi.Domain.Bookmarks) == "bookmarks"
        and ProductivityApi.domain_app_id(ProductivityApi.Domain.Checklist) == "checklist"
        and ProductivityApi.domain_app_id(ProductivityApi.Domain.Timers) == "timers"
        and ProductivityApi.domain_app_id(ProductivityApi.Domain.CalPersonal) == "cal-personal"
        and ProductivityApi.domain_kind(ProductivityApi.Domain.Contacts) == "contact"
        and ProductivityApi.domain_kind(ProductivityApi.Domain.Bookmarks) == "bookmark"
        and ProductivityApi.domain_kind(ProductivityApi.Domain.Checklist) == "item"
        and ProductivityApi.domain_kind(ProductivityApi.Domain.Timers) == "timer"
        and ProductivityApi.domain_kind(ProductivityApi.Domain.CalPersonal) == "event"
}

expect {
    (match ProductivityApi.parse_domain("timers") { Ok(ProductivityApi.Domain.Timers) => Bool.True, _ => Bool.False })
        and (match ProductivityApi.parse_domain("vault") { Err(UnknownDomain) => Bool.True, _ => Bool.False })
        and ProductivityApi.ref_uri(ProductivityApi.Domain.Contacts, "ada") == "id.contacts/v1:contact:ada"
        and ProductivityApi.ref_uri(ProductivityApi.Domain.Checklist, "c1") == "id.checklist/v1:item:c1"
}

expect {
    (match ProductivityApi.parse_item_ref("id.bookmarks/v1:bookmark:b1") {
        Ok(r) => (match r.domain { ProductivityApi.Domain.Bookmarks => Bool.True, _ => Bool.False }) and r.kind == "bookmark" and r.id == "b1"
        Err(_) => Bool.False
    })
        and (match ProductivityApi.parse_item_ref("id.vault/v1:note:a") { Err(InvalidItemRef) => Bool.True, _ => Bool.False })
        and (match ProductivityApi.parse_item_ref("invalid") { Err(InvalidItemRef) => Bool.True, _ => Bool.False })
}

expect {
    ref = ProductivityApi.make_ref(ProductivityApi.Domain.CalPersonal, "standup")
    hint = ProductivityApi.to_hint(ref, "Daily Standup", "09:30", AutoHints.Source.Cache)
    rec = ProductivityApi.to_graph_record(ref, "Daily Standup", "09:30")
    hint.ref == "cal-personal:standup"
        and hint.label == "Daily Standup"
        and hint.detail == "09:30"
        and ProductivityApi.item_uri(ProductivityApi.Domain.Bookmarks, "b1") == "id.bookmarks/v1:bookmark:b1"
        and ProductivityApi.contact_uri("ada") == "id.contacts/v1:contact:ada"
        and ProductivityApi.bookmark_uri("b1") == "id.bookmarks/v1:bookmark:b1"
        and ProductivityApi.checklist_uri("c1") == "id.checklist/v1:item:c1"
        and ProductivityApi.timer_uri("t1") == "id.timers/v1:timer:t1"
        and ProductivityApi.event_uri("standup") == "id.cal-personal/v1:event:standup"
        and (match ProductivityApi.parse_shorthand_ref("bookmark:b1") {
            Ok(sr) => sr.uri == "id.bookmarks/v1:bookmark:b1"
            Err(_) => Bool.False
        })
        and (match ProductivityApi.parse_shorthand_ref("timers:t1") {
            Ok(sr) => sr.uri == "id.timers/v1:timer:t1"
            Err(_) => Bool.False
        })
        and Str.contains(rec, "id.cal-personal/v1:event:standup\ttype\t\"event\"")
        and Str.contains(rec, "\tdomain\t\"cal-personal\"")
        and Str.contains(rec, "\tlabel\t\"Daily Standup\"")
}

