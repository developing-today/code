import widgets.Composer

ComposerConsumer := {}.{}

expect match Composer.project("é", 2, Composer.Access.Writable) {
    Ok(panel) => match panel.status {
        Composer.Status.Ready => panel.bytes == 2 and panel.remaining == 0 and panel.overflow == 0
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Composer.project("é", 1, Composer.Access.Writable) {
    Ok(panel) => match panel.status {
        Composer.Status.TooLong => panel.bytes == 2 and panel.remaining == 0 and panel.overflow == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Composer.project("  \n", 10, Composer.Access.Writable) {
    Ok(panel) => match panel.status {
        Composer.Status.Empty => panel.bytes == 3 and panel.remaining == 7
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Composer.project("draft", 1, Composer.Access.NoConversation),
    Composer.project("draft", 1, Composer.Access.ReadOnly), Composer.project("", 1, Composer.Access.Sending)) {
    (Ok(no_conversation), Ok(read_only), Ok(sending)) => match (no_conversation.status, read_only.status, sending.status) {
        (Composer.Status.NoConversation, Composer.Status.ReadOnly, Composer.Status.AlreadySending) =>
            no_conversation.overflow == 4 and read_only.overflow == 4 and sending.remaining == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Composer.project("", 0, Composer.Access.ReadOnly), Composer.project("x", 4097, Composer.Access.Writable),
    Composer.project("x", 4096, Composer.Access.Writable)) {
    (Err(Composer.Failure.BadLimit), Err(Composer.Failure.BadLimit), Ok(maximum)) =>
        maximum.bytes == 1 and maximum.remaining == 4095
    _ => Bool.False
}

expect match Composer.project(" hello\n", 7, Composer.Access.Writable) {
    Ok(panel) => match panel.status {
        Composer.Status.Ready => panel.bytes == 7 and panel.remaining == 0
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (
    Composer.replacement_budget("AéZ", 1, 3, "猫", 4),
    Composer.replacement_budget("AéZ", 1, 3, "", 4),
    Composer.replacement_budget("AéZ", 4, 4, "🙂", 8),
    Composer.replacement_budget("", 0, 0, "", 4),
) {
    (Ok(overflow_edit), Ok(delete_edit), Ok(append_edit), Ok(empty_edit)) =>
        overflow_edit.bytes == 5 and overflow_edit.remaining == 0 and overflow_edit.overflow == 1
        and delete_edit.bytes == 2 and delete_edit.remaining == 2 and delete_edit.overflow == 0
        and append_edit.bytes == 8 and append_edit.remaining == 0 and append_edit.overflow == 0
        and empty_edit.bytes == 0 and empty_edit.remaining == 4
    _ => Bool.False
}

expect match (
    Composer.replacement_budget("AéZ", 2, 3, "x", 4),
    Composer.replacement_budget("AéZ", 1, 2, "x", 4),
    Composer.replacement_budget("AéZ", 3, 1, "", 4),
    Composer.replacement_budget("AéZ", 0, 18446744073709551615, "", 4),
    Composer.replacement_budget("AéZ", 0, 0, "", 0),
) {
    (Err(Composer.ReplacementFailure.SplitCodepoint), Err(Composer.ReplacementFailure.SplitCodepoint),
     Err(Composer.ReplacementFailure.InvalidRange), Err(Composer.ReplacementFailure.InvalidRange),
     Err(Composer.ReplacementFailure.BadLimit)) => Bool.True
    _ => Bool.False
}
