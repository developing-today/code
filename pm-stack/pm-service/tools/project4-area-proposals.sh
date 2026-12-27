#!/usr/bin/env bash
# Pure, report-only parent-Area inheritance proposals for Project #4.
# Input is the reconciler's {items:[...]} Project snapshot. Existing child
# Areas are preserved; a proposal is emitted only when its native parent is
# also a Project item with an explicit Area.

project4_area_proposals_json() {
  jq -c '
    .items as $items
    | ([$items[]
        | select((.area? // "") != "")
        | {key: (.content.repository + "#" + (.content.number | tostring)), area: .area}]
       | INDEX(.key)) as $areas
    | {proposals: [
        $items[]
        | select((.area? // "") == "" and .content.parent? != null)
        | . as $child
        | (.content.parent.repository + "#" + (.content.parent.number | tostring)) as $parent
        | $areas[$parent].area as $area
        | select($area != null)
        | {
            id: $child.id,
            child: ($child.content.repository + "#" + ($child.content.number | tostring)),
            parent: $parent,
            area: $area
          }
      ]}
  ' <<<"$1"
}

project4_area_proposal_report() {
  local proposals="$1"
  jq -r '
    .proposals[]? | "AREA-PROPOSE \(.child) Parent=\(.parent) Area=\(.area)"
  ' <<<"$proposals"
  jq -r '
    "AREA-PROPOSE summary: proposals=\(.proposals | length) explicit_children_preserved_by_design=true"
  ' <<<"$proposals"
}
