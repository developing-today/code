import graph.Graph

Consumer := {}.{}

Row := { score : U8 }.{}

decode : List(U8) -> Try(Row, [InvalidRow])
decode = |bytes| match bytes {
    [score] => Ok({ score })
    _ => Err(InvalidRow)
}

query : Graph.GraphQuery(Row)
query = Graph.query([7, 21, 29], decode)

expect {
    result : Try(Graph.GraphDelta(Row), [InvalidRow])
    result = Graph.decode_delta(query, RowAdded([42]))
    result == Ok(Added({ score: 42 })) and query.descriptor_bytes == [7, 21, 29]
}

expect {
    Graph.decode_delta(query, RowAdded([])) == Err(InvalidRow) and
        Graph.decode_delta(query, RowAdded([4, 2])) == Err(InvalidRow)
}

expect {
    Graph.decode_delta(query, RowRemoved("row-42")) == Ok(Removed("row-42")) and
        Graph.decode_delta(query, Reset) == Ok(ResetRequired)
}
