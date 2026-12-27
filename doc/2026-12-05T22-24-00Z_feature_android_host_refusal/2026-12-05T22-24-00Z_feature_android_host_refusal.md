# Android host refusal notices

Refs #7938 slice 5; native Android design §4 and invariant 5.

Host `input_refused` replies currently validate but disappear while the bridge waits for a view. Add a typed `RemoteSessionUpdate` (view or input refusal) and `next_update` receive API. Android consumes updates and reuses its existing nonfatal notice field. Keep `next_view` and `parse_view_frame` compatible for view-only callers; malformed and unknown server frames still fail contract validation. No protocol, authority, dependency, or provider change.

Verified when: contract-derived tests observe refusal event/reason followed by an unchanged view, validate all refusal reasons, and reject malformed/unknown frames. A live loopback session must continue after a host refusal. Remote Rust tests and an Android-target build validate the shared core and JNI adapter; device UI verification is separately reported rather than inferred from Rust tests. The JNI loop retains the pre-existing `next_view` cancellation pattern under `tokio::select!`; underlying frame reads are not cancellation-safe. This slice makes no new cancellation-safety claim; fixing the persistent-reader/framing lifecycle is a separate follow-up.
