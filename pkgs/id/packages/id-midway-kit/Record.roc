## The completion record a one-seat Midway game reports: the seat summary the
## Midway playthroughs read, with the game's own counts, and an `app_result`.
import json.JsonText

Record := {}.{
    Field : { name : Str, value : U64 }

    Completion : { app_id : Str, title : Str, phase : Str, level : Str, difficulty : U64, score : U64, fields : List(Field) }

    ## Render the record. Field names come from the game, in its order, after
    ## `p1`; every text is written as an escaped JSON string.
    completion : Completion -> Str
    completion = |c| {
        pts = c.score.to_str()
        summary = JsonText.quote("${c.title} ${c.phase} on ${c.level}, ${pts} points")
        result = "{\"app_id\":${JsonText.quote(c.app_id)},\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":${JsonText.quote(c.phase)},\"summary\":${summary}}"
        extra = Str.join_with(List.map(c.fields, |f| "${JsonText.quote(f.name)}:${f.value.to_str()},"), "")
        "{\"seat\":1,\"humans\":1,\"difficulty\":${c.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},${extra}\"app_result\":${result}}"
    }

    ## The difficulty word Midway games show: 1 is Easy, 2 is Normal, and
    ## anything else is Hard.
    level_name : U64 -> Str
    level_name = |difficulty| if difficulty == 1 { "Easy" } else if difficulty == 2 { "Normal" } else { "Hard" }
}
