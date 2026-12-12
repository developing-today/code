## Pure descriptors only. Query bytes and frames must cross the real host
## capability and schema gates before any live query or subscription.
Graph := {}.{
    GraphQuery(row) := {
        descriptor_bytes : List(U8),
        decode_row : (List(U8) -> Try(row, [InvalidRow])),
    }.{}

    GraphFrame := [RowAdded(List(U8)), RowRemoved(Str), Reset].{}
    GraphDelta(row) := [Added(row), Removed(Str), ResetRequired].{}

    query : List(U8), (List(U8) -> Try(row, [InvalidRow])) -> GraphQuery(row)
    query = |descriptor_bytes, decode_row| { descriptor_bytes, decode_row }

    ## A reset invalidates the caller's projection; it is not an empty row.
    ## A removal uses an opaque identifier rather than evaluating raw data.
    decode_delta : GraphQuery(row), GraphFrame -> Try(GraphDelta(row), [InvalidRow])
    decode_delta = |descriptor, frame| match frame {
        RowAdded(bytes) => match (descriptor.decode_row)(bytes) {
            Ok(row) => Ok(Added(row))
            Err(InvalidRow) => Err(InvalidRow)
        }
        RowRemoved(id) => Ok(Removed(id))
        Reset => Ok(ResetRequired)
    }
}
