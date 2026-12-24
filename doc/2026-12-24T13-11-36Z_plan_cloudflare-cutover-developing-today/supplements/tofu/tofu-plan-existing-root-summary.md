## OpenTofu Plan Safety Check

- **Verdict**: `safe`
- **Environment**: `production`
- **Allow destroy**: `false`
- **Require empty**: `false`

| Create | Update | Replace | Delete | Forget | Read | No-op |
| -----: | -----: | ------: | -----: | -----: | ---: | ----: |
|      1 |      0 |       0 |      0 |      0 |    0 |    37 |

| Address                                   | Classification | Actions  | Importing |
| ----------------------------------------- | -------------- | -------- | --------- |
| `cloudflare_r2_custom_domain.pki_primary` | `create`       | `create` | `false`   |
