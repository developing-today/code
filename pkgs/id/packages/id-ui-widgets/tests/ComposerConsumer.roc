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
