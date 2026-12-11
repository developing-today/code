# Drive patch landing review

Reviewed the published exchange on December 10, 2026 (Central time). It contained 3,397 entries across eight provider pages, including 3,172 names starting with `id-` and 74 starting with `atlas-`. These are historical entries. Some have merged and others are competing generations. The auditable subset below comprises all 103 published series whose folder name identifies one of the five seed stories of [#20785](https://github.com/developing-today/code/issues/20785). Each patch changes one distinct path. All 103 proposed paths were absent at `5ce210fd622b6f04fde6cc5181f67118a1690e5b`. This path check cannot detect a superseding implementation or a differently named test. All 102 available manifests declare `compiled_by_producer: false`. Hashes in the table identify producer submissions. No landing replay or remote suite was run for this review.

## Suggested landing order

| Order | Owner and work | Evidence needed to advance |
| --- | --- | --- |
| 1 | [Research triage #20788](https://github.com/developing-today/code/issues/20788#issuecomment-7604884053), 50 packets | First compare apps 01/02 and platforms 01 to the existing Phase 2 ledger. Across 50 packets there are 216 proposed-title rows and 561 unique IDEA IDs mentioned. Those counts include duplicates of existing work and references to adjacent ideas. Map packet rows to canonical issues and update their existing acceptance criteria where appropriate. Publish only residual gaps. |
| 2, parallel | [Documentation drift #20792](https://github.com/developing-today/code/issues/20792), 30 slices | Check cited assertions against current files. Where a finding is still valid, update the owning chapter and tie the correction to its source. Stale snapshots can still provide historical evidence. |
| 2, parallel | [Ingress census #20791](https://github.com/developing-today/code/issues/20791), five slices | Coordinate with Archer's December 10 takeover on #20791. Compare existing inventory, importers/bridges, directory/sync/federation, worlds/events and web/hosted/currency against the current census before applying. |
| 3, parallel | [Spec tables #20793](https://github.com/developing-today/code/issues/20793), 11 series | Batch by base and test target. In batch two the admission ledger labels, ledger transitions, policy epochs, outbox journal, and pipeline state machine cover different paths. Confirm each assertion exercises the written contract. |
| 3, parallel | [Malformed inputs #20789](https://github.com/developing-today/code/issues/20789), seven series | Six have a manifest with base `1a2fde5e`. For the seventh, `id-malformed-trailing-and-structure-20789-b1-v1`, verify the source base and both candidate objects. Its folder has two 11,482-byte objects with the same filename and producer commit, plus a SHA256SUMS entry, but no MANIFEST.json. |

Use the existing landing process under #10192. For a candidate set, check competing generations, present/open PRs, manifest checksums and tests. Replay on the stated base, merge forward, then dispatch the precise test targets via Fleet. Record the run and nonzero executed test count. A patch producing the same file or containing the same IDEA as an existing PR requires an assertion-level comparison.

## Already landed or under review

| Work | Evidence | Treatment |
| --- | --- | --- |
| Multiplatform guest/runtime suite | [#18145](https://github.com/developing-today/code/pull/18145), then [#18429](https://github.com/developing-today/code/pull/18429) merged December 2 at `9108e1ee` after applying all 37 patches | Use the merged app/renderer/protocol paths as the baseline. |
| Atlas search, projection and feed smoke contracts | [#21670](https://github.com/developing-today/code/pull/21670) at `bda9b6a7` includes search and ID projection. [#21671](https://github.com/developing-today/code/pull/21671) at `5191e8a5` includes ID feed. Target files are present on main. [#14927](https://github.com/developing-today/code/pull/14927) previously added seven projection properties. | Extend the existing coverage with a real authorized search fixture and revocation boundary. The Drive contracts themselves check mode defaults and parsing, an empty projection, and JSONL/error parsing. |
| #10192 aggregate landing sets | [#21324](https://github.com/developing-today/code/pull/21324), [#21330](https://github.com/developing-today/code/pull/21330), [#21332](https://github.com/developing-today/code/pull/21332), [#21339](https://github.com/developing-today/code/pull/21339), [#21635](https://github.com/developing-today/code/pull/21635), [#21636](https://github.com/developing-today/code/pull/21636), [#21638](https://github.com/developing-today/code/pull/21638), [#21708](https://github.com/developing-today/code/pull/21708) open at review | Continue existing PRs. For #21708 [run 48488452576](https://github.com/developing-today/code/actions/runs/48488452576) separated two failing tests from the 67-series candidate. Confirm final verification on the rebuilt head. |

## Producer manifest index

The table records the complete selected series by owning story and topic. The patch commit is the format-patch From hash. The base and SHA-256 come from each manifest, except that the exceptional row uses the checksum recorded in SHA256SUMS and needs base verification. These checksums identify what a landing lane should verify against raw patch bytes.

| Story | Series | Producer commit | Base | Declared patch SHA-256 |
| --- | --- | --- | --- | --- |
| #20792 | `id-docs-drift-audit-concepts-arch-hosted-mcp-20792-b2-v1` | `a9c77604cd88` | `82cb70e4a537` | `39fe99bb1839996602edd53814b3de6711ecbd811a8819608e656f45057781e7` |
| #20792 | `id-docs-drift-audit-concepts-events-caps-20792-b1-v1` | `8eb3983a62a9` | `82cb70e4a537` | `026f1a088ece3649fb055f4219a2d7e030301ef2621ee3ec16be096b693b378e` |
| #20792 | `id-docs-drift-audit-concepts-identity-res-20792-b1-v1` | `3c9a1d159235` | `82cb70e4a537` | `5c18ecfa5d2027f0c87650a15013402159f18ae5f0055ef65ce75b28c821e92a` |
| #20792 | `id-docs-drift-audit-concepts-sync-file-20792-b1-v1` | `2cf7e21c54a3` | `82cb70e4a537` | `ec52ea7b12a23a8266d75b10e47cd77512dfd4714a3d8c233da3e5a970aff7a4` |
| #20792 | `id-docs-drift-audit-concepts-worlds-curr-20792-b1-v1` | `4d796f98fa5c` | `82cb70e4a537` | `50f4c82585a7015101c711bcaac2500a191eb7effd43a69f081821c3159de59b` |
| #20792 | `id-docs-drift-audit-design-caps-mcp-20792-b4-v1` | `09668d61b00d` | `201fb89c276d` | `0f35af35dc6ef0b1731825a529c83af1a514bb7fe844482127fe1284b86582f0` |
| #20792 | `id-docs-drift-audit-design-core-20792-b4-v1` | `c12f0a285299` | `201fb89c276d` | `e9c2eb745c6075fb7ad7f9efb9284aa2e5164e86ecb11be40f16a03f58bd0a12` |
| #20792 | `id-docs-drift-audit-design-discovery-roadmap-20792-b4-v1` | `abca2b991b5d` | `201fb89c276d` | `80c6a443b4e0de3b4023979cfc9d414bccad45951aa656d167893e4b926dba98` |
| #20792 | `id-docs-drift-audit-design-hosting-20792-b4-v1` | `be1bbecfc4bd` | `201fb89c276d` | `aa2cebe3c125f652ecce0fa542136af793b40680860c40972a985fde2230d3fd` |
| #20792 | `id-docs-drift-audit-dev-build-layout-20792-b3-v1` | `182fa5e4364a` | `201fb89c276d` | `1f3a72ca68143a445d2433399a2e2b193c05e11e0d9f775d2de4fb2c80a3cb79` |
| #20792 | `id-docs-drift-audit-dev-extensibility-20792-b3-v1` | `fdf6eece4c6b` | `201fb89c276d` | `8074a7ced65dccfb0783dde5290c867a3f87c356c35063d5df5a545cdc6e64b1` |
| #20792 | `id-docs-drift-audit-library-crates-20792-b1-v1` | `8ac8681dd252` | `82cb70e4a537` | `f0a8dec73316ad6f6636343ccd9c91943f6a32e193913f0fe9068b39798e4be7` |
| #20792 | `id-docs-drift-audit-ops-all-20792-b3-v1` | `6af269c23564` | `201fb89c276d` | `eb11b2bb2d4a9c1950a61f3f83da44246833fbb4bb1aaceda886b035e8349b10` |
| #20792 | `id-docs-drift-audit-ref-cli-core-20792-b2-v1` | `08f5b8ba44bc` | `82cb70e4a537` | `9ee79f25dd1657df6e7b3b3dfa0a5f58cd963d96826dbbdc6e07049e3cfd0239` |
| #20792 | `id-docs-drift-audit-ref-cli-groups-walk-20792-b2-v1` | `708944f17f81` | `82cb70e4a537` | `de25113453033ba446d640c24f4e45a61e57b57dce841d13e34cf0398959d627` |
| #20792 | `id-docs-drift-audit-ref-cli-worlds-serve-20792-b2-v1` | `5e57c90b770c` | `82cb70e4a537` | `87a0ff45600ed1767628ac6423397937bf6eef59333ddf0aee6939d536eb288e` |
| #20792 | `id-docs-drift-audit-ref-config-stores-mcp-20792-b2-v1` | `a8fa3ae5903c` | `82cb70e4a537` | `3c1d4e7ae032df343054f5bee81dceab168e81580ff3313de4ba7d59ff572908` |
| #20792 | `id-docs-drift-audit-ref-web-and-ws-20792-b3-v1` | `236ee6cab0c9` | `201fb89c276d` | `65b42877bfabf1b93711de239d8c37abbea28180dce06b205f44f37943557588` |
| #20792 | `id-docs-drift-audit-ref-workers-20792-b3-v1` | `b08aea758062` | `201fb89c276d` | `4d04e49b22d8bcaf307e533ddca8865396f3022e790fd16e3fb8354bbc90b902` |
| #20792 | `id-docs-drift-audit-research-part1-20792-b5-v1` | `909c1f804b20` | `a3765c349b85` | `ab162aa9b5958d91cbe50d524ea6b94dcdad15b7e171934871d33aaaf58762ff` |
| #20792 | `id-docs-drift-audit-research-part10-20792-b6-v1` | `bf7841b04daa` | `a3765c349b85` | `5569cc501164172b3f82f156c61344b650324b9989d3fdd581dc36d83dba3381` |
| #20792 | `id-docs-drift-audit-research-part2-20792-b5-v1` | `f4bc7cb22fdf` | `a3765c349b85` | `6b62e2e0f35bad6aa27dc6f6fe731721c781225b0917efc2ed7797cfece3b755` |
| #20792 | `id-docs-drift-audit-research-part3-20792-b5-v1` | `96822b005de5` | `a3765c349b85` | `c7074cf876467ea40c0b70a713c99e9501486bdcf422f07a03de426099527ccb` |
| #20792 | `id-docs-drift-audit-research-part4-20792-b5-v1` | `b3d31de56130` | `a3765c349b85` | `1b4d281c10634268d18a84c0209951f8f2c94989e55b08bb85d8e65f7a2a67b4` |
| #20792 | `id-docs-drift-audit-research-part5-20792-b5-v1` | `7d0a71d238b5` | `a3765c349b85` | `7339cddae4feebb5ddfe0adec21e440cb42f2131a6a00c7ddfb44735f5daa8b0` |
| #20792 | `id-docs-drift-audit-research-part6-20792-b6-v1` | `4c1f24f7e0e8` | `a3765c349b85` | `dc1c379d706919aff86e653a9416bb636016fd65712813e9d9f57f451f6056c2` |
| #20792 | `id-docs-drift-audit-research-part7-20792-b6-v1` | `fe732ab645d6` | `a3765c349b85` | `47ace23d73babce7141eb5500e302ea321d2f62aac1b89f5ffafe198d2291538` |
| #20792 | `id-docs-drift-audit-research-part8-20792-b6-v1` | `f41f436ad8ff` | `a3765c349b85` | `351ff2b81ac3ad52d9c9ed4a2dc2f60b35b0fe0f183700a514dbd3d861e85a33` |
| #20792 | `id-docs-drift-audit-research-part9-20792-b6-v1` | `63a46f27067c` | `a3765c349b85` | `eac2a334df00d40ad950d9a4c1c7e7974429c5b97eeaa6503444ceda4732b675` |
| #20792 | `id-docs-drift-audit-root-gs-tutorials-20792-b4-v1` | `cb1bfd39618c` | `201fb89c276d` | `52491089d22d2b69e8dbac25630f1e9e8502842204b927f5f4d6a172cc83c1e4` |
| #20791 | `id-ingress-census-directory-sync-federation-20791-b1-v1` | `790ffb7cd050` | `a403639abde9` | `f4fb8e62081444cfc0b6047d5ae4c35e5deee1dc6485491558d5633d8dd1bfbd` |
| #20791 | `id-ingress-census-importers-bridges-20791-b1-v1` | `536437dfd358` | `a403639abde9` | `ec295c0b182aebb3d8a2a2d82beb0e7017744711595cdf82ffc4014ced5e63b2` |
| #20791 | `id-ingress-census-inventory-audit-20791-b1-v1` | `c9df9f17deff` | `a403639abde9` | `0d72ca768b46f7bd555ddd5bd263aac4951d94caab1b1c43d8c304d2e1cbdb33` |
| #20791 | `id-ingress-census-web-hosted-currency-20791-b1-v1` | `309da8f3266b` | `a403639abde9` | `2d9a91725b2791ce88b59a07917bcab5e29eb5c1c586b35feb850d1f2a5103ee` |
| #20791 | `id-ingress-census-worlds-events-20791-b1-v1` | `b45ece11ed55` | `a403639abde9` | `d5ac6ebb37354f0e0226ef31b60b2771fab56505168fc367ac6829db2d70a44f` |
| #20789 | `id-malformed-bad-encodings-cbor-20789-b1-v1` | `d830b594dd8b` | `1a2fde5ee022` | `396a17e49594ba38332b50f944efc120d201514976f42ffb18b2c5365d75152a` |
| #20789 | `id-malformed-length-fields-20789-b1-v1` | `dbfb72a778d2` | `1a2fde5ee022` | `720de32537f492ed732969849b2a108a6647c6df6e4ec3ebce08b3e7d2317755` |
| #20789 | `id-malformed-magic-version-suite-20789-b1-v1` | `d0d62497f895` | `1a2fde5ee022` | `9333f011c595eca69bdae903af8205309453b1565471241ad626796d4a4faa65` |
| #20789 | `id-malformed-optional-fields-20789-b1-v1` | `483ea6ecfa1d` | `1a2fde5ee022` | `8c7cb788b382b0273e63ea3e5f761b78d331662f4c444d53be570712d4e1b88b` |
| #20789 | `id-malformed-stage-combinations-20789-b1-v1` | `915785234281` | `1a2fde5ee022` | `9d9a55f6dbfe20509169922eaaaa7a5298ca216f953e95fd05d64e5a7c5b6b50` |
| #20789 | `id-malformed-trailing-and-structure-20789-b1-v1` | `7cf6af7c387d` | Unknown | `f97e40fb5aac01bb8df73f7dfab8dd001e28f8d996b2d451d6d4a48c17b8c5de` |
| #20789 | `id-malformed-truncation-prefixes-20789-b1-v1` | `1f456cccaa21` | `1a2fde5ee022` | `5a96edd19a0a819f883566e4974297c1e5b2dbe82f7a23d86170c278886f99fb` |
| #20788 | `id-research-triage-apps-games-and-social-20788-b9-v1` | `66b6a06f7bc1` | `842e72beb099` | `1341e83c9bee1cc87d7811b52224d92eaeb99b14cb879978ca9c2a5449126e85` |
| #20788 | `id-research-triage-apps-starter-productivity-20788-b9-v1` | `9a041acd1649` | `842e72beb099` | `19128d3bbf9089b9cc264a4344f795d59f9bfd114d3104ff37600a4727cf42f7` |
| #20788 | `id-research-triage-auth-modules-federation-20788-b3-v1` | `b664c80e9789` | `84deec1545da` | `28a3eb870a487f9fac9ae25bfabc6809ca814242187de84d928c05c0b010f0fa` |
| #20788 | `id-research-triage-auth-permissions-abuse-20788-b3-v1` | `9038dd716d50` | `84deec1545da` | `b1cc45159e289773a478a15f2bd6752eb5ac3675afc91a07d13b0faadb9157ce` |
| #20788 | `id-research-triage-auth-trust-views-20788-b3-v1` | `94f48a490543` | `84deec1545da` | `69242237605e7ad8622a9bc6eb3b20e3f10acc2969bb1d3118b3b5efe226090f` |
| #20788 | `id-research-triage-caps-core-model-20788-b1-v1` | `ddff1c31762e` | `fda11789d8be` | `313e45d0ac76af2bc701f37783c13db4edd49b603c6373e105c8190e141f81a8` |
| #20788 | `id-research-triage-caps-delegation-ocap-20788-b1-v1` | `684c3ceeacc0` | `fda11789d8be` | `da1da5c1d469f8873a7c36d334956f860a40121e77cc7168c668ee42ebddef05` |
| #20788 | `id-research-triage-caps-queries-preflight-20788-b1-v1` | `f5ac9f088e1e` | `fda11789d8be` | `f9d04b19c4c184598c55b3806d1934eeb6c7085e2de6a6bbf847f43e65f42c2a` |
| #20788 | `id-research-triage-caps-surfaces-devices-20788-b1-v1` | `8d409a67f02a` | `fda11789d8be` | `32eb793b7faa94941f64af7208c6c911b044d7e5015c5bf77c38d7f8cee207ea` |
| #20788 | `id-research-triage-caps-worlds-purity-20788-b1-v1` | `c3eca3d3a18b` | `fda11789d8be` | `295a7c681406d34837db5559ad17ec9b27314dda53abae4a36ae2752104e3409` |
| #20788 | `id-research-triage-clients-companion-media-20788-b8-v1` | `517a9041a8d7` | `1fa949378b29` | `24715a7ff08b819fce6a6400e34cb84cdc479a8ff4a495e4e2e02eef739cd96c` |
| #20788 | `id-research-triage-clients-native-mobile-ux-20788-b8-v1` | `18d4e0d9206f` | `1fa949378b29` | `a4dcfcc06b63c72e0ec22efc8b40dc429abb50d60f5893d3bf517e0730b9bf87` |
| #20788 | `id-research-triage-clients-tui-web-shells-20788-b8-v1` | `438ba4956e8c` | `1fa949378b29` | `2765f65d1d07e7791a44d69b39d456834bb72b8371f6cd15b84cf5a479ee5773` |
| #20788 | `id-research-triage-data-profiles-tiers-20788-b10-v1` | `446176a9a16e` | `6eab8fe82a7d` | `7ab4a0ba4f789dc3540e28edc57ad89ee9eff8346eedb01d2a09f5e17ce4c62b` |
| #20788 | `id-research-triage-disc-core-pkarr-20788-b3-v1` | `fb840a9d447e` | `84deec1545da` | `388f5f9c487027faf4ff18709f7e3535c8bc53d1a079ec8b2023266a48ec0d33` |
| #20788 | `id-research-triage-disc-curation-fabric-20788-b3-v1` | `697a85b8bc51` | `84deec1545da` | `591f16a86ec52d970cb5ca3ed8e008e7ee3d18dd0d49777b7309ecd7185a685b` |
| #20788 | `id-research-triage-economy-billing-quotas-20788-b8-v1` | `40d7032c432f` | `1fa949378b29` | `2298f74e435e191130fca76bd0a85e78cf3ad76771342ab4eca62317bc6b9c17` |
| #20788 | `id-research-triage-economy-credits-market-20788-b8-v1` | `e13637bb728a` | `1fa949378b29` | `f6d3086047624dfe88ff19bcff6954357c3ba91abea8003ffca8462b418a990f` |
| #20788 | `id-research-triage-governance-abuse-prog-20788-b10-v1` | `3f369fd943a4` | `6eab8fe82a7d` | `4a8df260ed3aa8539b9e4404f7bef7e1a3ecbc11319aae37507463e97b996b2b` |
| #20788 | `id-research-triage-graph-accel-and-federation-20788-b9-v1` | `fbbb0201cf55` | `842e72beb099` | `8fc5094f15b945f32bf34942f67f4c7fe02539f2bd5a3d62e9cba16f58030700` |
| #20788 | `id-research-triage-graph-query-and-subs-20788-b9-v1` | `52eef09c2a60` | `842e72beb099` | `a946788e442a278dc46f4ec3a66b30f05cad7f8801ae5cba6cd7c3bf03565481` |
| #20788 | `id-research-triage-graph-schema-and-views-20788-b9-v1` | `643dfecb2a53` | `842e72beb099` | `2ddaa2dd955144115254ebc3331264ff6552e2d65a2262a0313d8e274e71a827` |
| #20788 | `id-research-triage-graph-versioning-ns-20788-b10-v1` | `9cd3296820b9` | `6eab8fe82a7d` | `b11f674058bf63add88023060441387f18be430005f2fdd3863987ecf341d084` |
| #20788 | `id-research-triage-hosting-shapes-ops-20788-b5-v1` | `fffe3c5f5794` | `9198bf5c85e4` | `83e6f6b5bbc77faa4fdcf3d393fd3673a193691711dd74c4b5042f8052acc41b` |
| #20788 | `id-research-triage-identity-dir-names-20788-b2-v1` | `75092225dc08` | `3596b36745af` | `70aa40feeb6ea9545eb096385931d406f6f89380215cfdf3c579a5f863afaf30` |
| #20788 | `id-research-triage-identity-hosted-clients-20788-b2-v1` | `93d466ab7601` | `3596b36745af` | `0bcf82f4a3d74d5aafac65a201e58e95dc0669432d6a2c1a90a877d5f3201adc` |
| #20788 | `id-research-triage-identity-keys-recovery-20788-b2-v1` | `fa0885f16b08` | `3596b36745af` | `63566722b4f9e16a06e02ffe4b6a54ef34ee36db6d0bcaf1181f8f354bdb86d2` |
| #20788 | `id-research-triage-identity-runtime-misc-20788-b2-v1` | `469b43bb5085` | `3596b36745af` | `d7b59c3d75de328457bb8d71cb65d5d9f87dd2f8be7ee55e219e22e5c209ffe3` |
| #20788 | `id-research-triage-ops-testing-dr-release-20788-b6-v1` | `38c666502dc6` | `d1e7f23763b0` | `55a923ac8a370f66db76785354fb9d4523e215b1914b2f98ee7a764e048d0bd0` |
| #20788 | `id-research-triage-platform-data-ops-misc-20788-b7-v1` | `ebaf5f506ab4` | `2ef13b9bbc30` | `f92cb3e81a79f0ae447d98938b3166de22e5c0c9803be7fa01fbcb32efaaaa01` |
| #20788 | `id-research-triage-platform-namespaces-caps-20788-b7-v1` | `725cf5adf9a0` | `2ef13b9bbc30` | `f853751cb6a1b02c80a61888e5edbb47b5c2358ec8fe3cf008c9f1092e5b4d7d` |
| #20788 | `id-research-triage-platform-records-groups-20788-b7-v1` | `222df6fbb255` | `2ef13b9bbc30` | `8cb2105f73b8a982ed92365db1ff9a61ce61a7bda181ec851433994578338fc9` |
| #20788 | `id-research-triage-platform-roc-abi-sdk-20788-b7-v1` | `0a179f8e646a` | `2ef13b9bbc30` | `861b9ee7bf095ea587bc3b23367e4fffe36ec629729eabc86d4da1027faecf26` |
| #20788 | `id-research-triage-platform-serve-web-media-20788-b7-v1` | `02d42577f4b9` | `2ef13b9bbc30` | `c3385e1bf35dcfae66335905aa3f4aa4a90c6f54c23671296ba000f1cc4124df` |
| #20788 | `id-research-triage-platforms-declarations-20788-b10-v1` | `b39f56a3c9a7` | `6eab8fe82a7d` | `b9bab72447aacd96eded0764f6a16b79a2fd196cda272fef3406ce6e8c3f49f3` |
| #20788 | `id-research-triage-scale-backup-a11y-20788-b10-v1` | `6df90a2e1f66` | `6eab8fe82a7d` | `62b98d2243e50e6941c60d737e3e2e17c98261562d5e15d06f36bda631484184` |
| #20788 | `id-research-triage-sovereignty-residency-20788-b2-v1` | `601bb02d882f` | `3596b36745af` | `160127b041b6b82646f564170f402ac783c09307f677ad4f6a4afa8fc90d91dd` |
| #20788 | `id-research-triage-store-backends-ports-20788-b4-v1` | `a79265fcd5aa` | `aadb96b5c734` | `fd423f3be106bae79e02ace3812f903d18cd14a3e9924e2ae713b3a2b7ba022f` |
| #20788 | `id-research-triage-store-blobs-media-archive-20788-b4-v1` | `411c0cf02331` | `aadb96b5c734` | `c6c2deeb411db1b7593e0dd6f53325a1750385ea1ab05b362a5df5178de1fc82` |
| #20788 | `id-research-triage-store-graph-names-vis-20788-b4-v1` | `9f2bb7e13bb3` | `aadb96b5c734` | `150c468a726cb78a5d83d2fbe9c383a74257d9d87ba3e46e930bee654141e266` |
| #20788 | `id-research-triage-store-journals-compaction-20788-b4-v1` | `7bbbae2dcc1c` | `aadb96b5c734` | `c46cb31b31c617707bacc2273e3421d9498a8552f5ad7a2d61139140c506bdd7` |
| #20788 | `id-research-triage-store-worlds-hosting-ops-20788-b4-v1` | `dfa5c9f4afe0` | `aadb96b5c734` | `1a6a2a2c0ae147f54530d158bdf103255ae4504381a755da7f5aa570a8a4a52b` |
| #20788 | `id-research-triage-sync-handshake-range-20788-b5-v1` | `beac39ebf80c` | `9198bf5c85e4` | `6e36dbba3a7f98d6507ac91f380037929bd725ca3bf2b161d570cfdb80325f0e` |
| #20788 | `id-research-triage-sync-relays-replicas-20788-b5-v1` | `06f6f763c042` | `9198bf5c85e4` | `5cea315aa9a6ac63c583a159328d6f2680c6c148b0cdb0a85217aa6251785507` |
| #20788 | `id-research-triage-sync-transports-media-20788-b5-v1` | `5530b74ef49e` | `9198bf5c85e4` | `24cef1af487e1e4cc9cff2956f8aeef26d2421cd44363a6f8b31df9f637db6c9` |
| #20788 | `id-research-triage-sync-web-gateways-20788-b5-v1` | `a891a91a623e` | `9198bf5c85e4` | `8d0d0c11233338742c5901b249d3a1e61ad733bd09a9ce62cc9ca5afdce8afac` |
| #20788 | `id-research-triage-worlds-authoring-surfaces-20788-b6-v1` | `1dad94d2f5e9` | `d1e7f23763b0` | `6edd4209d10d90fde7ab702152f40f479b6d499852cabe8341baa956c0ffbfc4` |
| #20788 | `id-research-triage-worlds-ecs-scale-shard-20788-b6-v1` | `73a818953479` | `d1e7f23763b0` | `7b787b4ee8dd13d53b595ed53a715e936c6c52442ff4ca7ff9c1a6ea88e8b6ab` |
| #20788 | `id-research-triage-worlds-roles-agents-host-20788-b6-v1` | `82d7afe6689b` | `d1e7f23763b0` | `f3a943a771245aee271d9f881ac218e64384f348a93b523df0c6e8abd006552c` |
| #20788 | `id-research-triage-worlds-wasm-memo-20788-b6-v1` | `5243201c05e6` | `d1e7f23763b0` | `8c817e1d1472c898f2e1c072a1968db79ef44940710bbc94549c71e9e22c19b4` |
| #20793 | `id-spec-table-canonical-cbor-20793-b1-v1` | `438fd13f2628` | `a403639abde9` | `aec13a3faad1e5c8c9b3c27d40ea12fa1bd79f643f0bb1d261f570b390225ddb` |
| #20793 | `id-spec-table-envelope-canonical-20793-b1-v1` | `013972af64f7` | `a403639abde9` | `bb9c9833c958bf9db994d11df667d65d59da7daf41814efd1ef31f97a8a527ab` |
| #20793 | `id-spec-table-gate-policy-20793-b1-v1` | `d74439557ba4` | `a403639abde9` | `b985a5603fac2ac64f0e38dbf1f4bce3efe07c3f8fa76829f1ed26a3e5d34733` |
| #20793 | `id-spec-table-hash-profiles-20793-b1-v1` | `493e9d9dd3ae` | `a403639abde9` | `9137a643f83e5395d7227f9a7182be8fabee8246baa89957d2452295de14e72a` |
| #20793 | `id-spec-table-id-shape-codec-20793-b1-v1` | `128d58fe33c1` | `a403639abde9` | `b644c79d774ca12808ad540f85160c546074390abe182b798ce19e0505da7c68` |
| #20793 | `id-spec-table-ledger-labels-20793-b2-v1` | `d300db54662d` | `a3765c349b85` | `e9e52236195bef2cbc94e8bfabe592c58f28418eb9f42e0400d3b11f5192cfbf` |
| #20793 | `id-spec-table-ledger-transitions-20793-b2-v1` | `b0779733678a` | `a3765c349b85` | `f07836d8552330c1bdb2d26d60c6cc369217973da7109d079050abc0fab868c9` |
| #20793 | `id-spec-table-outbox-journal-20793-b2-v1` | `3593b5e0fdc8` | `a3765c349b85` | `8fce991949f7d6cb7df5038c8dd416faee4d754323da90f4eddec1f9b979d2aa` |
| #20793 | `id-spec-table-pipeline-state-machine-20793-b2-v1` | `42c1f5d6edbb` | `a3765c349b85` | `48242d8cbfce5a6c8a3b204fc2b2af0018b527b7b39b9a19405ba62cd2ac9bdb` |
| #20793 | `id-spec-table-policy-epoch-20793-b2-v1` | `982572b6844b` | `a3765c349b85` | `2d0920ea6984043ce65e4f8b1a9450aab57371ebb15e6e8ff429b8b7b76a334e` |
| #20793 | `id-spec-table-signer-and-scope-20793-b1-v1` | `a8f928a173a1` | `a403639abde9` | `48ba0c6029bfd276b28e3af1e7ae16fda9df4ba8f9a8f6b412f0f959e35c093a` |

## December 10 disposition of the first research landing set

The three documents in `doc/living/id-research-triage/` preserve the producers' dated assessments. On the review branch at `839fbd8855371db33815507a8d7925ba9af22560`, the three additions applied cleanly. For each, the integration checked the complete format-patch payload against its manifest SHA-256 (in the index above), replayed it using `git apply --index` in a detached worktree on its stated base, and compared the transferred file byte for byte with the replay. No implementation claims or production behavior changed in this set.

| Document | Resulting Git blob | Current disposition |
| --- | --- | --- |
| [Apps 01](../living/id-research-triage/apps-01-starter-library-and-productivity.md) | `f6e930f1ee10b90464e6a4581923c0184dcf310a` | IDEA-0369 now has [#21852](https://github.com/developing-today/code/issues/21852). Treat the utility list as a historical candidate list; the timers app already merged in [#21692](https://github.com/developing-today/code/pull/21692). Keep calculators and calendars on #21551 and #21552. Reconcile importer work with #5845–#5848 and #6513 before assigning it. |
| [Apps 02](../living/id-research-triage/apps-02-games-social-and-community.md) | `6fee75b1a3121ce1ab09ea1588db6c0edd05d5bf` | The Colony/Orbit fixtures are [on the existing game matrix](https://github.com/developing-today/code/issues/21553#issuecomment-7604928197). Cross-check gatherer acceptance against #21453/#21458. Embedded presenters already have #13630/#13643. Check actual hardware evidence before treating a fixture or a historical design as verified silicon support. |
| [Platforms 01](../living/id-research-triage/platforms-01-declarations-preflight-and-conformance.md) | `3c1e50e628e6d8b7bc205313cdd29e4814cdabb9` | IDEA-0528 now has [#21853](https://github.com/developing-today/code/issues/21853), since declaration v1 reserves the performance-class field. Route the conformance corpus to #21467. For IDEA-0652 the current `id-caps/src/specialization.rs` already implements `detect_parity_drift` and `detect_upgrade_parity_drift`. A future ticket needs a demonstrated missing caller or regression. |
