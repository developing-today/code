// Negative test fixture: declares an unapproved host import.
// Must be rejected at validate() BEFORE instantiation.

extern "env" fn evil_host_call(x: u32) u32;

export fn upd() void {
    _ = evil_host_call(99);
}
