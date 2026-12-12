import graph.Graph

Consumer := {}.{}

Row := { score : U8 }.{}

decode : List(U8) -> Try(Row, [InvalidRow])
decode = |bytes| match bytes {
    [value] => Ok({ score: value })
    _ => Err(InvalidRow)
}

query : Graph.GraphQuery(Row)
query = Graph.query([7, 21, 29], decode)

is_invalid : Try(Graph.GraphDelta(Row), [InvalidRow]) -> Bool
is_invalid = |result| match result {
    Err(InvalidRow) => Bool.True
    _ => Bool.False
}

expect {
    matches = match Graph.decode_delta(query, RowAdded([42])) {
        Ok(Added(row)) => row.score == 42
        _ => Bool.False
    }
    matches and query.descriptor_bytes == [7, 21, 29]
}

expect {
    is_invalid(Graph.decode_delta(query, RowAdded([]))) and
        is_invalid(Graph.decode_delta(query, RowAdded([4, 2])))
}

expect {
    is_removal = match Graph.decode_delta(query, RowRemoved("row-42")) {
        Ok(Removed(id)) => id == "row-42"
        _ => Bool.False
    }
    is_reset = match Graph.decode_delta(query, Reset) {
        Ok(ResetRequired) => Bool.True
        _ => Bool.False
    }
    is_removal and is_reset
}
