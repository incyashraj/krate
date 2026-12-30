# ureq 2.12.1, with three changes

This is ureq 2.12.1 from crates.io, unchanged except for
`Stream::return_to_pool` and `DeadlineStream::fill_buf` in `src/stream.rs` and
`Response::stream_to_reader` in `src/response.rs`, each marked "Krate:".

When a server answers and cuts the connection in the same moment, ureq 2.12.1
stops the whole program, or, with a time limit on the request, loses the
answer. With the changes it gives the answer and drops the connection. `crates/http/tests/closed_early.rs` is the proof.

Remove this folder and the `[patch.crates-io]` lines in the root, `studio`
and `fuzz` manifests when Krate moves to a ureq that does this itself.
