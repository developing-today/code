Hello!

## Start here

- [Architecture index](planning/architecture/README.md): the architecture and design records, and the ADRs.
- [`CONTRIBUTING.md`](CONTRIBUTING.md): how a change lands in this repository.
- [Documentation catalog](doc/README.md): every dated record and topic, in one map.

## Root symlinks

The repo root carries many convenience and compatibility symlinks into `lib/`,
`doc/` and `pkgs/`. The canonical rebuild entry points are `./rebuild`,
`./rebuild-simple` and `./rebuild-offline`; `./s` is the simple rebuild the
`switch` recipe in `root.just` runs. Other root aliases remain for compatibility.
Prefix stubs — partial command names such as `./reb` or `./offl`, kept only for
tab completion — were removed in #12668, because a mistyped one-letter command
at the root could start a full NixOS rebuild with no confirmation. Do not add a
new root symlink without a reason: record it here or in the PR that adds the
link.

## Contributing Information

By submitting patches to this project you agree to allow them to be redistributed under the project's license,

according to the normal forms and usages of the open-source community.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you,

as defined in the Apache-2.0 license, shall be
dual-licensed as below, without any additional terms or conditions.

Copyrights in this project are retained by the contributors to the project.

No copyright assignment is required to contribute to this project.

By committing to this project, you agree to the [Developer Certificate of Origin, Version 1.1](https://developercertificate.org/)

([`DCO-1.1`](DCO-1.1) in the root directory of this source tree.)

Please ensure to certify that your patch set adheres to these rules,

and has been "Signed-off-by" according to the guidelines in [`COPYRIGHT.md`](COPYRIGHT.md) in the root directory of this source tree.

## Licensing Information

&copy; developing.today LLC & contributors to the project.

This project is licensed under either of

- [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0) ([`LICENSE-APACHE-2.0`](LICENSE-APACHE-2.0) in the root directory of this source tree)
- [MIT license](https://opensource.org/licenses/MIT) ([`LICENSE-MIT`](LICENSE-MIT) in the root directory of this source tree)

at your option.

The [SPDX](https://spdx.dev) license identifier for this project is `MIT OR Apache-2.0`.

Except as otherwise noted below and/or in [`COPYRIGHT.md`](COPYRIGHT.md) and/or in [`NOTICE`](NOTICE)

and/or in individual files and/or in individual directories.

## More Information

More information is in the [`COPYRIGHT.md`](COPYRIGHT.md) file in the root directory of this source tree.
