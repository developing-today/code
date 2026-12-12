## Pure descriptors only. Query bytes and frames must cross the real host
## capability and schema gates before any live query or subscription.
Graph := {}.{
    GraphQuery(row) := {
        descriptor_bytes : List(U8),
        decode_row : (List(U8) -> Try(row, [InvalidRow])),
    }.{}

    GraphFrame := [RowAdded(List(U8)), RowRemoved(Str), Reset].{}
    GraphDelta(row) := [Added(row), Removed(Str), ResetRequired].{}
    GraphBatch(row) := [BatchDeltas(List(GraphDelta(row))), BatchResetRequired].{}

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

    ## A reset anywhere invalidates the entire batch; no decoded row
    ## from this batch should be applied to the caller's former view.
    decode_batch : GraphQuery(row), List(GraphFrame) -> Try(GraphBatch(row), [InvalidRow])
    decode_batch = |descriptor, frames| {
        resets = List.any(frames, |frame| match frame {
            Reset => Bool.True
            _ => Bool.False
        })
        if resets {
            Ok(BatchResetRequired)
        } else {
            decoded = List.fold(frames, Ok([]), |acc, frame| match acc {
                Err(InvalidRow) => Err(InvalidRow)
                Ok(deltas) => match decode_delta(descriptor, frame) {
                    Ok(delta) => Ok(List.append(deltas, delta))
                    Err(InvalidRow) => Err(InvalidRow)
                }
            })
            match decoded {
                Ok(deltas) => Ok(BatchDeltas(deltas))
                Err(InvalidRow) => Err(InvalidRow)
            }
        }
    }
}
